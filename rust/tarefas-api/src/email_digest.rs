//! `app/api/email-digest/route.ts` (o `GET` da lista) e `app/api/email-digest/[id]/route.ts`
//! (o `PATCH` que marca o item como revisado).

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::Value;
use tarefas_dados::modelos::EmailDigestItem;
use tarefas_dados::{SqlitePool, email};

use crate::escrita::{erro400, ler_json, origem_autorizada, tipo_zod};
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
    let status = match &corpo {
        // Só em Rust: "pendente" é o Desfazer do "Marcar como visto".
        Value::Object(m) => match m.get("status").and_then(Value::as_str) {
            Some(s @ ("revisado" | "pendente")) => s,
            _ => return erro(StatusCode::BAD_REQUEST, "status: Invalid literal value, expected \"revisado\""),
        },
        outro => return erro(StatusCode::BAD_REQUEST, &format!(": Expected object, received {}", tipo_zod(outro))),
    };
    if !origem_ok {
        return erro(StatusCode::FORBIDDEN, "untrusted origin");
    }
    match email::buscar(pool, id).await {
        Ok(None) => erro(StatusCode::NOT_FOUND, &format!("EmailDigestItem não encontrado: \"{id}\"")),
        Ok(Some(_)) => match email::mudar_status(pool, id, status).await {
            Ok(item) => json(StatusCode::OK, &item),
            Err(e) => erro(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
        },
        Err(e) => erro(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}

const MAX_LOTE: usize = 3000;

/// `POST /api/email-digest/lote` `{ ids, status }`: marca vários itens de uma vez e devolve só os
/// que mudaram, que servem para desfazer. Só existe em Rust.
pub async fn lote(pool: &SqlitePool, req: Request) -> Response {
    let Some(corpo) = ler_json(req).await else { return erro400("o corpo deve ser um objeto JSON") };
    let status = match corpo["status"].as_str() {
        Some(s @ ("revisado" | "pendente")) => s,
        _ => return erro400("status deve ser revisado ou pendente"),
    };
    let ids: Option<Vec<String>> =
        corpo["ids"].as_array().and_then(|v| v.iter().map(|x| x.as_str().map(String::from)).collect());
    let Some(ids) = ids else { return erro400("ids deve ser uma lista de textos") };
    if ids.len() > MAX_LOTE {
        return erro400("São mais de 3.000 itens. Marque em partes.");
    }
    match email::mudar_status_lote(pool, &ids, status).await {
        Ok(mudados) => json(StatusCode::OK, &serde_json::json!({ "mudados": mudados })),
        Err(e) => erro400(&e.to_string()),
    }
}
