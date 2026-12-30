//! Começar e fechar o dia (`/api/dia`). Só existe em Rust.
//!
//! - `GET /api/dia`: tudo o que as duas telas precisam. Não grava.
//! - `POST /api/dia/comecar` `{ modo, escolhidas, quando?, passo?, mudancas?, comecar? }` ou, para desfazer,
//!   `{ restaurar: { data, dia } }`.
//! - `POST /api/dia/fechar` `{ destinos?, amanha?, fechar?, reabrir? }`.
//!
//! As duas gravações devolvem `desfazer`: os pedidos `{ metodo, caminho, corpo }` que voltam atrás.
//! Tudo é conferido antes da primeira gravação.

// O erro dos passos é a própria resposta 400, devolvida com `?`.
#![allow(clippy::result_large_err)]

use std::collections::{HashMap, HashSet};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use chrono::{Datelike, Duration, NaiveDate, NaiveTime, TimeZone};
use serde_json::{Map, Value, json};
use tarefas_dados::dia::{self, Dia, MAXIMO, MODOS};
use tarefas_dados::foco::{self, Foco, FocoParcial};
use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, ocorrencias, perfil, settings, tasks, timeentries};

use crate::agora::bloqueada;
use crate::escrita::{erro400, ler_json};
use crate::foco::{eh_fatal, na_tela};
use crate::sanitizar::limpar_linha;
use crate::tasks_get::hoje_sp;
use crate::{agenda, datas, json as resposta, semana, tasks_patch};

/// `estimateMin ?? 30`, como na Semana.
const SEM_ESTIMATIVA: i64 = 30;
/// A partir desta hora, sugere só o que ainda cabe no expediente.
const TARDE: &str = "15:00";
const MAX_OUTRAS: usize = 40;
const MAX_MUDANCAS: usize = 200;
const MAX_GATILHO: usize = 80;
const MAX_PASSO: usize = 280;
const ORIGEM_CHECKIN: &str = "check-in-manha";

type Passo<T> = Result<T, Response>;

fn falha(e: impl std::fmt::Display) -> Response {
    erro400(&e.to_string())
}

