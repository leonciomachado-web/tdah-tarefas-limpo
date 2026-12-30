//! `GET /api/tasks?view=agenda` (`app/api/tasks/route.ts`), fatia 19.
//!
//! O ICS de entrada (`getEventosExternos`, `lib/icsCache.ts`) tem três caminhos:
//! - sem linha ou sem URL: nenhum evento (estado da produção hoje);
//! - cache fresco (menos de 20 min) que cobre a janela pedida: os eventos gravados, que o Rust
//!   lê só quando têm a forma exata que o `paraLocalISO` grava (objetos com `inicio`, `fim` e
//!   `titulo` em texto, datas `AAAA-MM-DDTHH:MM` que existem no fuso de São Paulo). O formato é
//!   `{ de, ate, eventos }`; a lista solta, de antes de 12/2026, vale até o TTL vencer;
//! - cache vencido com URL, de outra janela, ou fresco fora dessa forma: o Rust busca e lê o calendário
//!   (`ics_leitura`) e grava o cache; em falha, o dia sai sem eventos externos e o cache fica
//!   como está (o próximo pedido tenta). D5: o TS usa o cache fresco como estiver.
//!
//! Ordem do TS: `validarJanelaAgenda` (400 antes de tocar o banco), `getSettings` (cria a linha),
//! `listTasks`, as ocorrências da janela (uma consulta só), ICS, e o laço dos dias.

use std::collections::HashSet;

use axum::http::StatusCode;
use axum::response::Response;
use chrono::TimeZone;
use serde::Serialize;
use serde_json::{Value, json};
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, ics, ocorrencias, settings, tasks};
use tarefas_nucleo::port;

use crate::json;
use crate::tasks_get::{CorpoErro, hoje_sp, param};

/// `TTL_MIN = 20` do `icsCache.ts`, em ms.
const TTL_MS: i64 = 20 * 60_000;

pub(crate) struct Evento {
    inicio: String,
    fim: String,
    titulo: String,
}

/// O que `getEventosExternos` faria agora.
pub(crate) enum Externos {
    Nenhum,
    Cache(Vec<Evento>),
    /// Cache vencido ou fora da forma: buscar nesta URL.
    Vencido(String),
}

/// `new Date("AAAA-MM-DDTHH:MM")` (hora local de São Paulo) em ms, só na forma estrita.
fn ms_local(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    let forma = b.len() == 16
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 => *c == b':',
            _ => c.is_ascii_digit(),
        });
    if !forma {
        return None;
    }
    let n = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M").ok()?;
    chrono_tz::America::Sao_Paulo.from_local_datetime(&n).single().map(|d| d.timestamp_millis())
}

/// O que vai em `eventosJson` (`CacheIcs` do `icsCache.ts`).
#[derive(Serialize)]
struct Cache<'a> {
    de: &'a str,
    ate: &'a str,
    eventos: &'a [crate::ics_leitura::EventoLido],
}

/// `None` = o cache não serve para a janela `de..ate` (outra janela ou forma estranha).
fn eventos_estritos(texto: &str, de: &str, ate: &str) -> Option<Vec<Evento>> {
    let v: Value = serde_json::from_str(texto).ok()?;
    let lista = match v.as_object() {
        Some(c) => {
            if c.get("de")?.as_str()? > de || c.get("ate")?.as_str()? < ate {
                return None;
            }
            c.get("eventos")?
        }
        None => &v,
    };
    lista.as_array()?
        .iter()
        .map(|e| {
            let o = e.as_object()?;
            let s = |k: &str| o.get(k).and_then(Value::as_str).map(String::from);
            let ev = Evento { inicio: s("inicio")?, fim: s("fim")?, titulo: s("titulo")? };
            ms_local(&ev.inicio)?;
            ms_local(&ev.fim)?;
            Some(ev)
        })
        .collect()
}

pub(crate) async fn externos(pool: &SqlitePool, de: &str, ate: &str) -> Result<Externos, String> {
    let Some(linha) = ics::buscar(pool).await.map_err(|e| e.to_string())? else {
        return Ok(Externos::Nenhum);
    };
    if linha.url.is_empty() {
        return Ok(Externos::Nenhum);
    }
    if chrono::Utc::now().timestamp_millis() - linha.fetched_at.0 >= TTL_MS {
        return Ok(Externos::Vencido(linha.url));
    }
    Ok(eventos_estritos(&linha.eventos_json, de, ate).map_or(Externos::Vencido(linha.url), Externos::Cache))
}

