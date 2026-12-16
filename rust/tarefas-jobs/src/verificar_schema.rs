//! `lib/jobVerificarSchema.ts`: roda `prisma migrate status` (Node até a F7) e, se
//! a saída não disser que o schema está em dia, manda um alerta pelo ntfy e grava
//! o JobRun como "error". Não tenta consertar nada.
//!
//! A raiz do projeto é o diretório atual: a rotina `.cmd` faz o `cd` antes.

use std::time::Duration;

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, jobrun};

use crate::comum::{com_retry, dia_logico};
use crate::ntfy;

pub const NOME: &str = "verificar-schema";
const EM_DIA: &str = "Database schema is up to date";
const LIMITE: Duration = Duration::from_secs(20);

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
        format!("job-{NOME}: {s}")
    }
}

/// A saída do `prisma migrate status`: stdout; vazio, o stderr; vazios, o erro.
/// Comando que falha, trava ou não existe vira texto, e o texto vira alerta.
async fn status_do_prisma() -> String {
    let mut comando = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd.exe");
        c.args(["/c", "npx", "prisma", "migrate", "status"]);
        c
    } else {
        let mut c = tokio::process::Command::new("npx");
        c.args(["prisma", "migrate", "status"]);
        c
    };
    comando.stdin(std::process::Stdio::null()).kill_on_drop(true);
    let saida = match tokio::time::timeout(LIMITE, comando.output()).await {
        Ok(Ok(s)) => {
            let bytes = if !s.stdout.is_empty() { s.stdout } else { s.stderr };
            if bytes.is_empty() && !s.status.success() {
                format!("Error: Command failed: {}", s.status)
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            }
        }
        Ok(Err(e)) => format!("Error: {e}"),
        Err(_) => format!("Error: prisma migrate status passou de {} s", LIMITE.as_secs()),
    };
    saida.trim().to_string()
}

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<Status> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let saida = status_do_prisma().await;
    if saida.contains(EM_DIA) {
        com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some("prisma migrate status: schema em dia"))).await?;
        return Ok(Status::Ok);
    }

    let alerta = format!(
        "Schema do banco do Tarefas fora de sincronia com prisma/schema.prisma — mesma classe do \
         incidente de 2026-09-20 (_historico\\incidente-banco-sem-goal-2026-09-20.md). Tarefas criadas \
         via MCP (outra integração etc.) podem estar falhando silenciosamente. Rodar \"prisma migrate \
         status\" e \"prisma migrate diff\" antes de qualquer reparo, não assumir que é só migration \
         pendente. Saída do prisma migrate status:\n{saida}"
    );
    let envio = ntfy::enviar(&ntfy::Notificacao {
        titulo: "Tarefas — schema do banco fora de sincronia",
        mensagem: &alerta,
        prioridade: 5,
        topico: None,
    })
    .await;

    match envio {
        Ok(()) => {
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&alerta))).await?;
            Ok(Status::AlertaEnviado)
        }
        Err(e) => {
            let detalhe = format!("{alerta}\nReenvio por ntfy também falhou: {e}");
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&detalhe))).await?;
            Ok(Status::AlertaFalhou)
        }
    }
}
