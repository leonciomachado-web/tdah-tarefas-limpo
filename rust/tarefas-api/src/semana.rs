//! `GET /api/semana?de=AAAA-MM-DD`: os 7 dias a partir de `de` (sem ele, hoje de São Paulo), o que
//! ficou de fora deles e a proposta para aliviar os dias cheios. Não grava tarefa. Só existe em Rust.
//!
//! Os dias vêm de `agenda::montar`; aqui mudam a ordem, saem as repetições já feitas naquele dia e
//! entram os prazos de tarefa marcada para outro dia. `horizonte` resume as próximas semanas.

use std::collections::HashSet;

use axum::http::StatusCode;
use axum::response::Response;
use chrono::{Datelike, NaiveDate};
use serde_json::{Value, json};
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, ocorrencias, settings, tasks};
use tarefas_nucleo::port;

use crate::agora::bloqueada;
use crate::escrita::erro400;
use crate::foco::eh_fatal;
use crate::tasks_get::{hoje_sp, param};
use crate::{agenda, json as resposta};

/// `estimateMin ?? 30` do `lib/capacity.ts`.
const SEM_ESTIMATIVA: i64 = 30;

fn data(d: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().filter(|_| d.len() == 10)
}

fn preenchido(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

fn campo<'a>(t: &'a Value, nome: &str) -> Option<&'a str> {
    t[nome].as_str().filter(|s| !s.is_empty())
}

fn estimativa(t: &Value) -> i64 {
    t["estimateMin"].as_i64().unwrap_or(SEM_ESTIMATIVA)
}

/// Prazo do dia (ou vencido) primeiro, depois com hora, depois o resto na ordem em que veio.
fn posicao<'a>(t: &'a Value, dia: &str) -> (u8, &'a str, &'a str) {
    match (campo(t, "deadline").filter(|p| *p <= dia), campo(t, "plannedTime")) {
        (Some(prazo), _) => (0, prazo, campo(t, "deadlineTime").unwrap_or("99:99")),
        (None, Some(hora)) => (1, hora, ""),
        (None, None) => (2, "", ""),
    }
}

/// Pode sair do dia? O prazo é conferido contra o destino.
fn pode_mudar(t: &Value) -> bool {
    campo(t, "plannedTime").is_none()
        && campo(t, "frequency").is_none()
        && t["externo"] != true
        && !matches!(t["status"].as_str(), Some("doing" | "waiting"))
}

struct Dia {
    data: String,
    carga: i64,
    capacidade: i64,
    tarefas: Vec<Value>,
}

/// Enquanto o dia passa do que cabe, leva do fim da lista para o primeiro dia útil seguinte, dentro
/// da janela, com folga e sem passar do prazo. Sem lugar, a tarefa fica.
fn aliviar(dias: &[Dia], hoje: &str, fixas: &HashSet<&str>) -> Vec<Value> {
    let mut cargas: Vec<i64> = dias.iter().map(|d| d.carga).collect();
    let mut mudancas = Vec::new();
    for (i, dia) in dias.iter().enumerate().filter(|(_, d)| d.data.as_str() >= hoje) {
        for t in dia.tarefas.iter().rev() {
            if cargas[i] <= dia.capacidade {
                break;
            }
            let min = estimativa(t);
            if min <= 0 || !pode_mudar(t) || t["id"].as_str().is_some_and(|id| fixas.contains(id)) {
                continue;
            }
            let destino = (i + 1..dias.len()).find(|&j| {
                data(&dias[j].data).is_some_and(|d| d.weekday().num_days_from_monday() < 5)
                    && cargas[j] + min <= dias[j].capacidade
                    && campo(t, "deadline").is_none_or(|p| dias[j].data.as_str() <= p)
            });
            if let Some(j) = destino {
                cargas[i] -= min;
                cargas[j] += min;
                mudancas.push(json!({ "id": t["id"], "title": t["title"], "de": dia.data, "para": dias[j].data }));
            }
        }
    }
    mudancas
}

fn valores<'a>(v: impl IntoIterator<Item = &'a Task>) -> Result<Vec<Value>, String> {
    v.into_iter().map(|t| serde_json::to_value(t).map_err(|e| e.to_string())).collect()
}

const SEMANAS: i64 = 6;

/// Os dias da agenda de `de` a `ate`, na ordem da tela e sem as repetições já feitas.
async fn dias_da_janela(pool: &SqlitePool, abertas: &[Task], de: &str, ate: &str) -> Result<Vec<Dia>, String> {
    let mut agenda = agenda::montar(pool, Some(&format!("from={de}&to={ate}"))).await?;
    let ids: Vec<String> = abertas.iter().filter(|t| t.frequency.is_some()).map(|t| t.id.clone()).collect();
    let feitas: HashSet<(String, String)> = ocorrencias::listar_intervalo(pool, &ids, de, ate)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .filter(|o| o.completed)
        .map(|o| (o.task_id, o.date))
        .collect();

    let cfg = settings::get_settings(pool).await.map_err(|e| e.to_string())?;
    let cfg = serde_json::to_value(cfg).map_err(|e| e.to_string())?;

    let mut dias = Vec::new();
    for d in agenda["dias"].as_array_mut().map(std::mem::take).unwrap_or_default() {
        let quando = d["data"].as_str().unwrap_or_default().to_string();
        let mut carga = d["cargaMin"].as_f64().unwrap_or(0.0) as i64;
        let mut capacidade = d["capacidadeMin"].as_f64().unwrap_or(0.0) as i64;
        let mut tarefas = d["tarefas"].as_array().cloned().unwrap_or_default();
        // A agenda lista a repetição já feita quando ela tem este dia marcado: sai, e a conta é
        // refeita sem ela (devolver só a estimativa erraria quando há sobreposição).
        let antes = tarefas.len();
        tarefas.retain(|t| !t["id"].as_str().is_some_and(|id| feitas.contains(&(id.to_string(), quando.clone()))));
        if tarefas.len() != antes {
            carga = port::carga_min(tarefas.clone())? as i64;
            capacidade = port::capacidade_min(cfg.clone(), tarefas.clone())? as i64;
        }
        tarefas.sort_by(|a, b| posicao(a, &quando).cmp(&posicao(b, &quando)));
        dias.push(Dia { data: quando, carga, capacidade, tarefas });
    }
    Ok(dias)
}

