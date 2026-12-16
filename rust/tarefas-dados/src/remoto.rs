//! `mcp-remoto/dados.ts`: as consultas do MCP remoto, SÓ LEITURA, sempre
//! filtradas pelos workspaces permitidos ao cliente OAuth.
//!
//! Fato do log do Prisma: `workspace: { in: [] }` vira `1=0` (nenhuma linha),
//! nunca um `IN ()` inválido. `em_lista` reproduz isso; é a trava que impede
//! uma lista vazia de virar "todos os workspaces".

use serde::Serialize;
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// Empurra `"coluna" IN (?, ...)`, ou `1=0` quando a lista é vazia (como o Prisma).
fn em_lista(qb: &mut QueryBuilder<'_, Sqlite>, coluna: &str, valores: &[String]) {
    if valores.is_empty() {
        qb.push("1=0");
        return;
    }
    qb.push(format!(r#""{coluna}" IN ("#));
    let mut sep = qb.separated(", ");
    for v in valores {
        sep.push_bind(v.clone());
    }
    qb.push(")");
}

/// Filtro de `listarTarefas` (os campos de `FiltroTarefas` usados no `where`).
#[derive(Debug, Default)]
pub struct Filtro<'a> {
    pub workspace: Option<&'a str>,
    pub status: Option<&'a str>,
    pub due_before: Option<&'a str>,
}

/// As colunas leves de `listarTarefas`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TarefaLeve {
    pub id: String,
    pub status: String,
    pub planned_for: Option<String>,
    pub deadline: Option<String>,
    pub order: i64,
    pub created_at: Ms,
}

/// `listarTarefas`, consulta 1. Workspace explícito vence a lista (igual ao
/// original: a checagem de permissão do workspace explícito é da rota);
/// status ausente = "não concluídas"; `dueBefore` filtra `plannedFor`.
/// String vazia conta como ausente, como o `?:` do TS.
pub async fn tarefas_leves(pool: &SqlitePool, f: &Filtro<'_>, permitidos: &[String]) -> Resultado<Vec<TarefaLeve>> {
    let mut qb = QueryBuilder::<Sqlite>::new(
        r#"SELECT "id", "status", "plannedFor", "deadline", "order", "createdAt" FROM "Task" WHERE ("#,
    );
    match f.workspace.filter(|w| !w.is_empty()) {
        Some(w) => {
            qb.push(r#""workspace" = "#).push_bind(w.to_string());
        }
        None => em_lista(&mut qb, "workspace", permitidos),
    }
    match f.status.filter(|s| !s.is_empty()) {
        Some(s) => {
            qb.push(r#" AND "status" = "#).push_bind(s.to_string());
        }
        None => {
            qb.push(r#" AND "status" <> 'done'"#);
        }
    }
    if let Some(d) = f.due_before.filter(|d| !d.is_empty()) {
        qb.push(r#" AND "plannedFor" <= "#).push_bind(d.to_string());
    }
    qb.push(")");
    qb.build_query_as::<TarefaLeve>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

/// `SELECT_TAREFA` do MCP remoto: lista positiva, na mesma ordem.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TarefaBruta {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub workspace: String,
    pub status: String,
    pub planned_for: Option<String>,
    pub planned_time: Option<String>,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub priority: Option<String>,
    pub source_path: Option<String>,
    pub source_session_id: Option<String>,
}

const COLUNAS_BRUTA: &str = r#"SELECT "id", "title", "description", "workspace", "status", "plannedFor", "plannedTime", "deadline", "deadlineTime", "priority", "sourcePath", "sourceSessionId" FROM "Task" WHERE "#;

/// `listarTarefas`, consulta 2: colunas completas das escolhidas, sem `orderBy`.
pub async fn tarefas_por_ids(pool: &SqlitePool, ids: &[String]) -> Resultado<Vec<TarefaBruta>> {
    let mut qb = QueryBuilder::<Sqlite>::new(COLUNAS_BRUTA);
    em_lista(&mut qb, "id", ids);
    qb.build_query_as::<TarefaBruta>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

/// `verTarefa`: `findFirst({ where: { id, workspace: { in: permitidos } }, select })`.
pub async fn ver_tarefa(pool: &SqlitePool, id: &str, permitidos: &[String]) -> Resultado<Option<TarefaBruta>> {
    let mut qb = QueryBuilder::<Sqlite>::new(COLUNAS_BRUTA);
    qb.push(r#"("id" = "#).push_bind(id.to_string()).push(" AND ");
    em_lista(&mut qb, "workspace", permitidos);
    qb.push(") LIMIT 1");
    qb.build_query_as::<TarefaBruta>().fetch_optional(pool).await.map_err(Erro::de_sqlx)
}

/// O `select` de `listarObjetivos` sobre `Task`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TaskDeObjetivo {
    pub id: String,
    pub status: String,
    pub goal_id: Option<String>,
}

/// `listarObjetivos`, 2ª consulta (a 1ª é `goals::listar`).
pub async fn tasks_de_objetivos(pool: &SqlitePool, permitidos: &[String]) -> Resultado<Vec<TaskDeObjetivo>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id", "status", "goalId" FROM "Task" WHERE ("goalId" IS NOT NULL AND "#);
    em_lista(&mut qb, "workspace", permitidos);
    qb.push(")");
    qb.build_query_as::<TaskDeObjetivo>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}
