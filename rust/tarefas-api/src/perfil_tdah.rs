//! `app/api/perfil-tdah/route.ts`: `GET` e `PATCH`.
//!
//! O `PATCH`, na ordem da rota: JSON (400 fixo), zod `patchPerfilSchema` (três
//! `z.string().nullable().optional()`; mensagens juntadas por "; ", na ordem do schema), guarda
//! de origem (403) e `updatePerfilTdah`, um upsert da linha id=1, com 200 `perfilResponse`.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::perfil::{self, PerfilParcial};
use tarefas_dados::SqlitePool;

use crate::escrita::{ler_json, origem_autorizada, tipo_zod};
use crate::{erro_interno, json};

/// `perfilResponse(perfil)`: sem o `id`, na ordem do objeto do TS.
#[derive(Serialize)]
struct Perfil {
    diagnosticos: Option<String>,
    gatilhos: Option<String>,
    regulacao: Option<String>,
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

fn erro(status: StatusCode, msg: &str) -> Response {
    json(status, &CorpoErro { error: msg })
}

fn responder(p: tarefas_dados::modelos::PerfilTdah) -> Response {
    json(StatusCode::OK, &Perfil { diagnosticos: p.diagnosticos, gatilhos: p.gatilhos, regulacao: p.regulacao })
}

/// `GET`: `getPerfilTdah()` faz upsert da linha id=1.
pub async fn get(pool: &SqlitePool) -> Response {
    match perfil::get_perfil_tdah(pool).await {
        Ok(p) => responder(p),
        Err(e) => erro_interno(&e.to_string()),
    }
}

/// Um campo `z.string().nullable().optional()`.
fn texto_zod(m: &Map<String, Value>, k: &str, erros: &mut Vec<String>) -> Option<Option<String>> {
    match m.get(k) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::String(s)) => Some(Some(s.clone())),
        Some(outro) => {
            erros.push(format!("{k}: Expected string, received {}", tipo_zod(outro)));
            None
        }
    }
}

pub async fn patch(pool: &SqlitePool, req: Request) -> Response {
    let origem_ok = origem_autorizada(req.headers());
    let Some(corpo) = ler_json(req).await else {
        return erro(StatusCode::BAD_REQUEST, "request body is not valid JSON");
    };
    let m = match &corpo {
        Value::Object(m) => m,
        outro => return erro(StatusCode::BAD_REQUEST, &format!(": Expected object, received {}", tipo_zod(outro))),
    };
    let mut erros = Vec::new();
    let diagnosticos = texto_zod(m, "diagnosticos", &mut erros);
    let gatilhos = texto_zod(m, "gatilhos", &mut erros);
    let regulacao = texto_zod(m, "regulacao", &mut erros);
    if !erros.is_empty() {
        return erro(StatusCode::BAD_REQUEST, &erros.join("; "));
    }
    if !origem_ok {
        return erro(StatusCode::FORBIDDEN, "untrusted origin");
    }
    match perfil::update_perfil_tdah(pool, PerfilParcial { diagnosticos, gatilhos, regulacao }).await {
        Ok(p) => responder(p),
        Err(e) => erro_interno(&e.to_string()),
    }
}
