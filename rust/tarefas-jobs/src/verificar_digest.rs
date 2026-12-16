//! `lib/jobVerificarDigest.ts` + `scripts/job-verificar-digest.ts`: confere se o
//! digest do dia lógico rodou com "ok". Se não, manda um alerta pelo ntfy e grava
//! o JobRun `verificacao` como "error" (é essa linha que a tela mostra).
//!
//! No TS só o envio do ntfy tem `try`: erro no JobRun ou na consulta derruba o
//! processo (saída 1, nenhuma linha no stdout). Aqui o `?` faz o mesmo papel.

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun};

use crate::comum::{com_retry, dia_logico};
use crate::ntfy;

pub const NOME: &str = "verificar-digest";
const JOB: &str = "verificacao";

#[derive(Debug, PartialEq)]
pub enum Status {
    Ok,
    AlertaEnviado,
    AlertaFalhou,
}

impl Status {
    pub fn linha(&self) -> String {
        let s = match self {
            Status::Ok => "ok",
            Status::AlertaEnviado => "alerta_enviado",
            Status::AlertaFalhou => "alerta_falhou",
        };
        format!("job-verificar-digest: {s}")
    }
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, JOB, &hoje)).await?;

    let digest_ok = com_retry(|| jobrun::algum_ok(pool, "digest", &hoje)).await?;
    if digest_ok.is_some() {
        com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some("digest do dia confirmado"))).await?;
        return Ok(Status::Ok);
    }

    let alerta = format!("Alerta: o digest de {hoje} não foi confirmado.");
    // `comRetry` em volta do envio não muda nada: só repete trava do SQLite.
    let envio = ntfy::enviar(&ntfy::Notificacao {
        titulo: "Tarefas — atenção",
        mensagem: &alerta,
        prioridade: 4,
        topico: None,
    })
    .await;

    match envio {
        Ok(()) => {
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&alerta))).await?;
            Ok(Status::AlertaEnviado)
        }
        Err(e) => {
            let detalhe = format!("{alerta} Reenvio por ntfy também falhou: {e}");
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&detalhe))).await?;
            Ok(Status::AlertaFalhou)
        }
    }
}
