//! `POST /api/lote-dia` `{ mudancas: [{ id, plannedFor }] }`: muda o dia de várias tarefas e devolve
//! `{ antes: [{ id, plannedFor }] }`, que serve de corpo para desfazer. Só existe em Rust.
//!
//! Confere tudo antes de gravar a primeira. Recorrente não muda de dia. Usa o `updateTask` de sempre,
//! então cada mudança gera o seu evento no histórico.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::{SqlitePool, tasks};

use crate::escrita::{erro400, ler_json};
use crate::{json as resposta, tasks_patch};

const LIMITE: usize = 200;

fn dia_valido(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok(),
        _ => false,
    }
}

pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    let Some(lista) = corpo["mudancas"].as_array().filter(|l| !l.is_empty() && l.len() <= LIMITE) else {
        return erro400("mudancas must be a list of 1 to 200 items");
    };
    let mut plano = Vec::new();
    for m in lista {
        let Some(id) = m["id"].as_str() else { return erro400("item sem id") };
        if m.get("plannedFor").is_none_or(|d| !dia_valido(d)) {
            return erro400("plannedFor deve ser uma data AAAA-MM-DD ou null");
        }
        match tasks::buscar_task(pool, id).await {
            Ok(Some(t)) if t.frequency.is_some() => return erro400(&format!("\"{}\" se repete e não muda de dia.", t.title)),
            Ok(Some(t)) => plano.push((t, m["plannedFor"].clone())),
            Ok(None) => return erro400(&format!("tarefa não encontrada: {id}")),
            Err(e) => return erro400(&e.to_string()),
        }
    }
    let mut antes = Vec::new();
    for (t, dia) in plano {
        let campos = Map::from_iter([("plannedFor".to_string(), dia)]);
        if let Err(r) = tasks_patch::atualizar(pool, &t.id, &campos, "ui").await {
            return r;
        }
        antes.push(json!({ "id": t.id, "plannedFor": t.planned_for }));
    }
    resposta(StatusCode::OK, &json!({ "antes": antes }))
}
