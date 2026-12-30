//! `GET /api/config`: o que a tela precisa e depende da máquina. Só existe em Rust e, no modo com Node,
//! em `app/api/config/route.ts`.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use crate::json;

#[derive(Serialize)]
struct Corpo {
    /// Endereço de cada conta de e-mail, pelo nome da conta.
    contas: BTreeMap<&'static str, String>,
}

pub fn get() -> Response {
    json(StatusCode::OK, &Corpo { contas: tarefas_dados::local::emails().into_iter().collect() })
}
