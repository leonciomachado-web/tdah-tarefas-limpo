//! `AvisoEnviado`: um aviso por chave. Só existe em Rust.

use sqlx::SqlitePool;

use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// Começo da chave de cada tentativa automática de organizar uma anotação.
pub const TENTATIVAS_DA_CAIXA: &str = "caixa:";

/// `true` = é a primeira vez desta chave: pode avisar. Marque ANTES de enviar e chame
/// [`desmarcar`] se o envio falhar.
pub async fn marcar(pool: &SqlitePool, chave: &str, agora: Ms) -> Resultado<bool> {
    let r = sqlx::query(r#"INSERT OR IGNORE INTO "AvisoEnviado" ("chave", "enviadoEm") VALUES (?, ?)"#)
        .bind(chave)
        .bind(agora)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    Ok(r.rows_affected() == 1)
}

pub async fn desmarcar(pool: &SqlitePool, chave: &str) -> Resultado<()> {
    sqlx::query(r#"DELETE FROM "AvisoEnviado" WHERE "chave" = ?"#).bind(chave).execute(pool).await.map_err(Erro::de_sqlx)?;
    Ok(())
}

/// Esquece todas as chaves com este começo.
pub async fn limpar(pool: &SqlitePool, prefixo: &str) -> Resultado<()> {
    sqlx::query(r#"DELETE FROM "AvisoEnviado" WHERE substr("chave", 1, length(?1)) = ?1"#)
        .bind(prefixo)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    Ok(())
}

/// Quantos avisos com este começo de chave saíram desde o instante (teto por dia).
pub async fn contar(pool: &SqlitePool, prefixo: &str, desde: Ms) -> Resultado<i64> {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT COUNT(*) FROM "AvisoEnviado" WHERE substr("chave", 1, length(?1)) = ?1 AND "enviadoEm" >= ?2"#,
    )
    .bind(prefixo)
    .bind(desde)
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}
