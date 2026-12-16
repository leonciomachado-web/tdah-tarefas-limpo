//! `EmailDigestItem`: `lib/emailDigest.ts`.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::EmailDigestItem;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ItemNovo {
    pub account: String,
    pub message_id: String,
    pub remetente: String,
    pub assunto: String,
    pub recebido_em: Ms,
    pub classificacao: String,
    pub resumo: String,
    pub rascunho_id: Option<String>,
}

/// `proporEmailDigestItem`: upsert com `update: {}`, ou seja, NUNCA
/// sobrescreve. Devolve a linha que ficou (a nova ou a que já existia).
pub async fn propor(pool: &SqlitePool, i: ItemNovo) -> Resultado<EmailDigestItem> {
    sqlx::query(
        r#"INSERT INTO "EmailDigestItem" ("id", "account", "messageId", "remetente", "assunto", "recebidoEm",
             "classificacao", "resumo", "rascunhoId", "status", "createdAt")
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 'pendente', ?)
           ON CONFLICT ("account", "messageId") DO NOTHING"#,
    )
    .bind(cuid::novo())
    .bind(&i.account)
    .bind(&i.message_id)
    .bind(&i.remetente)
    .bind(&i.assunto)
    .bind(i.recebido_em)
    .bind(&i.classificacao)
    .bind(&i.resumo)
    .bind(&i.rascunho_id)
    .bind(Ms::agora())
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    sqlx::query_as::<_, EmailDigestItem>(r#"SELECT * FROM "EmailDigestItem" WHERE "account" = ? AND "messageId" = ?"#)
        .bind(&i.account)
        .bind(&i.message_id)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct SoIds {
    pub account: String,
    pub message_id: String,
}

fn filtro(qb: &mut QueryBuilder<'_, Sqlite>, status: Option<&str>, recebido_desde: Option<Ms>) {
    if let Some(s) = status {
        qb.push(r#" AND "status" = "#).push_bind(s.to_string());
    }
    if let Some(d) = recebido_desde {
        qb.push(r#" AND "recebidoEm" >= "#).push_bind(d);
    }
    qb.push(r#" ORDER BY "createdAt" DESC"#);
}

/// `listEmailDigestItems` completo.
pub async fn listar(pool: &SqlitePool, status: Option<&str>, recebido_desde: Option<Ms>) -> Resultado<Vec<EmailDigestItem>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "EmailDigestItem" WHERE 1=1"#);
    filtro(&mut qb, status, recebido_desde);
    qb.build_query_as::<EmailDigestItem>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

/// `listEmailDigestItems({ somenteIds: true })`.
pub async fn listar_ids(pool: &SqlitePool, status: Option<&str>, recebido_desde: Option<Ms>) -> Resultado<Vec<SoIds>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "account", "messageId" FROM "EmailDigestItem" WHERE 1=1"#);
    filtro(&mut qb, status, recebido_desde);
    qb.build_query_as::<SoIds>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

pub async fn buscar(pool: &SqlitePool, id: &str) -> Resultado<Option<EmailDigestItem>> {
    sqlx::query_as::<_, EmailDigestItem>(r#"SELECT * FROM "EmailDigestItem" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `marcarEmailDigestItemRevisado` (o modelo não tem `updatedAt`).
pub async fn marcar_revisado(pool: &SqlitePool, id: &str) -> Resultado<EmailDigestItem> {
    sqlx::query_as::<_, EmailDigestItem>(r#"UPDATE "EmailDigestItem" SET "status" = 'revisado' WHERE "id" = ? RETURNING *"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| Erro::NaoEncontrado(format!("EmailDigestItem {id}")))
}
