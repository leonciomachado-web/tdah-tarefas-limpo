//! `lib/jobCheckinManhaLeitura.ts` + `scripts/job-checkin-manha-leitura.ts`: lê no
//! ntfy a resposta à pergunta do envio e grava uma observação no perfil TDAH.
//!
//! Os dois textos gravados são contrato: o prompt
//! `_sistema\rotinas\prompts\checkin-manha-disfuncao.md`, fora do repositório, os
//! lê ao pé da letra.
//!
//! Erros de linha malformada ou de tipo inesperado levam texto próprio: o do V8
//! não é imitado. Só o `detail` difere.

use serde_json::Value;
use tarefas_dados::tempo::Ms;
use tarefas_dados::texto::js_trim;
use tarefas_dados::{Resultado, SqlitePool, jobrun, perfil};
use unicode_normalization::UnicodeNormalization;

use crate::comum::{com_retry, dia_logico, manha_ja_feita};
use crate::{checkin_manha_envio, ntfy};

pub const NOME: &str = "checkin-manha-leitura";

#[derive(Debug, PartialEq)]
pub enum Status {
    Ok,
    Erro,
    Pulado,
}

impl Status {
    pub fn linha(&self) -> String {
        let s = match self {
            Status::Ok => "ok",
            Status::Erro => "error",
            Status::Pulado => "skipped_stale",
        };
        format!("job-checkin-manha-leitura: {s}")
    }
}

/// `interpretarRespostaCheckinManha`: `trim`, minúsculas, NFD e sem os
/// diacríticos de U+0300 a U+036F.
fn interpretar(texto: &str) -> Option<&'static str> {
    let limpo: String =
        js_trim(texto).to_lowercase().nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect();
    match limpo.as_str() {
        "normal" | "1" | "n" | "ok" | "sim" => Some("normal"),
        "disfuncao" | "2" | "d" | "dificil" | "ruim" => Some("disfuncao"),
        _ => None,
    }
}

/// A primeira resposta reconhecida vence. `message` que não é texto só derruba o
/// job se vier antes dela, como no laço do TS.
fn primeiro_modo(mensagens: &[Value]) -> Result<Option<&'static str>, String> {
    for m in mensagens {
        let texto = match m {
            Value::Null => "",
            Value::String(s) => s,
            _ => return Err("mensagem do ntfy que não é texto".to_string()),
        };
        if let Some(modo) = interpretar(texto) {
            return Ok(Some(modo));
        }
    }
    Ok(None)
}

/// O miolo do `try`: devolve o desfecho e o `detail`.
async fn tentar(pool: &SqlitePool, hoje: &str) -> Result<(Status, String), String> {
    let ja = com_retry(|| jobrun::algum_ok(pool, NOME, hoje)).await.map_err(|e| e.to_string())?;
    if ja.is_some() {
        return Ok((Status::Pulado, "já lido hoje".to_string()));
    }
    if manha_ja_feita(pool, hoje).await {
        return Ok((Status::Pulado, "o dia já começou no app".to_string()));
    }
    let envio = com_retry(|| jobrun::primeiro_ok(pool, checkin_manha_envio::NOME, hoje))
        .await
        .map_err(|e| e.to_string())?;
    let Some(envio) = envio else {
        return Ok((Status::Pulado, "pergunta de hoje ainda não foi enviada".to_string()));
    };
    // `Math.floor`: arredonda para baixo também antes de 1970.
    let desde = envio.started_at.0.div_euclid(1000);
    let mensagens = ntfy::ler(desde).await?;
    let texto = match primeiro_modo(&mensagens)? {
        Some(modo) => format!("check-in de manhã: modo {modo}"),
        None => "check-in de manhã: sem resposta reconhecida hoje".to_string(),
    };
    com_retry(|| perfil::criar_observacao(pool, &texto, "check-in-manha")).await.map_err(|e| e.to_string())?;
    Ok((Status::Ok, texto))
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let fim = match tentar(pool, &hoje).await {
        Ok((status, detalhe)) => {
            let gravado = if status == Status::Ok { "ok" } else { "skipped_stale" };
            com_retry(|| jobrun::finalizar(pool, &run.id, gravado, Some(&detalhe)))
                .await
                .map(|_| status)
                .map_err(|e| e.to_string())
        }
        Err(e) => Err(e),
    };
    match fim {
        Ok(status) => Ok(status),
        Err(mensagem) => {
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&mensagem))).await?;
            Ok(Status::Erro)
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn interpreta_como_o_ts() {
        assert_eq!(interpretar("  NORMAL \n"), Some("normal"));
        assert_eq!(interpretar("\u{feff}Disfunção\u{a0}"), Some("disfuncao"));
        assert_eq!(interpretar("normal\u{85}"), None);
        assert_eq!(interpretar("normal."), None);
        for s in ["1", "n", "OK", " Sim "] {
            assert_eq!(interpretar(s), Some("normal"), "{s}");
        }
        for s in ["2", "D", "Difícil", "ruim"] {
            assert_eq!(interpretar(s), Some("disfuncao"), "{s}");
        }
        assert_eq!(interpretar("12"), None);
    }
}
