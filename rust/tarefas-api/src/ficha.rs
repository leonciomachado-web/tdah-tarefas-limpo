//! `GET /api/ficha/{id}`: tudo o que a ficha da tarefa mostra, num pedido só. Só existe em Rust.

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, foco, goals, tasks, worklog};

use crate::agora::{bloqueada, pasta};
use crate::escrita::erro400;
use crate::json as resposta;
use crate::tasks_get::hoje_sp;

const REGISTROS: i64 = 3;
const MAX_RESUMO: usize = 280;

/// Uma tarefa citada por outra: só o que basta para o link.
fn citada(t: &Task) -> Value {
    json!({ "id": t.id, "title": t.title, "status": t.status, "deadline": t.deadline })
}

async fn montar(pool: &SqlitePool, id: &str) -> Result<Option<Value>, String> {
    let todas = tasks::listar_tasks(pool, None, None, None).await.map_err(|e| e.to_string())?;
    let Some(t) = todas.iter().find(|t| t.id == id) else { return Ok(None) };
    let achar = |id: &Option<String>| id.as_ref().and_then(|id| todas.iter().find(|o| &o.id == id)).map(citada);
    let abertas: Vec<Task> = todas.iter().filter(|o| o.status != "done").cloned().collect();
    let meta = match &t.goal_id {
        Some(g) => goals::listar(pool).await.map_err(|e| e.to_string())?.into_iter().find(|m| &m.id == g).map(|m| m.title),
        None => None,
    };
    let foco = foco::buscar(pool, id).await.map_err(|e| e.to_string())?;
    let do_claude: Vec<Value> = worklog::ultimos_da_tarefa(pool, id, REGISTROS)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|w| json!({ "data": w.created_at, "resumo": w.summary.unwrap_or_default().chars().take(MAX_RESUMO).collect::<String>() }))
        .collect();
    let hoje = hoje_sp();
    let trabalho = tarefas_dados::worklog::ultimo_por_tarefa(pool).await.map_err(|e| e.to_string())?;
    let handoff = crate::icm::de_varias(&[t], &trabalho, &hoje).await.remove(id).unwrap_or_default();
    Ok(Some(json!({
        "hoje": hoje,
        "tarefa": t,
        "pasta": pasta(t),
        "bloqueada": bloqueada(t, &abertas),
        "mae": achar(&t.parent_id),
        "depende": achar(&t.depends_on_id),
        "filhas": todas.iter().filter(|o| o.parent_id.as_deref() == Some(id)).map(citada).collect::<Vec<_>>(),
        "libera": todas.iter().filter(|o| o.depends_on_id.as_deref() == Some(id)).map(citada).collect::<Vec<_>>(),
        "meta": meta,
        "foco": crate::foco::na_tela(Some(&foco), t),
        "handoff": handoff,
        "doClaude": do_claude,
        "regra": { "frequency": t.frequency, "everyX": t.every_x, "startDate": t.start_date, "repeatDays": t.repeat_days },
    })))
}

pub async fn get(pool: &SqlitePool, id: &str) -> Response {
    match montar(pool, id).await {
        Ok(Some(v)) => resposta(StatusCode::OK, &v),
        Ok(None) => resposta(StatusCode::NOT_FOUND, &json!({ "error": "Task not found." })),
        Err(e) => erro400(&e),
    }
}
