//! `WorkLog`: `lib/worklog.ts`, `lib/jobBackstop.ts` e a parte de
//! `lib/arquivoTarefas.ts` que conta, lê em lote e apaga.

use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::WorkLog;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

pub async fn buscar_por_prompt(pool: &SqlitePool, prompt_id: &str) -> Resultado<Option<WorkLog>> {
    sqlx::query_as::<_, WorkLog>(r#"SELECT * FROM "WorkLog" WHERE "promptId" = ?"#)
        .bind(prompt_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// O `data` de `workLog.create`. `source` ausente = default do banco ("stop-hook").
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkLogNovo {
    pub session_id: String,
    pub prompt_id: Option<String>,
    pub cwd: String,
    pub workspace: Option<String>,
    pub summary: Option<String>,
    pub source: Option<String>,
}

pub async fn criar(pool: &SqlitePool, w: WorkLogNovo) -> Resultado<WorkLog> {
    let mut qb = QueryBuilder::<Sqlite>::new(
        r#"INSERT INTO "WorkLog" ("id", "sessionId", "promptId", "cwd", "workspace", "summary", "createdAt""#,
    );
    if w.source.is_some() {
        qb.push(r#", "source""#);
    }
    qb.push(") VALUES (");
    let mut sep = qb.separated(", ");
    sep.push_bind(cuid::novo())
        .push_bind(w.session_id)
        .push_bind(w.prompt_id)
        .push_bind(w.cwd)
        .push_bind(w.workspace)
        .push_bind(w.summary)
        .push_bind(Ms::agora());
    if let Some(s) = w.source {
        sep.push_bind(s);
    }
    qb.push(") RETURNING *");
    qb.build_query_as::<WorkLog>()
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `findMany({ orderBy: { createdAt: "desc" } })`.
pub async fn listar(pool: &SqlitePool) -> Resultado<Vec<WorkLog>> {
    sqlx::query_as::<_, WorkLog>(r#"SELECT * FROM "WorkLog" ORDER BY "createdAt" DESC"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `findFirst({ where: { sessionId } })`: sem `orderBy`, como no Prisma.
pub async fn primeiro_da_sessao(pool: &SqlitePool, session_id: &str) -> Resultado<Option<WorkLog>> {
    sqlx::query_as::<_, WorkLog>(r#"SELECT * FROM "WorkLog" WHERE "sessionId" = ? LIMIT 1"#)
        .bind(session_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

pub async fn contar_antes_de(pool: &SqlitePool, corte: Ms) -> Resultado<i64> {
    sqlx::query_scalar::<_, i64>(r#"SELECT COUNT(*) FROM "WorkLog" WHERE "createdAt" < ?"#)
        .bind(corte)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

pub async fn lote_antes_de(pool: &SqlitePool, corte: Ms, take: i64) -> Resultado<Vec<WorkLog>> {
    sqlx::query_as::<_, WorkLog>(r#"SELECT * FROM "WorkLog" WHERE "createdAt" < ? ORDER BY "createdAt" ASC LIMIT ?"#)
        .bind(corte)
        .bind(take)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `deleteMany({ where: { id: { in } } })`: devolve quantas linhas saíram.
pub async fn apagar(pool: &SqlitePool, ids: &[String]) -> Resultado<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"DELETE FROM "WorkLog" WHERE "id" IN ("#);
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id.clone());
    }
    qb.push(")");
    Ok(qb.build().execute(pool).await.map_err(Erro::de_sqlx)?.rows_affected())
}

/// O instante do último registro de trabalho das conversas do Claude de cada tarefa. Só existe em Rust.
pub async fn ultimo_por_tarefa(pool: &SqlitePool) -> Resultado<std::collections::HashMap<String, i64>> {
    let v = sqlx::query_as::<_, (String, i64)>(
        r#"SELECT s."taskId", MAX(w."createdAt") FROM "SessaoClaude" s JOIN "WorkLog" w ON w."sessionId" = s."claudeSessionId"
           WHERE s."taskId" IS NOT NULL GROUP BY s."taskId""#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(v.into_iter().collect())
}

/// Os últimos registros com resumo das conversas do Claude ligadas à tarefa.
pub async fn ultimos_da_tarefa(pool: &SqlitePool, task_id: &str, n: i64) -> Resultado<Vec<WorkLog>> {
    sqlx::query_as::<_, WorkLog>(
        r#"SELECT * FROM "WorkLog" WHERE TRIM(COALESCE("summary", '')) <> '' AND "sessionId" IN
           (SELECT "claudeSessionId" FROM "SessaoClaude" WHERE "taskId" = ?) ORDER BY "createdAt" DESC LIMIT ?"#,
    )
    .bind(task_id)
    .bind(n)
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}
