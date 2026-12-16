//! Consultas dos jobs vigias que chamam o Prisma direto, fora de `lib/` módulo
//! de dados: `lib/jobVigiaWaiting.ts` e `scripts/job-vigia-prazo-fatal.ts`.
//! A regra de negócio (classificar, `ehFatal`, escada) fica no núcleo e na F4.

use serde::Serialize;
use sqlx::{FromRow, SqlitePool};

use crate::modelos::Task;
use crate::{Erro, Resultado};

/// `runJobVigiaWaiting`: `task.findMany({ where: { status: "waiting", frequency: null } })`.
/// A gravação do novo `plannedFor` usa `tasks::atualizar_task`.
pub async fn waiting_sem_recorrencia(pool: &SqlitePool) -> Resultado<Vec<Task>> {
    sqlx::query_as::<_, Task>(r#"SELECT * FROM "Task" WHERE ("status" = 'waiting' AND "frequency" IS NULL)"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// O `select` do vigia de prazo fatal, na ordem do `select`.
#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct TaskComPrazo {
    pub id: String,
    pub description: Option<String>,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub planned_for: Option<String>,
    pub planned_time: Option<String>,
}

/// Título de uma tarefa, para o texto do alerta dizer qual prazo é.
pub async fn titulo(pool: &SqlitePool, id: &str) -> Resultado<Option<String>> {
    sqlx::query_scalar::<_, String>(r#"SELECT "title" FROM "Task" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `job-vigia-prazo-fatal`: `task.findMany({ where: { deadline: { not: null },
/// status: { not: "done" } }, select })`, sem `orderBy`.
pub async fn abertas_com_prazo(pool: &SqlitePool) -> Resultado<Vec<TaskComPrazo>> {
    sqlx::query_as::<_, TaskComPrazo>(
        r#"SELECT "id", "description", "deadline", "deadlineTime", "plannedFor", "plannedTime" FROM "Task" WHERE ("deadline" IS NOT NULL AND "status" <> 'done')"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}
