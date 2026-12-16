//! `app/api/jobruns/route.ts`.

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::{SqlitePool, jobrun};

use crate::{erro_interno, json};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Alerta {
    job_name: String,
    scheduled_for: String,
    detail: Option<String>,
}

#[derive(Serialize)]
struct Corpo {
    alertas: Vec<Alerta>,
}

/// `GET`: `{ alertas: runs.map(r => ({ jobName, scheduledFor, detail })) }`.
pub async fn get(pool: &SqlitePool) -> Response {
    match jobrun::alertas_nao_resolvidos(pool).await {
        Ok(runs) => {
            let alertas = runs
                .into_iter()
                .map(|r| Alerta { job_name: r.job_name, scheduled_for: r.scheduled_for, detail: r.detail })
                .collect();
            json(StatusCode::OK, &Corpo { alertas })
        }
        Err(e) => erro_interno(&e.to_string()),
    }
}
