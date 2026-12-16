//! `app/api/tasks/[id]/eventos/route.ts`: o histórico de uma tarefa.
//!
//! `listEventos(id)` = `findMany({ where: { taskId }, orderBy: { createdAt: "desc" } })`. Id sem
//! tarefa devolve lista vazia (não 404). Erro da consulta: 500 com a mensagem fixa do `catch`.

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::modelos::TaskEvento;
use tarefas_dados::{SqlitePool, tasks};

use crate::json;

#[derive(Serialize)]
struct Corpo {
    eventos: Vec<TaskEvento>,
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

/// `GET`: `params.id` já chega decodificado (o Next e o `Path` do axum decodificam `%XX`).
pub async fn get(pool: &SqlitePool, id: &str) -> Response {
    match tasks::listar_eventos(pool, id).await {
        Ok(eventos) => json(StatusCode::OK, &Corpo { eventos }),
        Err(e) => {
            eprintln!("GET /api/tasks/[id]/eventos falhou: {e}");
            json(StatusCode::INTERNAL_SERVER_ERROR, &CorpoErro { error: "Não foi possível carregar o histórico." })
        }
    }
}
