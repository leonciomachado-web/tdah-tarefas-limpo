use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use crate::Resultado;

/// Abre o mesmo `tarefas.db` do Prisma. Aceita `file:caminho` (o formato do
/// `DATABASE_URL` do Prisma) ou um caminho puro.
///
/// - WAL e `busy_timeout` de 5 s, iguais ao `initPrisma`: na transição o Node e
///   o Rust escrevem no mesmo arquivo;
/// - `foreign_keys = ON`, como o motor do Prisma faz: os Cascade/SetNull
///   do esquema dependem disso.
pub async fn conectar(url: &str) -> Resultado<SqlitePool> {
    let caminho = url.strip_prefix("file:").unwrap_or(url);
    let opcoes = SqliteConnectOptions::from_str(&format!("sqlite://{caminho}"))?
        .create_if_missing(false)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5))
        .foreign_keys(true);
    let pool = SqlitePoolOptions::new().max_connections(4).connect_with(opcoes).await?;
    Ok(pool)
}
