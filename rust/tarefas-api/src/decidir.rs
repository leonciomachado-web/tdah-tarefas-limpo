//! `GET /api/decidir`: a fila de decisões da tela Decidir, uma pergunta por item. Só existe em Rust
//! não muda tarefa. `POST` `{ manter: taskId }` grava o "Manter" no histórico. Com `?resumo=1`, devolve só as contagens (o topo de todas as telas usa `total`).

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use chrono::{DateTime, NaiveDate};
use serde_json::{Value, json};
use tarefas_dados::modelos::{Task, TaskEvento};
use tarefas_dados::suggestions::ComTask;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, goals, suggestions, tasks};

use crate::escrita::{erro400, ler_json};
use crate::json as resposta;
use crate::tasks_get::{hoje_sp, param};

const DIA_MS: i64 = 86_400_000;
const ESPERA_DIAS: i64 = 7;
const ADIAMENTOS: usize = 3;
const JANELA_DIAS: i64 = 60;

/// O que pede uma decisão, na ordem da fila. Cada tarefa entra só num dos três últimos.
struct Fila {
    sugestoes: Vec<ComTask>,
    abertas_e_feitas: Vec<Task>,
    /// Posição em `abertas_e_feitas` e há quantos dias espera.
    esperando: Vec<(usize, i64)>,
    /// Posição e quantas vezes foi adiada.
    adiadas: Vec<(usize, usize)>,
    sem_resumo: Vec<usize>,
}

fn preenchido(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

/// O dia civil em São Paulo de um instante.
fn dia_de(ms: Ms) -> Option<NaiveDate> {
    Some(DateTime::from_timestamp_millis(ms.0)?.with_timezone(&chrono_tz::America::Sao_Paulo).date_naive())
}

/// Há quantos dias espera, se já passou do limite. `eventos` vêm do mais novo para o mais velho.
fn dias_esperando(t: &Task, eventos: &[TaskEvento], hoje: &str) -> Option<i64> {
    // Reagendada (por "Cobrar hoje" ou à mão): já tem dia para ser vista.
    if t.status != "waiting" || preenchido(&t.planned_for).is_some_and(|d| d >= hoje) {
        return None;
    }
    let desde = eventos
        .iter()
        .find(|e| e.campo == "status" && e.valor_novo.as_deref() == Some("waiting"))
        .map_or(t.updated_at, |e| e.created_at);
    let dias = (NaiveDate::parse_from_str(hoje, "%Y-%m-%d").ok()? - dia_de(desde)?).num_days();
    (dias >= ESPERA_DIAS).then_some(dias)
}

/// Quantas vezes o dia foi empurrado para a frente, se já passou do limite. Sem dia marcado não há
/// o que perguntar: é assim que "Tirar do calendário" encerra o assunto. Em espera também não:
/// remarcar a conferência não é adiar (the user, 28/12/2026).
fn vezes_adiada(t: &Task, eventos: &[TaskEvento], agora: Ms) -> Option<usize> {
    if t.status == "waiting" || t.frequency.is_some() || preenchido(&t.planned_for).is_none() {
        return None;
    }
    // Os adiamentos contam a partir do último "Manter". `eventos` vêm do mais novo para o mais velho.
    let vezes = eventos
        .iter()
        .take_while(|e| e.campo != "manter")
        .filter(|e| e.campo == "plannedFor" && e.created_at.0 >= agora.0 - JANELA_DIAS * DIA_MS)
        .filter(|e| matches!((preenchido(&e.valor_antigo), preenchido(&e.valor_novo)), (Some(a), Some(n)) if n > a))
        .count();
    (vezes >= ADIAMENTOS).then_some(vezes)
}

async fn juntar(pool: &SqlitePool, hoje: &str, agora: Ms) -> Result<Fila, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let mut sugestoes = suggestions::listar(pool, None, Some("pending")).await.map_err(texto)?;
    sugestoes.sort_by(|a, b| (a.sugestao.created_at.0, &a.sugestao.id).cmp(&(b.sugestao.created_at.0, &b.sugestao.id)));
    let todas = tasks::listar_tasks(pool, None, None, None).await.map_err(texto)?;

    let mut por_tarefa: HashMap<String, Vec<TaskEvento>> = HashMap::new();
    for e in tasks::listar_eventos_das_abertas(pool).await.map_err(texto)? {
        por_tarefa.entry(e.task_id.clone()).or_default().push(e);
    }

    let (mut esperando, mut adiadas, mut sem_resumo) = (Vec::new(), Vec::new(), Vec::new());
    for (i, t) in todas.iter().enumerate().filter(|(_, t)| t.status != "done") {
        let eventos = por_tarefa.get(&t.id).map_or(&[][..], Vec::as_slice);
        if let Some(dias) = dias_esperando(t, eventos, hoje) {
            esperando.push((i, dias));
        } else if let Some(vezes) = vezes_adiada(t, eventos, agora) {
            adiadas.push((i, vezes));
        } else if t.description.as_deref().is_none_or(|d| d.trim().is_empty()) {
            sem_resumo.push(i);
        }
    }
    Ok(Fila { sugestoes, abertas_e_feitas: todas, esperando, adiadas, sem_resumo })
}

