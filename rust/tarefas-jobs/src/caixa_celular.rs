//! Mensagem que começa com `+` ou `anotar ` no tópico de sempre vira anotação na caixa. Roda a cada
//! 5 minutos; só grava `JobRun` quando há anotação ou erro novo.

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, capturas};

use crate::comum::{com_retry, dia_logico, registrar_quieto};
use crate::ntfy::{self, Mensagem};

pub const NOME: &str = "caixa-celular";
const MAX_CARACTERES: usize = 2000;
const MAX_POR_RODADA: usize = 20;
const PRIMEIRA_JANELA_MS: i64 = 2 * 60 * 60 * 1000;

/// O texto a guardar, ou `None` se a mensagem não é uma anotação. Com título é do próprio app.
fn anotacao(m: &Mensagem) -> Option<String> {
    if !m.titulo.is_empty() {
        return None;
    }
    let t = m.texto.trim_start();
    let resto = t.strip_prefix('+').or_else(|| {
        t.get(..7).filter(|p| p.eq_ignore_ascii_case("anotar ")).map(|_| &t[7..])
    })?;
    let limpo: String = tarefas_api::texto_limpo(resto).chars().take(MAX_CARACTERES).collect();
    (!limpo.is_empty()).then_some(limpo)
}

/// O ponto de leitura sem tabela nova: a última anotação do celular ou, antes da primeira, o "desde N"
/// que a primeira rodada deixou no `JobRun`.
async fn desde(pool: &SqlitePool) -> Resultado<Option<i64>> {
    if let Some(ultima) = com_retry(|| capturas::ultima_hora(pool, "celular")).await? {
        return Ok(Some(ultima.0.div_euclid(1000)));
    }
    let detalhe = sqlx::query_scalar::<_, String>(
        r#"SELECT "detail" FROM "JobRun" WHERE "jobName" = ? AND "status" = 'ok' AND "detail" LIKE '%desde %'
           ORDER BY "startedAt" DESC LIMIT 1"#,
    )
    .bind(NOME)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(detalhe.and_then(|d| d.rsplit("desde ").next()?.parse().ok()))
}

/// Guarda o que é anotação nova, no máximo [`MAX_POR_RODADA`]. Devolve quantas.
async fn guardar(pool: &SqlitePool, mensagens: &[Mensagem]) -> Resultado<usize> {
    let mut novas = 0;
    for m in mensagens {
        if novas == MAX_POR_RODADA {
            break;
        }
        let Some(texto) = anotacao(m).filter(|_| !m.id.is_empty()) else { continue };
        let hora = Ms(m.hora * 1000);
        if com_retry(|| capturas::criar(pool, &texto, "celular", Some(&m.id), hora)).await?.is_some() {
            novas += 1;
        }
    }
    Ok(novas)
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<(bool, String)> {
    let hoje = dia_logico(agora);
    let guardado = desde(pool).await?;
    let de = guardado.unwrap_or((agora.0 - PRIMEIRA_JANELA_MS).div_euclid(1000));
    let fim = async {
        let mensagens = ntfy::ler_completas(de).await?;
        let novas = guardar(pool, &mensagens).await.map_err(|e| e.to_string())?;
        Ok::<_, String>((novas > 0 || guardado.is_none()).then(|| format!("{novas} anotação(ões); desde {de}")))
    };
    registrar_quieto(pool, NOME, &hoje, fim.await).await
}

#[cfg(test)]
mod testes {
    use super::*;

    fn m(titulo: &str, texto: &str) -> Mensagem {
        Mensagem { id: "a".into(), hora: 1, titulo: titulo.into(), texto: texto.into() }
    }

    #[test]
    fn so_o_que_comeca_com_o_sinal() {
        assert_eq!(anotacao(&m("", "  + ligar para a ótica 😀 ")).as_deref(), Some("ligar para a ótica 😀"));
        assert_eq!(anotacao(&m("", "AnoTar comprar pilha")).as_deref(), Some("comprar pilha"));
        assert_eq!(anotacao(&m("", "normal")), None);
        assert_eq!(anotacao(&m("", "anotação solta")), None);
        assert_eq!(anotacao(&m("", "+   ")), None);
        assert_eq!(anotacao(&m("Tarefas: bom dia", "+ eco do app")), None);
        assert_eq!(anotacao(&m("", &format!("+{}", "é".repeat(2500)))).unwrap().chars().count(), 2000);
    }
}
