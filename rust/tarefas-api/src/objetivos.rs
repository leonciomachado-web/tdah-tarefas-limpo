//! `app/api/objetivos/[raizId]/route.ts`: a raiz e as etapas de um caso.
//!
//! `tarefasDoCaso(raizId)` devolve `[raiz, ...descendentes]` (busca por níveis,
//! com guarda de visitadas). Com 0 ou 1 item: 404. Senão `{ raiz, etapas }`,
//! com as etapas = o caso inteiro reordenado por `createdAt` asc. O `sort` do
//! JS é estável; o `sort_by_key` também: empates mantêm a ordem da busca.

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, casos};

use crate::json;

#[derive(Serialize)]
struct Corpo<'a> {
    raiz: &'a Task,
    etapas: Vec<&'a Task>,
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

/// `GET`: `params.raizId` já chega decodificado (o Next e o `Path` do axum
/// decodificam `%XX`). Erro da consulta: 400 `{ error }`, como o `catch` (o
/// texto da mensagem difere do Prisma: lista D5, igual a goals e suggestions).
pub async fn get(pool: &SqlitePool, raiz_id: &str) -> Response {
    match casos::tarefas_do_caso(pool, raiz_id).await {
        Ok(tarefas) => {
            let Some(raiz) = tarefas.first().filter(|_| tarefas.len() > 1) else {
                return json(StatusCode::NOT_FOUND, &CorpoErro { error: "objetivo não encontrado" });
            };
            let mut etapas: Vec<&Task> = tarefas.iter().collect();
            etapas.sort_by_key(|t| t.created_at);
            json(StatusCode::OK, &Corpo { raiz, etapas })
        }
        Err(e) => json(StatusCode::BAD_REQUEST, &CorpoErro { error: &e.to_string() }),
    }
}
