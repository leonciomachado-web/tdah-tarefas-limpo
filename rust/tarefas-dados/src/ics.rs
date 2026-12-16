//! `IcsCacheExterno` (linha única, id 1): `lib/icsCache.ts` e
//! `app/api/settings/ics/route.ts`.

use sqlx::SqlitePool;

use crate::modelos::IcsCacheExterno;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

pub async fn buscar(pool: &SqlitePool) -> Resultado<Option<IcsCacheExterno>> {
    sqlx::query_as::<_, IcsCacheExterno>(r#"SELECT * FROM "IcsCacheExterno" WHERE "id" = 1"#)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// Troca INTEIRA dos eventos depois de um refetch. Sem a linha, o Prisma
/// dá P2025 (`NaoEncontrado`).
pub async fn gravar_eventos(pool: &SqlitePool, eventos_json: &str) -> Resultado<()> {
    let r = sqlx::query(r#"UPDATE "IcsCacheExterno" SET "fetchedAt" = ?, "eventosJson" = ? WHERE "id" = 1"#)
        .bind(Ms::agora())
        .bind(eventos_json)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    if r.rows_affected() == 0 {
        return Err(Erro::NaoEncontrado("IcsCacheExterno 1".into()));
    }
    Ok(())
}

/// `setIcsUrl`: grava a URL e zera o cache (`fetchedAt` = época 0, `[]`).
pub async fn definir_url(pool: &SqlitePool, url: &str) -> Resultado<()> {
    sqlx::query(
        r#"INSERT INTO "IcsCacheExterno" ("id", "url", "fetchedAt", "eventosJson") VALUES (1, ?, 0, '[]')
           ON CONFLICT ("id") DO UPDATE SET "url" = excluded."url", "fetchedAt" = 0, "eventosJson" = '[]'"#,
    )
    .bind(url)
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(())
}