/// `getEventosExternos` com o cache vencido: busca, lê e troca o cache inteiro.
async fn renovar(pool: &SqlitePool, url: &str, de: &str, ate: &str) -> Result<Vec<Evento>, String> {
    let texto = crate::ics::baixar(url).await?;
    let lidos = crate::ics_leitura::eventos(&texto, de, ate)?;
    let json = serde_json::to_string(&Cache { de, ate, eventos: &lidos }).map_err(|e| e.to_string())?;
    ics::gravar_eventos(pool, &json).await.map_err(|e| e.to_string())?;
    Ok(lidos.into_iter().map(|e| Evento { inicio: e.inicio, fim: e.fim, titulo: e.titulo }).collect())
}

/// `err.message`: o núcleo devolve `String(e)` (`"Error: ..."`, `"TypeError: ..."`).
fn mensagem(e: String) -> String {
    match e.split_once(": ") {
        Some((tipo, resto)) if tipo.ends_with("Error") => resto.to_string(),
        _ => e,
    }
}

/// `JSON.stringify` de um `number`.
fn num(x: f64) -> Value {
    if x.is_finite() && x.fract() == 0.0 && x.abs() < 9.0e18 {
        Value::from(x as i64)
    } else {
        serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
    }
}

/// Verdade do JS para o valor que o `shouldDo` devolve.
fn verdade(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

fn valor(t: &Task) -> Result<Value, String> {
    serde_json::to_value(t).map_err(|e| e.to_string())
}

/// `isBlocked(t, todas)`.
fn bloqueada(t: &Task, todas: &[Task]) -> bool {
    match t.depends_on_id.as_deref().filter(|d| !d.is_empty()) {
        Some(dep) => todas.iter().find(|o| o.id == dep).is_some_and(|o| o.status != "done"),
        None => false,
    }
}

fn como_tarefa(e: &Evento, d: &str) -> Value {
    // As duas datas passaram por `ms_local`; a diferença é de minutos inteiros.
    let dur = (ms_local(&e.fim).unwrap_or(0) - ms_local(&e.inicio).unwrap_or(0)) / 60_000;
    let dia_inteiro = dur >= 1440;
    json!({
        "id": format!("externo:{}", e.inicio),
        "title": e.titulo,
        "workspace": "pessoal",
        "status": "todo",
        "plannedFor": d,
        "plannedTime": if dia_inteiro { Value::Null } else { Value::from(&e.inicio[11..16]) },
        "deadline": null,
        "deadlineTime": null,
        "estimateMin": if dia_inteiro { Value::Null } else { Value::from(dur) },
        "priority": null,
        "parentId": null,
        "dependsOnId": null,
        "sourcePath": null,
        "sourceSessionId": null,
        "externo": true,
    })
}

pub(crate) async fn montar(pool: &SqlitePool, query: Option<&str>) -> Result<Value, String> {
    let par = |n: &str| param(query, n).map_or(Value::Null, Value::String);
    let janela = port::validar_janela_agenda(par("from"), par("to")).map_err(mensagem)?;
    let from = janela["from"].as_str().unwrap_or_default().to_string();
    let to = janela["to"].as_str().unwrap_or_default().to_string();
    let cfg = serde_json::to_value(settings::get_settings(pool).await.map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let todas: Vec<Task> = tasks::listar_tasks(pool, None, None, None)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|t| t.status != "done")
        .collect();
    let recorrentes: Vec<&Task> = todas.iter().filter(|t| t.frequency.is_some()).collect();
    // Uma consulta para a janela inteira, não uma por (tarefa, dia).
    let ids_recorrentes: Vec<String> = recorrentes.iter().map(|t| t.id.clone()).collect();
    let concluidas: HashSet<(String, String)> = ocorrencias::listar_intervalo(pool, &ids_recorrentes, &from, &to)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|o| o.completed)
        .map(|o| (o.task_id, o.date))
        .collect();
    let externos = match externos(pool, &from, &to).await {
        Ok(Externos::Cache(v)) => v,
        Ok(Externos::Vencido(url)) => renovar(pool, &url, &from, &to).await.unwrap_or_else(|e| {
            eprintln!("agenda: calendário externo não atualizado: {e}");
            Vec::new()
        }),
        _ => Vec::new(),
    };

    let mut dias = Vec::new();
    let mut d = from;
    while d <= to {
        let mut tarefas = Vec::new();
        let mut ids = HashSet::new();
        for t in &todas {
            if t.planned_for.as_deref().or(t.deadline.as_deref()) == Some(d.as_str()) {
                ids.insert(t.id.as_str());
                let mut v = valor(t)?;
                // Diferença do TS: sem a marca, o "feito" da tela mandava `complete` e encerrava a
                // repetição para sempre.
                if let Some(o) = v.as_object_mut().filter(|_| t.frequency.is_some()) {
                    o.insert("recorrente".into(), Value::Bool(true));
                }
                tarefas.push(v);
            }
        }
        for t in &recorrentes {
            if ids.contains(t.id.as_str()) {
                continue;
            }
            let v = valor(t)?;
            // `JSON.parse(repeatDays)` do `regraDeTask` lança com a mensagem do V8, que vira o 400
            // (o núcleo lê com o `serde_json`, de mensagem diferente).
            let regra = port::regra_de_task(v.clone()).map_err(|e| {
                match t.repeat_days.as_deref().filter(|_| e.starts_with("SyntaxError")).and_then(crate::json_v8::erro_json_v8) {
                    Some(m) => m,
                    None => mensagem(e),
                }
            });
            let Some(regra) = regra? else {
                continue;
            };
            if !verdade(&port::should_do(d.clone(), regra).map_err(mensagem)?) {
                continue;
            }
            if concluidas.contains(&(t.id.clone(), d.clone())) {
                continue;
            }
            let mut v = v;
            if let Some(o) = v.as_object_mut() {
                o.insert("recorrente".into(), Value::Bool(true));
            }
            tarefas.push(v);
        }
        tarefas.extend(externos.iter().filter(|e| e.inicio.starts_with(d.as_str())).map(|e| como_tarefa(e, &d)));
        let capacidade = port::capacidade_min(cfg.clone(), tarefas.clone()).map_err(mensagem)?;
        let carga = port::carga_min(tarefas.clone()).map_err(mensagem)?;
        let percentual = port::percentual_carga(carga, capacidade).map_err(mensagem)?;
        let cor = port::cor_da_carga(percentual).map_err(mensagem)?;
        let proximo = port::proximo_dia_civil(d.clone()).map_err(mensagem)?;
        dias.push(json!({
            "data": d,
            "capacidadeMin": num(capacidade),
            "cargaMin": num(carga),
            "percentual": num(percentual),
            "cor": cor,
            "tarefas": tarefas,
        }));
        d = proximo;
    }

    let hoje = hoje_sp();
    let mut lanes = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for t in &todas {
        if t.frequency.is_some() {
            continue;
        }
        if t.status == "waiting" || bloqueada(t, &todas) {
            lanes[3].push(valor(t)?);
            continue;
        }
        let bucket = port::bucket_of(valor(t)?, hoje.clone()).map_err(mensagem)?;
        let i = match bucket.as_str() {
            "atrasado" => 0,
            "sem_data" => 1,
            "esta_semana" if t.planned_for.is_none() => 2,
            _ => continue,
        };
        lanes[i].push(valor(t)?);
    }
    let [atrasado, sem_data, esta_semana, aguardando] = lanes;
    Ok(json!({
        "dias": dias,
        "lanes": { "atrasado": atrasado, "semData": sem_data, "estaSemana": esta_semana, "aguardando": aguardando },
    }))
}