/// As próximas semanas, de segunda a domingo, a partir da de hoje. Dia que já passou não conta nos
/// minutos; o prazo fatal ainda aberto aparece mesmo assim.
async fn horizonte(pool: &SqlitePool, abertas: &[Task], hoje: &str) -> Result<Vec<Value>, String> {
    let dia = data(hoje).ok_or("hoje must be a YYYY-MM-DD date")?;
    let segunda = dia - chrono::Duration::days(i64::from(dia.weekday().num_days_from_monday()));
    let texto = |n: i64| (segunda + chrono::Duration::days(n)).format("%Y-%m-%d").to_string();
    let dias = dias_da_janela(pool, abertas, &texto(0), &texto(SEMANAS * 7 - 1)).await?;
    Ok(dias
        .chunks(7)
        .map(|s| {
            let (de, ate) = (s[0].data.as_str(), s[s.len() - 1].data.as_str());
            let adiante = || s.iter().filter(|d| d.data.as_str() >= hoje);
            let mut fatais: Vec<&Task> = abertas
                .iter()
                .filter(|t| preenchido(&t.deadline).is_some_and(|p| p >= de && p <= ate) && eh_fatal(t))
                .collect();
            fatais.sort_by_key(|t| &t.deadline);
            json!({
                "de": de,
                "ate": ate,
                "cargaMin": adiante().map(|d| d.carga).sum::<i64>(),
                "acima": adiante()
                    .filter(|d| d.carga > d.capacidade.max(0))
                    .map(|d| json!({ "data": d.data, "min": d.carga - d.capacidade.max(0) }))
                    .collect::<Vec<_>>(),
                "fatais": fatais.iter().map(|t| json!({ "id": t.id, "title": t.title, "data": t.deadline })).collect::<Vec<_>>(),
            })
        })
        .collect())
}

pub(crate) async fn montar(pool: &SqlitePool, de: &str, hoje: &str) -> Result<Value, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let inicio = data(de).ok_or("de must be a YYYY-MM-DD date")?;
    let ate = (inicio + chrono::Duration::days(6)).format("%Y-%m-%d").to_string();
    let abertas: Vec<Task> =
        tasks::listar_tasks(pool, None, None, None).await.map_err(texto)?.into_iter().filter(|t| t.status != "done").collect();
    // Antes da semana: a janela larga deixa o cache da agenda externa servindo às duas.
    let horizonte = horizonte(pool, &abertas, hoje).await?;
    let dias = dias_da_janela(pool, &abertas, de, &ate).await?;
    // Prazo fatal ou de fora não anda sozinho: a mesma regra do fechar o dia.
    let focos = tarefas_dados::foco::mapa(pool).await.map_err(texto)?;
    let de_fora = |t: &Task| focos.get(&t.id).is_some_and(|f| f.prazo_tipo.as_deref() == Some("real"));
    let fixas: HashSet<&str> = abertas.iter().filter(|t| eh_fatal(t) || de_fora(t)).map(|t| t.id.as_str()).collect();
    let mudancas = aliviar(&dias, hoje, &fixas);

    let dias: Vec<Value> = dias
        .into_iter()
        .map(|d| {
            let na_lista: HashSet<&str> = d.tarefas.iter().filter_map(|t| t["id"].as_str()).collect();
            let prazos = valores(abertas.iter().filter(|t| {
                preenchido(&t.deadline) == Some(d.data.as_str())
                    && preenchido(&t.planned_for).is_some_and(|p| p != d.data)
                    && !na_lista.contains(t.id.as_str())
            }))?;
            let percentual = if d.capacidade <= 0 { 100 } else { (d.carga as f64 * 100.0 / d.capacidade as f64).round() as i64 };
            Ok(json!({
                "data": d.data,
                "cargaMin": d.carga,
                "capacidadeMin": d.capacidade,
                "percentual": percentual,
                "tarefas": d.tarefas,
                "prazos": prazos,
            }))
        })
        .collect::<Result<_, String>>()?;

    let espera = |t: &Task| t.status == "waiting" || bloqueada(t, &abertas);
    let unicas = || abertas.iter().filter(|t| t.frequency.is_none());
    let quando = |t: &Task| preenchido(&t.planned_for).or(preenchido(&t.deadline)).map(String::from);
    let mut atrasadas: Vec<&Task> =
        unicas().filter(|t| !espera(t) && quando(t).is_some_and(|d| d.as_str() < hoje)).collect();
    atrasadas.sort_by_key(|t| quando(t));
    Ok(json!({
        "hoje": hoje,
        "de": de,
        "ate": ate,
        "dias": dias,
        "atrasadas": valores(atrasadas)?,
        "semData": valores(unicas().filter(|t| !espera(t) && quando(t).is_none()))?,
        "esperando": valores(unicas().filter(|t| espera(t)))?,
        "aliviar": mudancas,
        "horizonte": horizonte,
    }))
}

pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let hoje = hoje_sp();
    let de = param(query, "de").unwrap_or_else(|| hoje.clone());
    match montar(pool, &de, &hoje).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}
