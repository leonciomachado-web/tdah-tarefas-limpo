//! `lib/jobCheckinManhaEnvio.ts` + `scripts/job-checkin-manha-envio.ts`: pergunta
//! pelo ntfy, uma vez por dia e só depois do início do expediente, se o dia é
//! normal ou de disfunção.
//!
//! No TS o JobRun nasce fora do `try`; todo o resto está dentro, e qualquer erro
//! vira JobRun "error" com a mensagem. O texto de um erro de banco é o do Rust,
//! não o do Prisma.

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun, settings};

use crate::comum::{com_retry, dia_logico, hora_local, manha_ja_feita};
use crate::ntfy;

pub const NOME: &str = "checkin-manha-envio";

const TITULO: &str = "Tarefas: como está hoje?";
const MENSAGEM: &str = "Responda 1 (dia normal) ou 2 (dia difícil). Ou comece o dia no app.";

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
        format!("job-checkin-manha-envio: {s}")
    }
}

/// O miolo do `try`: devolve o desfecho e o `detail`.
async fn tentar(pool: &SqlitePool, agora: Ms, hoje: &str) -> Result<(Status, String), String> {
    let ja = com_retry(|| jobrun::algum_ok(pool, NOME, hoje)).await.map_err(|e| e.to_string())?;
    if ja.is_some() {
        return Ok((Status::Pulado, "já enviado hoje".to_string()));
    }
    if manha_ja_feita(pool, hoje).await {
        return Ok((Status::Pulado, "o dia já começou no app".to_string()));
    }
    let ajustes = com_retry(|| settings::get_settings(pool)).await.map_err(|e| e.to_string())?;
    // Comparação de texto, como no TS.
    if hora_local(agora) < ajustes.work_start {
        return Ok((Status::Pulado, format!("antes do início do expediente ({})", ajustes.work_start)));
    }
    ntfy::enviar(&ntfy::Notificacao { titulo: TITULO, mensagem: MENSAGEM, prioridade: 3, topico: None }).await?;
    Ok((Status::Ok, "pergunta enviada".to_string()))
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let fim = match tentar(pool, agora, &hoje).await {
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
        // O `catch` do TS também pega a falha do `finishJobRun` de cima.
        Err(mensagem) => {
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&mensagem))).await?;
            Ok(Status::Erro)
        }
    }
}
