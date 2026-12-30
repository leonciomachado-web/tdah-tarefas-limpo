//! "ignorar" pendente há mais de 7 dias sai da lista (vira "revisado"). Nada é apagado.

use tarefas_dados::tempo::Ms;
use tarefas_dados::{Resultado, SqlitePool, email, jobrun};

use crate::comum::{com_retry, dia_logico};

pub const NOME: &str = "email-limpar";
const PRAZO_MS: i64 = 7 * 24 * 60 * 60 * 1000;

pub async fn rodar(pool: &SqlitePool, agora: Ms) -> Resultado<(bool, String)> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;
    let (status, detalhe) = match com_retry(|| email::revisar_ignorados(pool, Ms(agora.0 - PRAZO_MS))).await {
        Ok(n) => ("ok", format!("{n} e-mail(s) marcado(s) como revisado(s)")),
        Err(e) => ("error", e.to_string()),
    };
    com_retry(|| jobrun::finalizar(pool, &run.id, status, Some(&detalhe))).await?;
    Ok((status == "ok", format!("job-{NOME}: {status} ({detalhe})")))
}
