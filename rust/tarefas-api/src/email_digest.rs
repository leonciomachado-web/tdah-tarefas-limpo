//! `app/api/email-digest/route.ts` (o `GET` da lista) e `app/api/email-digest/[id]/route.ts`
//! (o `PATCH` que marca o item como revisado).

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::Value;
use tarefas_dados::modelos::EmailDigestItem;
use tarefas_dados::{SqlitePool, email};

use crate::escrita::{ler_json, origem_autorizada, tipo_zod};
use crate::{erro_interno, json};

#[derive(Serialize)]
struct Corpo {
    itens: Vec<EmailDigestItem>,
}

/// `GET`: `listEmailDigestItems({ status: "pendente" })`, `createdAt desc`.
/// Sem `try/catch` na rota, então falha vira 500.
pub async fn get(pool: &SqlitePool) -> Response {
    match email::listar(pool, Some("pendente"), None).await {
        Ok(itens) => json(StatusCode::OK, &Corpo { itens }),
        Err(e) => erro_interno(&e.to_string()),
    }
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

fn erro(status: StatusCode, msg: &str) -> Response {
    json(status, &CorpoErro { error: msg })
}

/// `PATCH /api/email-digest/[id]`, na ordem da rota: JSON (400 fixo), zod
/// `{ status: z.literal("revisado") }` (400 com `caminho: mensagem`), guarda de origem (403),
/// `marcarEmailDigestItemRevisado` (404 se não existe; outro erro, 500 com a mensagem).
pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let origem_ok = origem_autorizada(req.headers());
    let Some(corpo) = ler_json(req).await else {
        return erro(StatusCode::BAD_REQUEST, "request body is not valid JSON");
    };
    match &corpo {
        Value::Object(m) => {
            if m.get("status").and_then(Value::as_str) != Some("revisado") {
                return erro(StatusCode::BAD_REQUEST, "status: Invalid literal value, expected \"revisado\"");
            }
        }
        outro => return erro(StatusCode::BAD_REQUEST, &format!(": Expected object, received {}", tipo_zod(outro))),
    }
    if !origem_ok {
        return erro(StatusCode::FORBIDDEN, "untrusted origin");
    }
    match email::buscar(pool, id).await {
        Ok(None) => erro(StatusCode::NOT_FOUND, &format!("EmailDigestItem não encontrado: \"{id}\"")),
        Ok(Some(_)) => match email::marcar_revisado(pool, id).await {
            Ok(item) => json(StatusCode::OK, &item),
            Err(e) => erro(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        },
        Err(e) => erro(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
