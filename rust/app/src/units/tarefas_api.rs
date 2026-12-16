//! Cola da porta da frente para `tarefas-api`: escrita uma vez; o roteamento e
//! o kill switch (`RUST_ANYTHING_UNIT_TAREFAS_API=original`) ficam em `mod.rs`.

use std::collections::HashMap;

use axum::extract::Request;
use axum::response::Response;

/// `route` é a rota como foi ligada (`GET /api/jobruns`), `params` os do caminho.
pub async fn handle(route: &str, params: HashMap<String, String>, req: Request) -> Response {
    tarefas_api::responder(route, params, req).await
}