fn preenchido(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

fn data(d: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(d, "%Y-%m-%d").ok().filter(|_| d.len() == 10)
}

fn texto_do_dia(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

fn fim_de_semana(d: NaiveDate) -> bool {
    d.weekday().num_days_from_monday() >= 5
}

/// O `n`-ésimo dia útil depois de `d` (sábado e domingo não contam).
fn dia_util_depois(d: &str, n: u32) -> String {
    let Some(mut x) = data(d) else { return d.into() };
    let mut faltam = n;
    while faltam > 0 {
        x += Duration::days(1);
        faltam -= u32::from(!fim_de_semana(x));
    }
    texto_do_dia(x)
}

/// Meia-noite de São Paulo do dia `d`.
fn inicio_do_dia(d: &str) -> Ms {
    let meia_noite = data(d).and_then(|x| x.and_hms_opt(0, 0, 0));
    Ms(meia_noite
        .and_then(|x| chrono_tz::America::Sao_Paulo.from_local_datetime(&x).earliest())
        .map_or(0, |x| x.timestamp_millis()))
}

fn minutos_do_relogio(hhmm: &str) -> Option<i64> {
    let (h, m) = hhmm.split_once(':')?;
    Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
}

fn estimativa(t: &Task) -> i64 {
    t.estimate_min.unwrap_or(SEM_ESTIMATIVA)
}

/// O que as regras consultam, lido uma vez.
struct Base {
    hoje: String,
    todas: Vec<Task>,
    focos: HashMap<String, Foco>,
    /// Repetições que ainda faltam hoje.
    do_dia: HashSet<String>,
    /// Repetições já marcadas hoje.
    marcadas: HashSet<String>,
    compromissos: Vec<Value>,
}

impl Base {
    async fn ler(pool: &SqlitePool, hoje: &str) -> Result<Base, String> {
        let texto = |e: tarefas_dados::Erro| e.to_string();
        let agenda = agenda::dia(pool, hoje).await?;
        let itens: &[Value] = agenda["tarefas"].as_array().map_or(&[], Vec::as_slice);
        let todas = tasks::listar_tasks(pool, None, None, None).await.map_err(texto)?;
        let ids: Vec<String> = todas.iter().filter(|t| t.frequency.is_some()).map(|t| t.id.clone()).collect();
        let marcadas: HashSet<String> = ocorrencias::listar_intervalo(pool, &ids, hoje, hoje)
            .await
            .map_err(texto)?
            .into_iter()
            .filter(|o| o.completed)
            .map(|o| o.task_id)
            .collect();
        let do_dia = itens
            .iter()
            .filter_map(|t| t["id"].as_str())
            .filter(|id| !marcadas.contains(*id))
            .map(String::from)
            .collect();
        let compromissos = itens
            .iter()
            .filter(|t| t["externo"] == true)
            .map(|t| json!({ "title": t["title"], "hora": t["plannedTime"] }))
            .collect();
        let focos = foco::mapa(pool).await.map_err(texto)?;
        Ok(Base { hoje: hoje.into(), todas, focos, do_dia, marcadas, compromissos })
    }

    fn abertas(&self) -> impl Iterator<Item = &Task> {
        self.todas.iter().filter(|t| t.status != "done")
    }

    fn achar(&self, id: &str) -> Option<&Task> {
        self.todas.iter().find(|t| t.id == id)
    }

    fn quem_faz(&self, t: &Task) -> Option<&str> {
        self.focos.get(&t.id).and_then(|f| f.quem_faz.as_deref())
    }

    fn e_dele(&self, t: &Task) -> bool {
        !matches!(self.quem_faz(t), Some("claude" | "terceiro"))
    }

    fn prazo_real(&self, t: &Task) -> bool {
        self.focos.get(&t.id).is_some_and(|f| f.prazo_tipo.as_deref() == Some("real"))
    }

    fn curta(&self, t: &Task) -> Value {
        json!({
            "id": t.id,
            "title": t.title,
            "workspace": t.workspace,
            "plannedFor": t.planned_for,
            "plannedTime": t.planned_time,
            "deadline": t.deadline,
            "deadlineTime": t.deadline_time,
            "estimateMin": t.estimate_min,
            "recorrente": t.frequency.is_some(),
            "foco": na_tela(self.focos.get(&t.id), t),
        })
    }

    /// Aberta, dele, sem nada na frente e, se em espera ou repetida, com o dia chegado.
    fn disponivel(&self, t: &Task, abertas: &[Task]) -> bool {
        t.status != "done"
            && self.e_dele(t)
            && !bloqueada(t, abertas)
            && (t.status != "waiting" || preenchido(&t.planned_for).is_some_and(|d| d <= self.hoje.as_str()))
            && (t.frequency.is_none() || self.do_dia.contains(&t.id))
    }

    /// Grupo (menor vem antes), data de desempate e o motivo principal. `None` = nada pede hoje.
    fn motivo(&self, t: &Task) -> Option<(u8, String, String)> {
        let hoje = self.hoje.as_str();
        let amanha = data(hoje).map(|d| texto_do_dia(d + Duration::days(1)))?;
        let prazo = preenchido(&t.deadline);
        let planejada = preenchido(&t.planned_for);
        let fatal = eh_fatal(t);
        if let Some(p) = prazo.filter(|p| (fatal || self.prazo_real(t)) && *p <= amanha.as_str()) {
            let nome = if fatal { "Hard deadline" } else { "Real due date" };
            let quando = if p == hoje { "today" } else if p > hoje { "tomorrow" } else { "has passed" };
            return Some((1, p.into(), format!("{nome} {quando}")));
        }
        // Hora marcada hoje quase sempre vem de fora; o "~" põe depois do prazo de verdade do mesmo dia.
        let com_hora = |dia: Option<&str>, h: &Option<String>, nome: &str| {
            let h = preenchido(h).filter(|_| dia == Some(hoje))?;
            Some((1, format!("{hoje}~{h}"), format!("{nome}, {}", h.trim_start_matches('0'))))
        };
        if let Some(m) = com_hora(prazo, &t.deadline_time, "Due today").or_else(|| com_hora(planejada, &t.planned_time, "Planned for today")) {
            return Some(m);
        }
        // Só conta se é de agora: o dia dela ou o de quem espera já chegou.
        let chegou = |o: &Task| [&o.planned_for, &o.deadline].into_iter().any(|d| preenchido(d).is_some_and(|d| d <= hoje));
        if self.abertas().any(|o| o.depends_on_id.as_deref() == Some(t.id.as_str()) && (chegou(o) || chegou(t))) {
            return Some((2, String::new(), "Other tasks wait for it".into()));
        }
        if t.status == "doing" || self.focos.get(&t.id).is_some_and(|f| f.onde_parei.is_some()) {
            return Some((3, String::new(), "You already started".into()));
        }
        if planejada == Some(hoje) {
            return Some((4, String::new(), "Planned for today".into()));
        }
        if prazo == Some(hoje) {
            return Some((4, String::new(), "Due today".into()));
        }
        if t.frequency.is_some() {
            return Some((4, String::new(), "Repeats today".into()));
        }
        let desde = [planejada, prazo].into_iter().flatten().filter(|d| *d < hoje).min()?;
        let dias = (data(hoje)? - data(desde)?).num_days();
        let motivo = match dias {
            1 => "At the top since yesterday".into(),
            2..=13 => format!("At the top for {dias} days"),
            _ => format!("At the top for {} weeks", dias / 7),
        };
        Some((5, desde.into(), motivo))
    }

    /// `a` é etapa de `b`, direta ou não.
    fn dentro_de(&self, a: &Task, b: &str) -> bool {
        let mut pai = a.parent_id.as_deref();
        // O limite cobre um ciclo antigo gravado no banco.
        for _ in 0..20 {
            match pai {
                Some(p) if p == b => return true,
                Some(p) => pai = self.achar(p).and_then(|t| t.parent_id.as_deref()),
                None => return false,
            }
        }
        false
    }

    /// As sugestões de um modo. `resta` limita pelo tempo do expediente o que não é prazo de verdade.
    fn sugerir(&self, candidatas: &[(u8, String, String, &Task)], modo: &str, resta: Option<i64>) -> Vec<Value> {
        let quantas = match modo {
            "leve" => 2,
            "dificil" => 1,
            _ => MAXIMO,
        };
        let mut ordem: Vec<&(u8, String, String, &Task)> = candidatas.iter().collect();
        if modo == "leve" {
            ordem.sort_by_key(|(g, d, _, t)| (*g > 1, *g > 1 && estimativa(t) > SEM_ESTIMATIVA, *g, d.clone()));
        }
        let mut escolhidas: Vec<(&Task, &str)> = Vec::new();
        let mut soma = 0;
        for (grupo, _, motivo, t) in ordem {
            if escolhidas.len() == quantas {
                break;
            }
            let repetida = escolhidas.iter().any(|(e, _)| self.dentro_de(t, &e.id) || self.dentro_de(e, &t.id));
            let nao_cabe = *grupo > 1 && resta.is_some_and(|r| soma + estimativa(t) > r);
            if repetida || nao_cabe {
                continue;
            }
            soma += estimativa(t);
            escolhidas.push((t, motivo));
        }
        escolhidas
            .into_iter()
            .map(|(t, motivo)| {
                let mut v = self.curta(t);
                v["motivo"] = json!(motivo);
                v
            })
            .collect()
    }
}

/// O que dá para levar para outro dia, e para qual. Nunca prazo fatal ou de verdade, hora marcada ou repetição.
fn para_aliviar(base: &Base, semana: &Value) -> Vec<Value> {
    let hoje = base.hoje.as_str();
    let mut dias: Vec<(String, i64, i64)> = semana["dias"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|d| {
            let quando = d["data"].as_str()?;
            (quando > hoje && !fim_de_semana(data(quando)?))
                .then(|| (quando.to_string(), d["cargaMin"].as_i64().unwrap_or(0), d["capacidadeMin"].as_i64().unwrap_or(0)))
        })
        .collect();
    let mut mudancas = Vec::new();
    for t in base.abertas() {
        let fica = t.frequency.is_some()
            || t.status != "todo"
            || preenchido(&t.planned_time).is_some()
            || !preenchido(&t.planned_for).is_some_and(|d| d <= hoje)
            || !base.e_dele(t)
            || eh_fatal(t)
            || base.prazo_real(t);
        if fica || mudancas.len() == MAX_MUDANCAS {
            continue;
        }
        let limite = preenchido(&t.deadline).filter(|p| *p > hoje);
        let min = estimativa(t);
        let dentro = || dias.iter().enumerate().filter(|(_, d)| limite.is_none_or(|l| d.0.as_str() <= l));
        let destino = dentro()
            .find(|(_, d)| d.1 + min <= d.2)
            .or_else(|| dentro().min_by_key(|(_, d)| d.1))
            .map(|(i, _)| i);
        if let Some(i) = destino {
            dias[i].1 += min;
            mudancas.push(json!({ "id": t.id, "title": t.title, "de": t.planned_for, "para": dias[i].0 }));
        }
    }
    mudancas
}

/// Feitas hoje, separadas por quem marcou. Desistência não conta.
async fn feitas(pool: &SqlitePool, base: &Base) -> Result<(Vec<Value>, Vec<Value>), String> {
    let eventos = dia::conclusoes_desde(pool, inicio_do_dia(&base.hoje)).await.map_err(|e| e.to_string())?;
    // Por tarefa, a última mudança de situação; a desistência que vem depois a anula.
    let mut ultimo: Vec<(&str, Option<&str>)> = Vec::new();
    for e in &eventos {
        ultimo.retain(|(id, _)| *id != e.task_id);
        let conta = e.campo == "status" && e.valor_novo.as_deref() == Some("done");
        ultimo.push((&e.task_id, conta.then_some(e.origem.as_str())));
    }
    let (mut minhas, mut claude) = (Vec::new(), Vec::new());
    for (id, origem) in ultimo {
        let Some(t) = base.achar(id).filter(|t| t.status == "done") else { continue };
        match origem {
            Some("ui") => minhas.push(base.curta(t)),
            Some(_) => claude.push(base.curta(t)),
            None => {}
        }
    }
    minhas.extend(base.abertas().filter(|t| base.marcadas.contains(&t.id)).map(|t| base.curta(t)));
    Ok((minhas, claude))
}

/// Dias desde o último sinal de uso da pessoa. Sem nenhum (banco novo), 0.
pub(crate) async fn dias_fora(pool: &SqlitePool, hoje: &str) -> Result<i64, String> {
    let ultimo = dia::ultimo_sinal(pool).await.map_err(|e| e.to_string())?;
    Ok(ultimo
        .and_then(|ms| datas::ymd_in_sao_paulo(ms.0 as f64))
        .and_then(|d| Some((data(hoje)? - data(&d)?).num_days().max(0)))
        .unwrap_or(0))
}

pub(crate) async fn montar(pool: &SqlitePool, hoje: &str, agora: Ms) -> Result<Value, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    // A janela da semana vai antes: ela cobre a de hoje e o calendário externo é baixado uma vez só.
    let semana = semana::montar(pool, hoje, hoje).await?;
    let base = Base::ler(pool, hoje).await?;
    let abertas: Vec<Task> = base.abertas().cloned().collect();
    let hora = datas::hhmm_in_sao_paulo(agora.0 as f64).unwrap_or_default();
    let fim = settings::get_settings(pool).await.map_err(texto)?.work_end;
    let resta = minutos_do_relogio(&fim).zip(minutos_do_relogio(&hora)).map(|(f, a)| (f - a).max(0));
    let limite = resta.filter(|_| hora.as_str() >= TARDE);

    let mut candidatas: Vec<(u8, String, String, &Task)> = abertas
        .iter()
        .filter(|t| base.disponivel(t, &abertas))
        .filter_map(|t| base.motivo(t).map(|(g, d, m)| (g, d, m, t)))
        .collect();
    candidatas.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let normal = base.sugerir(&candidatas, "normal", limite);
    let ja: HashSet<&str> = normal.iter().filter_map(|t| t["id"].as_str()).collect();
    let outras: Vec<Value> = candidatas
        .iter()
        .map(|c| c.3)
        .chain(abertas.iter().filter(|t| base.disponivel(t, &abertas) && base.motivo(t).is_none()))
        .filter(|t| !ja.contains(t.id.as_str()))
        .take(MAX_OUTRAS)
        .map(|t| base.curta(t))
        .collect();

    let hoje_linha = dia::buscar(pool, hoje).await.map_err(texto)?;
    let amanha = dia_util_depois(hoje, 1);
    let escolhidas: Vec<Value> = hoje_linha
        .iter()
        .flat_map(|d| &d.escolhidas)
        .filter_map(|id| base.achar(id))
        .map(|t| {
            let mut v = base.curta(t);
            v["feita"] = json!(t.status == "done" || base.marcadas.contains(&t.id));
            v
        })
        .collect();

    let contadores = dia::contadores_desde(pool, inicio_do_dia(hoje)).await.map_err(texto)?;
    let minutos: i64 = contadores
        .iter()
        .map(|e| (e.ended_at.unwrap_or(agora).0 - e.started_at.0).clamp(0, timeentries::TOLERANCIA_TIMER_MS))
        .sum::<i64>()
        / 60_000;

    // O que era de hoje e continua aberto. O que ficou de dias anteriores não entra: a lista não acaba.
    let sobraram: Vec<Value> = abertas
        .iter()
        .filter(|t| {
            let planejada = preenchido(&t.planned_for);
            let escolhida = hoje_linha.as_ref().is_some_and(|d| d.escolhidas.contains(&t.id));
            let de_hoje = escolhida
                || planejada == Some(hoje)
                || preenchido(&t.deadline) == Some(hoje)
                || (planejada.is_none() && t.status == "doing")
                || contadores.iter().any(|c| c.task_id == t.id);
            de_hoje
                && t.frequency.is_none()
                && planejada.is_none_or(|d| d <= hoje)
                && (escolhida || base.e_dele(t))
                && !bloqueada(t, &abertas)
        })
        .map(|t| base.curta(t))
        .collect();

    let prazos: Vec<Value> = abertas
        .iter()
        .filter(|t| {
            preenchido(&t.deadline).is_some_and(|p| p <= hoje)
                && (eh_fatal(t) || base.prazo_real(t))
                && !base.marcadas.contains(&t.id)
        })
        .map(|t| base.curta(t))
        .collect();

    let mut para_amanha: Vec<Value> = abertas
        .iter()
        .filter(|t| preenchido(&t.planned_for) == Some(amanha.as_str()) && base.e_dele(t) && !bloqueada(t, &abertas))
        .map(|t| base.curta(t))
        .collect();
    for t in &normal {
        if !para_amanha.iter().any(|x| x["id"] == t["id"]) {
            para_amanha.push(t.clone());
        }
    }

    let dias_fora = dias_fora(pool, hoje).await?;
    let (minhas, claude) = feitas(pool, &base).await?;
    Ok(json!({
        "hoje": hoje,
        "agora": hora,
        "dia": hoje_linha,
        "amanha": amanha,
        "diasFora": dias_fora,
        "restaMin": resta,
        "compromissos": base.compromissos,
        "prazosDeHoje": prazos,
        "sugeridas": {
            "normal": normal,
            "leve": base.sugerir(&candidatas, "leve", limite),
            "dificil": base.sugerir(&candidatas, "dificil", limite),
        },
        "outras": outras,
        "escolhidas": escolhidas,
        "paraAliviar": para_aliviar(&base, &semana),
        "paraAmanha": para_amanha,
        "feitasMinhas": minhas,
        "feitasDoClaude": claude,
        "minutosHoje": minutos,
        "sobraram": sobraram,
    }))
}

fn pedido(metodo: &str, caminho: String, corpo: Value) -> Value {
    json!({ "metodo": metodo, "caminho": caminho, "corpo": corpo })
}

fn volta_da_tarefa(id: &str, corpo: Value) -> Value {
    pedido("PATCH", format!("/api/tasks/{id}"), corpo)
}

fn volta_do_dia(data: &str, antes: &Option<Dia>) -> Value {
    pedido("POST", "/api/dia/comecar".into(), json!({ "restaurar": { "data": data, "dia": antes } }))
}

fn campos(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

async fn mudar_tarefa(pool: &SqlitePool, id: &str, v: Value) -> Passo<()> {
    tasks_patch::atualizar(pool, id, &campos(v), "ui").await.map(|_| ())
}

async fn aberta(pool: &SqlitePool, id: &str) -> Passo<Task> {
    match tasks::buscar_task(pool, id).await.map_err(falha)? {
        Some(t) if t.status == "done" => Err(erro400(&format!("\"{}\" is already done.", t.title))),
        Some(t) => Ok(t),
        None => Err(erro400("Tarefa não encontrada.")),
    }
}

/// Texto opcional de uma linha; vazio vale como ausente.
fn linha(v: &Value, nome: &str, maximo: usize) -> Passo<Option<String>> {
    match &v[nome] {
        Value::Null => Ok(None),
        Value::String(s) => {
            let s = limpar_linha(s);
            if s.chars().count() > maximo {
                return Err(erro400(&format!("{nome} is longer than {maximo} characters")));
            }
            Ok((!s.is_empty()).then_some(s))
        }
        _ => Err(erro400(&format!("{nome} must be text"))),
    }
}

/// "Quando X, eu faço Y": hora vai para a coluna própria; gatilho em palavras fica junto do passo.
fn gatilho(quando: Option<String>, passo: Option<&str>) -> (Option<String>, Option<String>) {
    let Some(q) = quando else { return (passo.map(String::from), None) };
    if q.len() == 5 && NaiveTime::parse_from_str(&q, "%H:%M").is_ok() {
        return (passo.map(String::from), Some(q));
    }
    let baixo = q.to_lowercase();
    let frase = if ["when ", "after ", "before "].iter().any(|p| baixo.starts_with(p)) {
        let mut c = q.chars();
        c.next().map(|p| p.to_uppercase().chain(c).collect()).unwrap_or_default()
    } else {
        format!("When {q}")
    };
    (Some(passo.map_or_else(|| frase.clone(), |p| format!("{frase}: {p}"))), None)
}

/// Grava o próximo passo e devolve o pedido que o desfaz.
async fn gravar_passo(pool: &SqlitePool, id: &str, passo: &str) -> Passo<Value> {
    let p = FocoParcial { proximo_passo: Some(Some(passo.into())), ..Default::default() };
    let (antes, _) = crate::foco::gravar(pool, id, p, "ui").await.map_err(falha)?;
    Ok(pedido("PATCH", format!("/api/foco/{id}"), json!({ "proximoPasso": antes.proximo_passo })))
}

async fn restaurar(pool: &SqlitePool, v: &Value) -> Passo<Value> {
    let quando = v["data"].as_str().filter(|d| data(d).is_some()).ok_or_else(|| erro400("invalid date"))?;
    if v["dia"].is_null() {
        dia::apagar(pool, quando).await.map_err(falha)?;
    } else {
        let d: Dia = serde_json::from_value(v["dia"].clone()).map_err(falha)?;
        if d.data != quando || !MODOS.contains(&d.modo.as_str()) || d.escolhidas.len() > MAXIMO {
            return Err(erro400("invalid day"));
        }
        dia::por(pool, &d).await.map_err(falha)?;
    }
    Ok(json!({ "restaurado": true }))
}

/// A observação que a rotina da manhã lê, uma por dia.
async fn registrar_checkin(pool: &SqlitePool, hoje: &str, modo: &str) -> Passo<()> {
    let ja = perfil::listar_observacoes(pool, Some(ORIGEM_CHECKIN), Some(inicio_do_dia(hoje))).await.map_err(falha)?;
    if ja.iter().any(|o| o.texto.starts_with("check-in de manhã: modo ")) {
        return Ok(());
    }
    let palavra = if modo == "dificil" { "disfuncao" } else { "normal" };
    perfil::criar_observacao(pool, &format!("check-in de manhã: modo {palavra}"), ORIGEM_CHECKIN).await.map_err(falha)?;
    Ok(())
}

pub(crate) async fn iniciar_dia(pool: &SqlitePool, corpo: &Value, hoje: &str, agora: Ms) -> Passo<Value> {
    if !corpo["restaurar"].is_null() {
        return restaurar(pool, &corpo["restaurar"]).await;
    }
    let modo = corpo["modo"].as_str().filter(|m| MODOS.contains(m)).ok_or_else(|| erro400("modo must be normal, leve or dificil"))?;
    let lista = corpo["escolhidas"].as_array().ok_or_else(|| erro400("escolhidas must be a list"))?;
    let mut escolhidas: Vec<Task> = Vec::new();
    for v in lista {
        let id = v.as_str().ok_or_else(|| erro400("escolhidas must contain only ids"))?;
        if !escolhidas.iter().any(|t| t.id == id) {
            escolhidas.push(aberta(pool, id).await?);
        }
    }
    if escolhidas.len() > MAXIMO {
        return Err(erro400("Choose at most 3 tasks."));
    }
    let quando = linha(corpo, "quando", MAX_GATILHO)?;
    let passo = linha(corpo, "passo", MAX_PASSO)?;
    let focos = foco::mapa(pool).await.map_err(falha)?;
    let mut mudancas = Vec::new();
    let pedidas = match &corpo["mudancas"] {
        Value::Null => &[][..],
        Value::Array(l) if l.len() <= MAX_MUDANCAS => l.as_slice(),
        _ => return Err(erro400("mudancas must be a list of up to 200 items")),
    };
    for m in pedidas {
        let id = m["id"].as_str().ok_or_else(|| erro400("item without id"))?;
        let para = match m.get("plannedFor") {
            Some(Value::Null) => Value::Null,
            Some(Value::String(d)) if data(d).is_some() => json!(d),
            _ => return Err(erro400("plannedFor must be a YYYY-MM-DD date or null")),
        };
        let t = aberta(pool, id).await?;
        if t.frequency.is_some() {
            return Err(erro400(&format!("\"{}\" repeats and does not change day.", t.title)));
        }
        if eh_fatal(&t) || focos.get(id).is_some_and(|f| f.prazo_tipo.as_deref() == Some("real")) {
            return Err(erro400(&format!("\"{}\" has a real due date and stays where it is.", t.title)));
        }
        if !escolhidas.iter().any(|e| e.id == id) {
            mudancas.push((t, para));
        }
    }

    let antes = dia::buscar(pool, hoje).await.map_err(falha)?;
    let mut desfazer = Vec::new();
    for (t, para) in mudancas {
        mudar_tarefa(pool, &t.id, json!({ "plannedFor": para })).await?;
        desfazer.push(volta_da_tarefa(&t.id, json!({ "plannedFor": t.planned_for })));
    }
    for t in &escolhidas {
        if t.frequency.is_none() && t.planned_for.as_deref() != Some(hoje) {
            mudar_tarefa(pool, &t.id, json!({ "plannedFor": hoje })).await?;
            desfazer.push(volta_da_tarefa(&t.id, json!({ "plannedFor": t.planned_for })));
        }
    }
    let primeira = escolhidas.first().map(|t| t.id.clone());
    if let Some((id, p)) = primeira.as_deref().zip(passo.as_deref()) {
        desfazer.push(gravar_passo(pool, id, p).await?);
    }
    let (primeiro_passo, primeira_hora) = gatilho(quando, passo.as_deref());
    let mut d = antes.clone().unwrap_or_else(|| Dia::vazio(hoje));
    d.modo = modo.into();
    d.escolhidas = escolhidas.iter().map(|t| t.id.clone()).collect();
    d.primeiro_passo = primeiro_passo;
    d.primeira_hora = primeira_hora;
    d.comecou_em = d.comecou_em.or(Some(agora));
    d.fechou_em = None;
    d.atualizado_em = agora;
    dia::por(pool, &d).await.map_err(falha)?;
    registrar_checkin(pool, hoje, modo).await?;
    if let Some(id) = primeira.filter(|_| corpo["comecar"] == true) {
        let corria = timeentries::aberta(pool).await.map_err(falha)?.is_some_and(|e| e.task_id == id);
        timeentries::iniciar(pool, &id).await.map_err(falha)?;
        if !corria {
            desfazer.push(pedido("POST", "/api/agora/parar".into(), json!({ "taskId": id })));
        }
    }
    desfazer.push(volta_do_dia(hoje, &antes));
    Ok(json!({ "dia": d, "desfazer": desfazer }))
}

enum Destino {
    Dia(String),
    Esperar,
    Desistir,
}

/// "Não vou fazer": conclui sem passar por `completar`, que registraria o marco de protocolo do caso
/// como se a tarefa tivesse sido feita. O histórico e o contador seguem a mesma regra.
pub(crate) async fn desistir(pool: &SqlitePool, t: &Task) -> Passo<()> {
    let p = tasks::TaskParcial { status: Some("done".into()), completed_at: Some(Some(Ms::agora())), ..Default::default() };
    tasks::atualizar_task(pool, &t.id, p).await.map_err(falha)?;
    tasks::criar_evento(pool, &t.id, "status", Some(&t.status), Some("done"), "ui").await.map_err(falha)?;
    tasks::criar_evento(pool, &t.id, "desistiu", None, Some("I won't do it"), "ui").await.map_err(falha)?;
    timeentries::fechar_aberta(pool, Some(&t.id), "pausada").await.map_err(falha)?;
    Ok(())
}

pub(crate) async fn encerrar(pool: &SqlitePool, corpo: &Value, hoje: &str, agora: Ms) -> Passo<Value> {
    let fechar = corpo["fechar"] != false;
    let reabrir = corpo["reabrir"] == true;
    let lista = match &corpo["destinos"] {
        Value::Null => &[][..],
        Value::Array(l) if l.len() <= MAX_MUDANCAS => l.as_slice(),
        _ => return Err(erro400("destinos must be a list of up to 200 items")),
    };
    let mut plano = Vec::new();
    for item in lista {
        let id = item["id"].as_str().ok_or_else(|| erro400("item without id"))?;
        let destino = match item["para"].as_str() {
            Some("esperar") => Destino::Esperar,
            Some("desistir") => Destino::Desistir,
            Some(d) if data(d).is_some() && d > hoje => Destino::Dia(d.into()),
            _ => return Err(erro400("Choose a day after today, wait or give up.")),
        };
        let t = tasks::buscar_task(pool, id).await.map_err(falha)?.ok_or_else(|| erro400("Tarefa não encontrada."))?;
        if t.frequency.is_some() {
            return Err(erro400(&format!("\"{}\" repeats and does not change day.", t.title)));
        }
        // Concluída por fora ou pedido repetido: não há o que mudar.
        if t.status != "done" {
            plano.push((t, destino));
        }
    }
    let proxima = dia_util_depois(hoje, 1);
    let amanha = match &corpo["amanha"] {
        Value::Null => None,
        v => {
            let id = v["taskId"].as_str().ok_or_else(|| erro400("amanha without taskId"))?;
            Some((aberta(pool, id).await?, linha(v, "quando", MAX_GATILHO)?, linha(v, "passo", MAX_PASSO)?))
        }
    };

    let mut desfazer = Vec::new();
    for (t, destino) in plano {
        match destino {
            Destino::Dia(d) => {
                timeentries::fechar_aberta(pool, Some(&t.id), "pausada").await.map_err(falha)?;
                mudar_tarefa(pool, &t.id, json!({ "plannedFor": d })).await?;
                desfazer.push(volta_da_tarefa(&t.id, json!({ "plannedFor": t.planned_for })));
            }
            Destino::Esperar => {
                timeentries::fechar_aberta(pool, Some(&t.id), "pausada").await.map_err(falha)?;
                mudar_tarefa(pool, &t.id, json!({ "status": "waiting", "plannedFor": dia_util_depois(hoje, 3) })).await?;
                desfazer.push(volta_da_tarefa(&t.id, json!({ "status": t.status, "plannedFor": t.planned_for })));
            }
            Destino::Desistir => {
                desistir(pool, &t).await?;
                desfazer.push(volta_da_tarefa(&t.id, json!({ "status": t.status })));
            }
        }
    }
    if let Some((t, quando, passo)) = amanha {
        if t.frequency.is_none() && t.planned_for.as_deref() != Some(proxima.as_str()) {
            mudar_tarefa(pool, &t.id, json!({ "plannedFor": proxima })).await?;
            desfazer.push(volta_da_tarefa(&t.id, json!({ "plannedFor": t.planned_for })));
        }
        if let Some(p) = passo.as_deref() {
            desfazer.push(gravar_passo(pool, &t.id, p).await?);
        }
        let antes = dia::buscar(pool, &proxima).await.map_err(falha)?;
        let mut d = antes.clone().unwrap_or_else(|| Dia::vazio(&proxima));
        d.escolhidas.retain(|id| *id != t.id);
        d.escolhidas.insert(0, t.id.clone());
        d.escolhidas.truncate(MAXIMO);
        (d.primeiro_passo, d.primeira_hora) = gatilho(quando, passo.as_deref());
        d.atualizado_em = agora;
        dia::por(pool, &d).await.map_err(falha)?;
        desfazer.push(volta_do_dia(&proxima, &antes));
    }
    let antes = dia::buscar(pool, hoje).await.map_err(falha)?;
    let mut d = antes.clone();
    if fechar || reabrir {
        let mut novo = antes.clone().unwrap_or_else(|| Dia::vazio(hoje));
        novo.fechou_em = if reabrir { None } else { novo.fechou_em.or(Some(agora)) };
        novo.atualizado_em = agora;
        dia::por(pool, &novo).await.map_err(falha)?;
        if !reabrir {
            // Dia fechado não deixa contador correndo até o corte de 6 h.
            timeentries::fechar_aberta(pool, None, "pausada").await.map_err(falha)?;
        }
        desfazer.push(volta_do_dia(hoje, &antes));
        d = Some(novo);
    }
    Ok(json!({ "dia": d, "desfazer": desfazer }))
}

pub async fn get(pool: &SqlitePool) -> Response {
    match montar(pool, &hoje_sp(), Ms::agora()).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}

fn responder(r: Passo<Value>) -> Response {
    r.map_or_else(|e| e, |v| resposta(StatusCode::OK, &v))
}

pub async fn comecar(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    responder(iniciar_dia(pool, &corpo, &hoje_sp(), Ms::agora()).await)
}

pub async fn fechar(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    if !corpo.is_object() {
        return erro400("o corpo deve ser um objeto JSON");
    }
    responder(encerrar(pool, &corpo, &hoje_sp(), Ms::agora()).await)
}
