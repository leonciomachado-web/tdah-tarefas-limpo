use thiserror::Error;

/// Erros da camada de dados. A F3 mapeia cada um para um status HTTP.
#[derive(Debug, Error)]
pub enum Erro {
    /// `findUniqueOrThrow`, `update` sem linha (Prisma P2025).
    #[error("registro não encontrado: {0}")]
    NaoEncontrado(String),
    /// Violação de `@unique` / `@@unique` (Prisma P2002).
    #[error("violação de unicidade: {0}")]
    Unicidade(String),
    /// Violação de chave estrangeira (Prisma P2003).
    #[error("violação de chave estrangeira: {0}")]
    ChaveEstrangeira(String),
    /// Recusa de domínio (`throw new Error` com motivo de negócio em lib/).
    #[error("{0}")]
    Recusa(String),
    #[error("banco: {0}")]
    Banco(#[from] sqlx::Error),
}

pub type Resultado<T> = Result<T, Erro>;

impl Erro {
    /// Classifica um erro do sqlx pelas mensagens do SQLite.
    pub fn de_sqlx(e: sqlx::Error) -> Erro {
        if let sqlx::Error::Database(db) = &e {
            let msg = db.message().to_string();
            if msg.contains("UNIQUE constraint failed") {
                return Erro::Unicidade(msg);
            }
            if msg.contains("FOREIGN KEY constraint failed") {
                return Erro::ChaveEstrangeira(msg);
            }
        }
        Erro::Banco(e)
    }
}
