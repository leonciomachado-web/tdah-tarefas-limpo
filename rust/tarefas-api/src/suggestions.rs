//! `app/api/suggestions/route.ts`, só o `GET` (as decisões em `[id]` ficam no
//! Node até a fatia das escritas).

use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, suggestions};

use crate::json;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    task_id: Option<String>,
    task_title: Option<String>,
    kind: String,
    value: String,
    rationale: String,
    status: String,
    created_at: Ms,
    decided_at: Option<Ms>,
}

#[derive(Serialize)]
struct Corpo {
    suggestions: Vec<Item>,
}

#[derive(Serialize)]
struct CorpoErro {
    error: String,
}

/// O 1º valor de `nome` na query, decodificado como o `URLSearchParams.get`
/// (form-urlencoded: `+` vira espaço, `%XX` decodificado).
fn parametro(query: Option<&str>, nome: &str) -> Option<String> {
    form_urlencoded::parse(query?.as_bytes()).find(|(k, _)| k == nome).map(|(_, v)| v.into_owned())
}

/// `GET`: `status = searchParams.get("status") ?? "pending"`, `taskId = get("taskId") ?? undefined`.
///
/// `listSuggestions` testa os filtros por verdade (`if (filter.status)`): a
/// string vazia (`?status=`) NÃO filtra, e como `"" !== "pending"` também não
/// tira as obsoletas. Por isso vazio vira `None` aqui. Erro: 400 `{ error }`,
/// como o `catch` da rota (o texto da mensagem difere do Prisma: lista D5).
pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let status = parametro(query, "status").unwrap_or_else(|| "pending".to_string());
    let task_id = parametro(query, "taskId");
    let status = Some(status.as_str()).filter(|s| !s.is_empty());
    let task_id = task_id.as_deref().filter(|t| !t.is_empty());
    match suggestions::listar(pool, task_id, status).await {
        Ok(lista) => {
            let suggestions = lista
                .into_iter()
                .map(|c| Item {
                    task_title: c.task.map(|t| t.title),
                    id: c.sugestao.id,
                    task_id: c.sugestao.task_id,
                    kind: c.sugestao.kind,
                    value: c.sugestao.value,
                    rationale: c.sugestao.rationale,
                    status: c.sugestao.status,
                    created_at: c.sugestao.created_at,
                    decided_at: c.sugestao.decided_at,
                })
                .collect();
            json(StatusCode::OK, &Corpo { suggestions })
        }
        Err(e) => json(StatusCode::BAD_REQUEST, &CorpoErro { error: e.to_string() }),
    }
}
