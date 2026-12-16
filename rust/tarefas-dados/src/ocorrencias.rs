//! `lib/ocorrencias.ts`: `TaskOcorrencia` (upsert por `(taskId, date)`).

use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::TaskOcorrencia;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// `registrarOcorrencia`: upsert. Na criação, `completed`/`pausado` ausentes
/// valem `false`; na atualização, só os presentes mudam (`isDue` nunca muda).
/// Com nada a atualizar, o Prisma faz SELECT + INSERT; com algo, usa
/// `INSERT ... ON CONFLICT DO UPDATE`. O efeito é o mesmo dos dois jeitos.
pub async fn registrar(
    pool: &SqlitePool,
    task_id: &str,
    date: &str,
    is_due: bool,
    completed: Option<bool>,
    pausado: Option<bool>,
) -> Resultado<TaskOcorrencia> {
    let mut qb = QueryBuilder::<Sqlite>::new(
        r#"INSERT INTO "TaskOcorrencia" ("id", "taskId", "date", "isDue", "completed", "pausado", "createdAt") VALUES ("#,
    );
    qb.push_bind(cuid::novo())
        .push(", ")
        .push_bind(task_id.to_string())
        .push(", ")
        .push_bind(date.to_string())
        .push(", ")
        .push_bind(is_due)
        .push(", ")
        .push_bind(completed.unwrap_or(false))
        .push(", ")
        .push_bind(pausado.unwrap_or(false))
        .push(", ")
        .push_bind(Ms::agora())
        .push(r#") ON CONFLICT ("taskId", "date") DO "#);
    let mut sets: Vec<(&str, bool)> = Vec::new();
    if let Some(c) = completed {
        sets.push(("completed", c));
    }
    if let Some(p) = pausado {
        sets.push(("pausado", p));
    }
    if sets.is_empty() {
        qb.push("NOTHING");
    } else {
        qb.push("UPDATE SET ");
        let mut sep = qb.separated(", ");
        for (n, v) in sets {
            sep.push(format!(r#""{n}" = "#)).push_bind_unseparated(v);
        }
    }
    qb.build().execute(pool).await.map_err(Erro::de_sqlx)?;
    buscar(pool, task_id, date)
        .await?
        .ok_or_else(|| Erro::NaoEncontrado(format!("TaskOcorrencia {task_id} {date}")))
}

/// `findUnique({ where: { taskId_date } })`.
pub async fn buscar(pool: &SqlitePool, task_id: &str, date: &str) -> Resultado<Option<TaskOcorrencia>> {
    sqlx::query_as::<_, TaskOcorrencia>(r#"SELECT * FROM "TaskOcorrencia" WHERE "taskId" = ? AND "date" = ?"#)
        .bind(task_id)
        .bind(date)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `listOcorrenciasNoIntervalo`: SEM `orderBy`, como no Prisma. O WHERE tem a
/// mesma forma do SQL do Prisma para o SQLite escolher o mesmo índice.
pub async fn listar_intervalo(
    pool: &SqlitePool,
    task_ids: &[String],
    de: &str,
    ate: &str,
) -> Resultado<Vec<TaskOcorrencia>> {
    if task_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "TaskOcorrencia" WHERE ("taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for id in task_ids {
        sep.push_bind(id.clone());
    }
    qb.push(r#") AND "date" >= "#).push_bind(de.to_string());
    qb.push(r#" AND "date" <= "#).push_bind(ate.to_string()).push(")");
    qb.build_query_as::<TaskOcorrencia>()
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}
