//! `lib/jobCheckinNoiteFechamento.ts`: depois do expediente, propõe passar para
//! amanhã o que ficou aberto (só Suggestion, nunca move a tarefa) e registra a
//! observação do dia. "waiting" depende de terceiro e fica de fora.

use tarefas_dados::suggestions::{self, SuggestionNova};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun, perfil, settings};

use crate::checkin_noite_envio::{Status, previstas_do_dia};
use crate::comum::{com_retry, dia_fechado, dia_logico, hora_local, proximo_dia};

pub const NOME: &str = "checkin-noite-fechamento";

// Texto fixo, já limpo: o `limparTexto` do `createSuggestion` não o mudaria.
const MOTIVO: &str = "check-in de noite: tarefa prevista pra hoje continuava pendente no fechamento do dia";

async fn tentar(pool: &SqlitePool, agora: Ms, hoje: &str) -> Result<(Status, String), String> {
    let ja = com_retry(|| jobrun::algum_ok(pool, NOME, hoje)).await.map_err(|e| e.to_string())?;
    if ja.is_some() {
        return Ok((Status::Pulado, "já fechado hoje".to_string()));
    }
    if dia_fechado(pool, hoje).await {
        return Ok((Status::Pulado, "o dia já foi fechado no app".to_string()));
    }
    let ajustes = com_retry(|| settings::get_settings(pool)).await.map_err(|e| e.to_string())?;
    if hora_local(agora) < ajustes.work_end {
        return Ok((Status::Pulado, format!("antes do fim do expediente ({})", ajustes.work_end)));
    }

    let previstas = com_retry(|| previstas_do_dia(pool, hoje)).await.map_err(|e| e.to_string())?;
    // Recorrente nunca recebe `plannedFor`, então não há o que adiar.
    let pendentes: Vec<_> =
        previstas.iter().filter(|t| t.status != "done" && t.status != "waiting" && t.frequency.is_none()).collect();
    let amanha = proximo_dia(hoje);

    // Repetição depois de falha parcial não recria a sugestão idêntica pendente.
    let abertas = com_retry(|| suggestions::listar(pool, None, Some("pending"))).await.map_err(|e| e.to_string())?;
    for t in &pendentes {
        let ja_tem = abertas.iter().any(|c| {
            c.sugestao.task_id.as_deref() == Some(t.id.as_str())
                && c.sugestao.kind == "plannedFor"
                && c.sugestao.value == amanha
        });
        if ja_tem {
            continue;
        }
        com_retry(|| {
            suggestions::criar(
                pool,
                SuggestionNova {
                    task_id: Some(t.id.clone()),
                    kind: "plannedFor".to_string(),
                    value: amanha.clone(),
                    rationale: MOTIVO.to_string(),
                    batch_id: None,
                },
            )
        })
        .await
        .map_err(|e| e.to_string())?;
    }

    // O prompt `checkin-manha-disfuncao.md` lê estes textos ao pé da letra.
    let observacao = if pendentes.is_empty() {
        "check-in de noite: nenhuma tarefa pendente".to_string()
    } else {
        format!("check-in de noite: {} tarefa(s) pendente(s) reprioritizada(s) para amanhã", pendentes.len())
    };
    com_retry(|| perfil::criar_observacao(pool, &observacao, "check-in-noite")).await.map_err(|e| e.to_string())?;
    Ok((Status::Ok, observacao))
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let fim = match tentar(pool, agora, &hoje).await {
        Ok((status, detalhe)) => com_retry(|| jobrun::finalizar(pool, &run.id, status.gravado(), Some(&detalhe)))
            .await
            .map(|_| status)
            .map_err(|e| e.to_string()),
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
    use tarefas_dados::tasks;

    use super::*;

    /// Banco temporário com o schema das migrações do Prisma.
    async fn banco(nome: &str) -> SqlitePool {
        let caminho = std::env::temp_dir().join(format!("tarefas-{nome}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&caminho);
        std::fs::File::create(&caminho).unwrap();
        let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
        let mut pastas: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
        pastas.sort();
        for p in pastas {
            let sql = std::fs::read_to_string(p.join("migration.sql")).unwrap();
            sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
        }
        pool
    }

    async fn recorrente_com_data(pool: &SqlitePool, dia: &str) -> String {
        let nova = tasks::TaskNova {
            title: "recorrente legada".into(),
            workspace: "pessoal".into(),
            frequency: Some("daily".into()),
            planned_for: Some(dia.into()),
            ..Default::default()
        };
        tasks::criar_task(pool, nova).await.unwrap().id
    }

    #[tokio::test]
    async fn recorrente_nao_recebe_sugestao_de_adiar() {
        let pool = banco("fechamento").await;
        recorrente_com_data(&pool, "2026-08-31").await;
        rodar(&pool, Ms::de_iso("2026-09-01T02:30:00.000Z").unwrap()).await.unwrap();
        assert!(suggestions::listar(&pool, None, Some("pending")).await.unwrap().is_empty());
        let obs: String = sqlx::query_scalar(r#"SELECT "texto" FROM "PerfilObservacao""#).fetch_one(&pool).await.unwrap();
        assert_eq!(obs, "check-in de noite: nenhuma tarefa pendente");
    }
}