/// `value` de `newTask` e `newGoal` já lido; `None` = veio com defeito.
fn proposta(kind: &str, value: &str) -> Option<Value> {
    let v: Value = serde_json::from_str(value).ok()?;
    let texto = |k: &str| v[k].as_str().is_some_and(|s| !s.trim().is_empty());
    let ok = texto("title") && (kind != "newTask" || texto("workspace"));
    ok.then_some(v)
}

pub(crate) async fn montar(pool: &SqlitePool, hoje: &str, agora: Ms) -> Result<Value, String> {
    let fila = juntar(pool, hoje, agora).await?;
    let metas = goals::listar(pool).await.map_err(|e| e.to_string())?;
    let todas = &fila.abertas_e_feitas;
    let titulo_de = |id: &str| todas.iter().find(|t| t.id == id).map(|t| t.title.as_str());
    let meta_de = |id: &str| metas.iter().find(|m| m.id == id).map(|m| m.title.as_str());
    let citar = |t: &Task| json!({ "id": t.id, "title": t.title });

    let mut itens: Vec<Value> = fila
        .sugestoes
        .iter()
        .map(|c| {
            let s = &c.sugestao;
            let t = c.task.as_ref();
            // `antigo` é o que o Desfazer grava de volta; `atual` é o mesmo, escrito para ler.
            let antigo = t.and_then(|t| match s.kind.as_str() {
                "plannedFor" => t.planned_for.as_deref(),
                "deadline" => t.deadline.as_deref(),
                "priority" => t.priority.as_deref(),
                "parent" => t.parent_id.as_deref(),
                "dependsOn" => t.depends_on_id.as_deref(),
                "linkGoal" => t.goal_id.as_deref(),
                _ => None,
            });
            let lida = matches!(s.kind.as_str(), "newTask" | "newGoal").then(|| proposta(&s.kind, &s.value)).flatten();
            let (nome_valor, atual) = match s.kind.as_str() {
                "parent" | "dependsOn" => (titulo_de(&s.value), antigo.and_then(titulo_de)),
                "linkGoal" => (meta_de(&s.value), antigo.and_then(meta_de)),
                // O objetivo de cima, para o cartão mostrar tudo o que o aceite grava.
                "newGoal" => (lida.as_ref().and_then(|p| p["parentGoalId"].as_str()).and_then(meta_de), None),
                _ => (None, antigo),
            };
            let passos: Option<Vec<String>> =
                (s.kind == "breakdown").then(|| serde_json::from_str(&s.value).ok()).flatten();
            json!({
                "tipo": "sugestao",
                "chave": format!("sugestao:{}", s.id),
                "id": s.id,
                "kind": s.kind,
                "value": s.value,
                "rationale": s.rationale,
                "createdAt": s.created_at,
                "tarefa": t.map(citar),
                "nomeValor": nome_valor,
                "atual": atual,
                "antigo": antigo,
                "proposta": lida,
                "passos": passos,
            })
        })
        .collect();

    let de_tarefa = |tipo: &str, i: usize| {
        let t = &todas[i];
        json!({ "tipo": tipo, "chave": format!("{tipo}:{}", t.id), "tarefa": citar(t), "plannedFor": t.planned_for })
    };
    itens.extend(fila.esperando.iter().map(|(i, dias)| {
        let mut v = de_tarefa("esperando", *i);
        v["dias"] = json!(dias);
        v
    }));
    itens.extend(fila.adiadas.iter().map(|(i, vezes)| {
        let mut v = de_tarefa("adiada", *i);
        v["vezes"] = json!(vezes);
        v
    }));
    itens.extend(fila.sem_resumo.iter().map(|i| de_tarefa("semResumo", *i)));
    Ok(json!({ "hoje": hoje, "itens": itens }))
}

/// As mesmas contagens, sem montar os itens. `total` são só as propostas da IA: é o que o topo
/// mostra, porque a tela ainda esconde o que já foi mantido neste computador.
async fn contar(pool: &SqlitePool, hoje: &str, agora: Ms) -> Result<Value, String> {
    let f = juntar(pool, hoje, agora).await?;
    Ok(json!({
        "total": f.sugestoes.len(),
        "porTipo": {
            "sugestao": f.sugestoes.len(),
            "esperando": f.esperando.len(),
            "adiada": f.adiadas.len(),
            "semResumo": f.sem_resumo.len(),
        },
    }))
}

/// "Manter" uma tarefa adiada: só pergunta de novo depois de mais 3 adiamentos.
pub async fn manter(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    let Some(id) = corpo["manter"].as_str() else { return erro400("manter must be the task id") };
    match tasks::buscar_task(pool, id).await {
        Ok(Some(t)) if t.status != "done" => {}
        Ok(_) => return erro400("Task not found or already done."),
        Err(e) => return erro400(&e.to_string()),
    }
    match tasks::criar_evento(pool, id, "manter", None, None, "ui").await {
        Ok(_) => resposta(StatusCode::OK, &json!({ "ok": true })),
        Err(e) => erro400(&e.to_string()),
    }
}

pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let (hoje, agora) = (hoje_sp(), Ms::agora());
    let r = if param(query, "resumo").as_deref() == Some("1") { contar(pool, &hoje, agora).await } else { montar(pool, &hoje, agora).await };
    match r {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}
