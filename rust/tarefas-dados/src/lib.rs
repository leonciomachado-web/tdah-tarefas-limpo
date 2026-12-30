//! Camada de dados do app Tarefas em Rust (F2 do projeto).
//!
//! Regra: cada função pública reproduz UM ponto de chamada do Prisma em `lib/`,
//! com o mesmo efeito no banco e o mesmo resultado. Validação e sanitização NÃO
//! moram aqui (ficam no núcleo e nas rotas, F3).
//!
//! Armadilhas do esquema herdado do Prisma (conferidas em 30/11/2026):
//! - `DateTime` fica no SQLite como INTEGER em milissegundos (epoch UTC);
//! - as migrações têm `DEFAULT CURRENT_TIMESTAMP`, que grava TEXTO: toda
//!   escrita daqui manda as colunas de data explicitamente, em ms;
//! - `@updatedAt` é do cliente Prisma, não do banco: todo UPDATE manda `updatedAt`;
//! - Cascade e SetNull dependem de `PRAGMA foreign_keys = ON`.

pub mod agenda;
pub mod arquivo;
pub mod avisos;
pub mod capturas;
pub mod casos;
pub mod cuid;
pub mod db;
pub mod dia;
pub mod email;
pub mod erro;
pub mod foco;
pub mod goals;
pub mod ics;
pub mod jobrun;
pub mod local;
pub mod modelos;
pub mod ocorrencias;
pub mod orquestrador;
pub mod perfil;
pub mod remoto;
pub mod sessoes;
pub mod settings;
pub mod suggestions;
pub mod tasks;
pub mod tempo;
pub mod texto;
pub mod timeentries;
pub mod vigias;
pub mod worklog;

pub use db::conectar;
pub use sqlx::SqlitePool;
pub use erro::{Erro, Resultado};
