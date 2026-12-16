//! `lib/goals.ts`: chamadas do Prisma sobre `Goal`, e as duas consultas
//! auxiliares de `listGoalsArvore` (tasks com meta, eventos de criação).

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::{Goal, dupla};
use crate::settings::{Valor, ligar};
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// `findMany({ orderBy: { createdAt: "asc" } })`.
pub async fn listar(pool: &SqlitePool) -> Resultado<Vec<Goal>> {
    sqlx::query_as::<_, Goal>(r#"SELECT * FROM "Goal" ORDER BY "createdAt" ASC"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

pub async fn buscar(pool: &SqlitePool, id: &str) -> Resultado<Option<Goal>> {
    sqlx::query_as::<_, Goal>(r#"SELECT * FROM "Goal" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `prisma.goal.create`: `status` e `concluidasArquivadas` ficam no default do banco.
pub async fn criar(
    pool: &SqlitePool,
    title: &str,
    description: Option<&str>,
    parent_goal_id: Option<&str>,
) -> Resultado<Goal> {
    let agora = Ms::agora();
    sqlx::query_as::<_, Goal>(
        r#"INSERT INTO "Goal" ("id", "title", "description", "parentGoalId", "createdAt", "updatedAt")
           VALUES (?, ?, ?, ?, ?, ?) RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(title)
    .bind(description)
    .bind(parent_goal_id)
    .bind(agora)
    .bind(agora)
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// O `data` de `prisma.goal.update` (ausente = não mexe; `null` = NULL).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoalParcial {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "dupla")]
    pub description: Option<Option<String>>,
    pub status: Option<String>,
    #[serde(default, deserialize_with = "dupla")]
    pub completed_at: Option<Option<Ms>>,
    #[serde(default, deserialize_with = "dupla")]
    pub parent_goal_id: Option<Option<String>>,
}

/// Mesma regra do `task.update`: `data` vazio só lê; senão UPDATE com
/// `updatedAt`; sem linha, `NaoEncontrado`.
pub async fn atualizar(pool: &SqlitePool, id: &str, d: GoalParcial) -> Resultado<Goal> {
    let mut col: Vec<(&str, Valor)> = Vec::new();
    if let Some(v) = d.title {
        col.push(("title", Valor::Texto(Some(v))));
    }
    if let Some(v) = d.description {
        col.push(("description", Valor::Texto(v)));
    }
    if let Some(v) = d.status {
        col.push(("status", Valor::Texto(Some(v))));
    }
    if let Some(v) = d.completed_at {
        col.push(("completedAt", Valor::Int(v.map(|m| m.0))));
    }
    if let Some(v) = d.parent_goal_id {
        col.push(("parentGoalId", Valor::Texto(v)));
    }
    if col.is_empty() {
        return buscar(pool, id).await?.ok_or_else(|| Erro::NaoEncontrado(format!("Goal {id}")));
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"UPDATE "Goal" SET "#);
    for (n, v) in col {
        qb.push(format!(r#""{n}" = "#));
        ligar(&mut qb, v);
        qb.push(", ");
    }
    qb.push(r#""updatedAt" = "#).push_bind(Ms::agora());
    qb.push(r#" WHERE "id" = "#).push_bind(id.to_string());
    qb.push(" RETURNING *");
    qb.build_query_as::<Goal>()
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| Erro::NaoEncontrado(format!("Goal {id}")))
}

/// O `select` de `listGoalsArvore` sobre `Task`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TaskDaMeta {
    pub id: String,
    pub title: String,
    pub status: String,
    pub workspace: String,
    pub goal_id: Option<String>,
}

/// `task.findMany({ where: { goalId: { not: null } }, select })`: SEM `orderBy`.
pub async fn listar_tasks_com_meta(pool: &SqlitePool) -> Resultado<Vec<TaskDaMeta>> {
    sqlx::query_as::<_, TaskDaMeta>(
        r#"SELECT "id", "title", "status", "workspace", "goalId" FROM "Task" WHERE "goalId" IS NOT NULL"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct OrigemDaCriacao {
    pub task_id: String,
    pub origem: String,
}

/// `taskEvento.findMany({ where: { taskId: { in }, campo: "criada" }, select })`.
/// Lista vazia: o Prisma manda `1=0` e devolve `[]`.
pub async fn listar_origens_de_criacao(pool: &SqlitePool, task_ids: &[String]) -> Resultado<Vec<OrigemDaCriacao>> {
    if task_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "taskId", "origem" FROM "TaskEvento" WHERE ("taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for id in task_ids {
        sep.push_bind(id.clone());
    }
    qb.push(r#") AND "campo" = 'criada')"#);
    qb.build_query_as::<OrigemDaCriacao>()
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}
