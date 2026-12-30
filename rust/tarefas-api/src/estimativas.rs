//! `GET /api/estimativas`: quanto se previu e quanto o contador mediu nas tarefas concluídas. Só
//! existe em Rust. Só lê; não corrige duração nenhuma.
//!
//! Medido = contador que terminou porque você concluiu, pausou ou trocou de tarefa. Corte por
//! esquecimento e fim de conversa são presumidos e ficam fora da conta.

use std::collections::HashMap;

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, tasks, timeentries};

use crate::escrita::erro400;
use crate::json as resposta;

const MEDIDOS: [&str; 3] = ["executada", "pausada", "trocou"];
const MINIMO: usize = 5;
const MAX_LISTA: usize = 20;

/// A mediana de real dividido por previsto; `null` com poucas medidas.
fn razao(mut v: Vec<f64>) -> Value {
    if v.len() < MINIMO {
        return Value::Null;
    }
    v.sort_by(f64::total_cmp);
    let meio = v.len() / 2;
    json!(if v.len() % 2 == 1 { v[meio] } else { (v[meio - 1] + v[meio]) / 2.0 })
}

struct Medida {
    tarefa: Task,
    previsto: i64,
    real: i64,
}

async fn medidas(pool: &SqlitePool) -> tarefas_dados::Resultado<Vec<Medida>> {
    // Quem se repete fica fora: a previsão é de uma vez e o contador soma todas.
    let feitas: Vec<Task> = tasks::listar_tasks(pool, None, None, None)
        .await?
        .into_iter()
        .filter(|t| t.status == "done" && t.frequency.is_none() && t.estimate_min.is_some_and(|m| m > 0))
        .collect();
    let ids: Vec<String> = feitas.iter().map(|t| t.id.clone()).collect();
    let mut soma: HashMap<String, i64> = HashMap::new();
    for e in timeentries::listar_das_tasks(pool, &ids).await? {
        let medido = e.end_reason.as_deref().is_some_and(|r| MEDIDOS.contains(&r));
        if let Some(fim) = e.ended_at.filter(|_| medido) {
            *soma.entry(e.task_id).or_default() += fim.0 - e.started_at.0;
        }
    }
    let desistidas = tasks::desistidas(pool).await?;
    let mut v = Vec::new();
    for t in feitas {
        let real = (soma.get(&t.id).copied().unwrap_or(0) + 30_000) / 60_000;
        // "Não vou fazer" também termina em `done`: o tempo dela não mede a tarefa.
        if real < 1 || desistidas.contains(&t.id) {
            continue;
        }
        v.push(Medida { previsto: t.estimate_min.unwrap_or_default(), real, tarefa: t });
    }
    v.sort_by_key(|m| std::cmp::Reverse(m.tarefa.completed_at.map(|c| c.0)));
    Ok(v)
}

pub(crate) async fn montar(pool: &SqlitePool) -> Result<Value, String> {
    let v = medidas(pool).await.map_err(|e| e.to_string())?;
    let razoes = |area: Option<&str>| -> Vec<f64> {
        v.iter()
            .filter(|m| area.is_none_or(|a| m.tarefa.workspace == a))
            .map(|m| m.real as f64 / m.previsto as f64)
            .collect()
    };
    let grupo = |area: Option<&str>| {
        let r = razoes(area);
        json!({ "area": area, "medidas": r.len(), "razao": razao(r) })
    };
    let mut areas: Vec<&str> = v.iter().map(|m| m.tarefa.workspace.as_str()).collect();
    areas.sort_unstable();
    areas.dedup();
    Ok(json!({
        "minimo": MINIMO,
        "geral": grupo(None),
        "areas": areas.into_iter().map(|a| grupo(Some(a))).collect::<Vec<_>>(),
        "tarefas": v.iter().take(MAX_LISTA).map(|m| json!({
            "id": m.tarefa.id, "title": m.tarefa.title, "workspace": m.tarefa.workspace,
            "previstoMin": m.previsto, "realMin": m.real, "concluidaEm": m.tarefa.completed_at,
        })).collect::<Vec<_>>(),
    }))
}

pub async fn get(pool: &SqlitePool) -> Response {
    match montar(pool).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}
