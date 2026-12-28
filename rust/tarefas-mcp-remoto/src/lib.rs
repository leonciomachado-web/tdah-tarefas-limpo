//! Conector remoto do MCP Tarefas em Rust: só leitura. Porte de `mcp-remoto/` (TypeScript).
//! Fatias 1 a 3: dados, ferramentas, HTTP, OAuth, login Google e o servidor.

pub mod abrir;
pub mod armazem;
pub mod cliente;
pub mod config;
pub mod ferramentas;
pub mod http;
pub mod identidade;
pub mod limites;
pub mod oauth;
pub mod paginacao;
pub mod projecao;
pub mod servidor;

use std::str::FromStr;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions};
use tarefas_dados::SqlitePool;

/// Pool só de leitura. `query_only` em vez de `mode=ro`: o WAL precisa criar o `-shm` ao abrir.
pub async fn abrir_pool_leitura(caminho: &str) -> Result<SqlitePool, sqlx::Error> {
    let caminho = caminho.strip_prefix("file:").unwrap_or(caminho);
    let opcoes = SqliteConnectOptions::from_str(&format!("sqlite://{caminho}"))?
        .create_if_missing(false)
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(Duration::from_secs(5))
        .pragma("query_only", "ON");
    SqlitePoolOptions::new().max_connections(4).connect_with(opcoes).await
}
