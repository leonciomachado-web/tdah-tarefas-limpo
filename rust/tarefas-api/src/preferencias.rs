//! Horário de trabalho e almoço (`/api/settings/dia`). Só existe em Rust.
//!
//! `GET` devolve `{ workStart, workEnd, lunchMin }`. `PATCH` aceita os mesmos campos (ausente não
//! mexe) e devolve como ficou mais `antes`, que serve de corpo para desfazer.

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::SqlitePool;
use tarefas_dados::modelos::Settings;
use tarefas_dados::settings::{self, SettingsParcial};

use crate::escrita::{erro400, ler_json};
use crate::json as resposta;

const MAX_ALMOCO: i64 = 240;

fn corpo(s: &Settings) -> Value {
    json!({ "workStart": s.work_start, "workEnd": s.work_end, "lunchMin": s.lunch_min })
}

/// `HH:MM` de um relógio de 24 horas.
fn hora_valida(h: &str) -> bool {
    let forma = h.len() == 5 && h.bytes().enumerate().all(|(i, c)| if i == 2 { c == b':' } else { c.is_ascii_digit() });
    forma && chrono::NaiveTime::parse_from_str(h, "%H:%M").is_ok()
}

fn hora(m: &Map<String, Value>, k: &str) -> Result<Option<String>, &'static str> {
    match m.get(k) {
        None => Ok(None),
        Some(Value::String(h)) if hora_valida(h) => Ok(Some(h.clone())),
        Some(_) => Err("Write the time as 08:30."),
    }
}

fn almoco(m: &Map<String, Value>) -> Result<Option<i64>, &'static str> {
    match m.get("lunchMin") {
        None => Ok(None),
        Some(v) => v.as_i64().filter(|n| (0..=MAX_ALMOCO).contains(n)).map(Some).ok_or("Lunch goes from 0 to 240 minutes."),
    }
}

pub async fn get(pool: &SqlitePool) -> Response {
    match settings::get_settings(pool).await {
        Ok(s) => resposta(StatusCode::OK, &corpo(&s)),
        Err(e) => erro400(&e.to_string()),
    }
}

pub async fn patch(pool: &SqlitePool, req: Request) -> Response {
    let Some(Value::Object(m)) = ler_json(req).await else { return erro400("the body must be a JSON object") };
    let (work_start, work_end, lunch_min) = match (hora(&m, "workStart"), hora(&m, "workEnd"), almoco(&m)) {
        (Ok(i), Ok(f), Ok(a)) => (i, f, a),
        (Err(e), _, _) | (_, Err(e), _) | (_, _, Err(e)) => return erro400(e),
    };
    let antes = match settings::get_settings(pool).await {
        Ok(s) => s,
        Err(e) => return erro400(&e.to_string()),
    };
    // `HH:MM` com zeros à esquerda compara como texto.
    if work_start.as_ref().unwrap_or(&antes.work_start) >= work_end.as_ref().unwrap_or(&antes.work_end) {
        return erro400("The day must start before it ends.");
    }
    let parcial = SettingsParcial { work_start, work_end, lunch_min, ..Default::default() };
    match settings::update_settings(pool, parcial).await {
        Ok(s) => {
            let mut v = corpo(&s);
            v["antes"] = corpo(&antes);
            resposta(StatusCode::OK, &v)
        }
        Err(e) => erro400(&e.to_string()),
    }
}
