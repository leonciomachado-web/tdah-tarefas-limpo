//! `app/api/worklog/route.ts`: `listWorkLogsBySession` de `lib/worklog.ts`.

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::modelos::WorkLog;
use tarefas_dados::{SqlitePool, worklog};

use crate::{erro_interno, json};

/// `{ sessionId, cwd, workspace, turnos }`, na ordem do objeto do TS.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sessao {
    pub(crate) session_id: String,
    pub(crate) cwd: String,
    pub(crate) workspace: Option<String>,
    pub(crate) turnos: Vec<WorkLog>,
}

#[derive(Serialize)]
struct Corpo {
    sessoes: Vec<Sessao>,
}

/// Agrupa pela 1ª aparição na ordem `createdAt desc` (a ordem de inserção do
/// `Map` do TS); `cwd` e `workspace` vêm do turno mais novo da sessão.
pub(crate) fn agrupar(todos: Vec<WorkLog>) -> Vec<Sessao> {
    let mut sessoes: Vec<Sessao> = Vec::new();
    for log in todos {
        match sessoes.iter_mut().find(|s| s.session_id == log.session_id) {
            Some(s) => s.turnos.push(log),
            None => sessoes.push(Sessao {
                session_id: log.session_id.clone(),
                cwd: log.cwd.clone(),
                workspace: log.workspace.clone(),
                turnos: vec![log],
            }),
        }
    }
    sessoes
}

/// `GET`: sem `try/catch` na rota, então falha vira 500.
pub async fn get(pool: &SqlitePool) -> Response {
    match worklog::listar(pool).await {
        Ok(todos) => json(StatusCode::OK, &Corpo { sessoes: agrupar(todos) }),
        Err(e) => erro_interno(&e.to_string()),
    }
}
