//! `scripts/tarefas-sync-calendario-diff.ts`: as 3 leituras que montam o diff
//! entre as tarefas com prazo e o Google Calendar. A comparação de assinatura
//! (`tarefasAlteradas`) é em memória e fica no núcleo; o `marcar` usa
//! `tasks::buscar_task_ou_erro` e `tasks::atualizar_task`.

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

use crate::{Erro, Resultado};

/// `paraCriar`: o `select`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct ParaCriar {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
}

/// Prazo, aberta e sem evento no Google.
pub async fn para_criar(pool: &SqlitePool) -> Resultado<Vec<ParaCriar>> {
    sqlx::query_as::<_, ParaCriar>(
        r#"SELECT "id", "title", "workspace", "deadline", "deadlineTime" FROM "Task" WHERE ("deadline" IS NOT NULL AND "status" <> 'done' AND "googleEventId" IS NULL)"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// `comEvento`: o `select`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct ComEvento {
    pub id: String,
    pub title: String,
    pub workspace: String,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub google_event_id: Option<String>,
}

/// Prazo, aberta e já com evento no Google (candidatas a atualizar).
pub async fn com_evento(pool: &SqlitePool) -> Resultado<Vec<ComEvento>> {
    sqlx::query_as::<_, ComEvento>(
        r#"SELECT "id", "title", "workspace", "deadline", "deadlineTime", "googleEventId" FROM "Task" WHERE ("deadline" IS NOT NULL AND "status" <> 'done' AND "googleEventId" IS NOT NULL)"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// `paraApagar`: o `select`, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct ParaApagar {
    pub id: String,
    pub title: String,
    pub google_event_id: Option<String>,
}

/// Com evento no Google e concluída ou sem prazo.
pub async fn para_apagar(pool: &SqlitePool) -> Resultado<Vec<ParaApagar>> {
    sqlx::query_as::<_, ParaApagar>(
        r#"SELECT "id", "title", "googleEventId" FROM "Task" WHERE ("googleEventId" IS NOT NULL AND ("status" = 'done' OR "deadline" IS NULL))"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}