/// O dia `d` da agenda, como em `dias[0]` de `from = to = d`.
pub(crate) async fn dia(pool: &SqlitePool, d: &str) -> Result<Value, String> {
    montar(pool, Some(&format!("from={d}&to={d}"))).await.map(|mut v| v["dias"][0].take())
}

pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    match montar(pool, query).await {
        Ok(v) => json(StatusCode::OK, &v),
        Err(m) => json(StatusCode::BAD_REQUEST, &CorpoErro { error: m }),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Cache vencido de ponta a ponta, sem HTTP: busca, leitura e gravação. Usa a rede.
    /// `ICS_URL=... ICS_BANCO=<arquivo vazio> cargo test cache_vencido -- --ignored`
    #[tokio::test]
    #[ignore]
    async fn cache_vencido() {
        let url = std::env::var("ICS_URL").unwrap();
        let banco = std::env::var("ICS_BANCO").unwrap();
        let pool = tarefas_dados::conectar(&banco).await.unwrap();
        let tabela = r#"CREATE TABLE "IcsCacheExterno" ("id" INTEGER PRIMARY KEY, "url" TEXT NOT NULL, "fetchedAt" DATETIME NOT NULL, "eventosJson" TEXT NOT NULL)"#;
        sqlx::query(tabela).execute(&pool).await.unwrap();
        ics::definir_url(&pool, &url).await.unwrap();
        let janela = ("2026-01-01", "2026-12-31");
        assert!(matches!(externos(&pool, janela.0, janela.1).await.unwrap(), Externos::Vencido(_)));
        let n = renovar(&pool, &url, "2026-01-01", "2026-12-31").await.unwrap().len();
        let Externos::Cache(lidos) = externos(&pool, janela.0, janela.1).await.unwrap() else { panic!("cache não ficou fresco") };
        assert_eq!(lidos.len(), n);
        println!("eventos: {n}");
    }
}
