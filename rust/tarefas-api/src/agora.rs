//! Tela Agora (`rust/tarefas-tela`): a fila do dia, já filtrada e em ordem, e o botão Começar.
//!
//! Só existe em Rust, como `/api/orquestrador`: não há `route.ts` equivalente.
//!
//! - `GET /api/agora`: `{ hoje, emAndamento, fila, doClaude, externos, carga, dia, proximoCompromisso, capturas,
//!   diasFora, contadorParou }`. Não grava tarefa nem contador.
//! - `POST /api/agora/comecar` `{ taskId }`: `timeentries::iniciar`, a mesma regra do `startTimeEntry`.
//! - `POST /api/agora/parar` `{ taskId, ondeParei?, proximoPasso? }`: fecha o contador dessa tarefa. Com texto,
//!   grava no foco e devolve `antes`.
//!
//! Recorrente se decide por `frequency`, nunca pela marca `recorrente` da agenda: a marca falta nas
//! listadas pelo prazo, e concluir uma dessas com `complete` encerraria a repetição para sempre.

use std::collections::{HashMap, HashSet};

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use chrono::Timelike;
use serde_json::{Map, Value, json};
use tarefas_dados::foco::Foco;
use tarefas_dados::modelos::{Task, TimeEntry};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, capturas, dia as dias, ocorrencias, tasks, timeentries, worklog};

use crate::abrir_pasta::raiz;
use crate::escrita::{erro400, ler_json};
use crate::tasks_get::hoje_sp;
use crate::{agenda, foco, icm, json as resposta};

/// Hora ausente vai para o fim do dia dela.
const SEM_HORA: &str = "99:99";

fn preenchido(v: &Option<String>) -> Option<&str> {
    v.as_deref().filter(|s| !s.is_empty())
}

pub(crate) fn bloqueada(t: &Task, abertas: &[Task]) -> bool {
    preenchido(&t.depends_on_id).is_some_and(|dep| abertas.iter().any(|o| o.id == dep))
}

/// Pasta é opcional (the user, 28/12/2026); a tela oferece vincular a que falta e avisa a que sumiu.
pub(crate) fn pasta(t: &Task) -> &'static str {
    match t.source_path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        None => "falta",
        Some(p) if raiz().join(p).exists() => "ok",
        Some(_) => "sumiu",
    }
}

/// Posição na fila: grupo, ordem da escolha, data e hora. O empate fica com a ordem da lista (`order`, criação).
type Chave<'a> = (u8, usize, &'a str, &'a str);

/// O prazo de fora ou fatal vem antes das escolhidas; o prazo sem tipo, depois.
const GRUPOS: [&str; 6] = ["andamento", "prazo", "escolhida", "prazo", "hoje", "atrasada"];
/// Quantas, do começo da fila, têm o handoff lido.
const COM_HANDOFF: usize = 12;
/// Por quanto tempo a tela ainda diz que o contador parou com a conversa.
const PAROU_HA_POUCO_MS: i64 = 12 * 60 * 60 * 1000;

/// Em espera segue a mesma regra: entra quando chega o dia de conferir (the user, 28/12/2026).
/// `None` = a tarefa não é de agora. `do_dia` são as recorrentes que a agenda lista hoje.
/// Prazo que é "meta" não sobe a tarefa: vale o dia planejado (sem ele, a data da meta faz esse papel).
fn chave<'a>(
    t: &'a Task,
    f: Option<&Foco>,
    escolhida: Option<usize>,
    hoje: &str,
    correndo: Option<&str>,
    do_dia: &HashSet<&str>,
    abertas: &[Task],
) -> Option<Chave<'a>> {
    if correndo == Some(t.id.as_str()) {
        return Some((0, 0, "", ""));
    }
    if bloqueada(t, abertas) {
        return None;
    }
    if t.frequency.is_some() && !do_dia.contains(t.id.as_str()) {
        return None;
    }
    let tipo = f.and_then(|f| f.prazo_tipo.as_deref());
    let fatal = foco::eh_fatal(t);
    let meta = tipo == Some("meta") && !fatal;
    let vencendo = preenchido(&t.deadline).filter(|d| *d <= hoje);
    let por_prazo = |grupo: u8| {
        vencendo.filter(|_| !meta).map(|p| (grupo, 0, p, preenchido(&t.deadline_time).unwrap_or(SEM_HORA)))
    };
    if (fatal || tipo == Some("real")) && vencendo.is_some() {
        return por_prazo(1);
    }
    if let Some(n) = escolhida {
        return Some((2, n, "", ""));
    }
    if let Some(c) = por_prazo(3) {
        return Some(c);
    }
    let hora = preenchido(&t.planned_time).unwrap_or(SEM_HORA);
    // Hoje: quem tem hora, depois o prazo de fora ou fatal até amanhã, depois o resto na ordem da lista.
    let ate_amanha = || {
        let dia = chrono::NaiveDate::parse_from_str(hoje, "%Y-%m-%d").ok().and_then(|d| d.succ_opt());
        preenchido(&t.deadline).is_some_and(|p| dia.is_some_and(|d| *p <= *d.format("%Y-%m-%d").to_string()))
    };
    let resto = usize::from(hora == SEM_HORA && !((fatal || tipo == Some("real")) && ate_amanha()));
    match preenchido(&t.planned_for).or(vencendo.filter(|_| meta)) {
        _ if t.frequency.is_some() => Some((4, resto, "", hora)),
        Some(dia) if dia == hoje => Some((4, resto, "", hora)),
        Some(dia) if dia < hoje => Some((5, 0, dia, hora)),
        Some(_) => None,
        // `belongsInHoje`: sem dia marcado, mas já em curso, conta como de hoje.
        None => (t.status == "doing").then_some((4, resto, "", hora)),
    }
}

/// O Claude faz: fica fora da fila, a não ser com o contador correndo ou prazo fatal no dia.
fn do_claude(t: &Task, f: Option<&Foco>, hoje: &str, correndo: Option<&str>) -> bool {
    f.and_then(|f| f.quem_faz.as_deref()) == Some("claude")
        && correndo != Some(t.id.as_str())
        && !(foco::eh_fatal(t) && preenchido(&t.deadline).is_some_and(|d| d <= hoje))
}

/// O próximo compromisso de hoje que ainda não começou, pela hora de São Paulo.
fn proximo_compromisso(externos: &[Value], agora: Ms) -> Option<Value> {
    let em_sp = chrono::DateTime::from_timestamp_millis(agora.0)?.with_timezone(&chrono_tz::America::Sao_Paulo);
    let ja = i64::from(em_sp.hour() * 60 + em_sp.minute());
    externos
        .iter()
        .filter_map(|x| {
            let hora = x["plannedTime"].as_str()?;
            let (h, m) = hora.split_once(':')?;
            let faltam = h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()? - ja;
            (faltam > 0).then(|| (faltam, hora, &x["title"]))
        })
        .min_by_key(|(faltam, ..)| *faltam)
        .map(|(faltam, hora, titulo)| json!({ "title": titulo, "hora": hora, "faltamMin": faltam }))
}

/// O contador da tarefa da frente parou sozinho, há pouco, porque a conversa com o Claude terminou?
async fn contador_parou(pool: &SqlitePool, id: &str, agora: Ms) -> Result<Option<Value>, tarefas_dados::Erro> {
    let todos = timeentries::listar_das_tasks(pool, &[id.to_string()]).await?;
    Ok(todos
        .into_iter()
        .max_by_key(|e| e.started_at)
        .filter(|e| e.end_reason.as_deref() == Some("sessao_encerrada"))
        .and_then(|e| e.ended_at)
        .filter(|fim| agora.0 - fim.0 < PAROU_HA_POUCO_MS)
        .map(|fim| json!({ "taskId": id, "em": fim.0 })))
}

/// O contador aberto, se ainda vale: passado o teto de 6 h, o corte o daria por esquecido.
fn vigente(e: Option<TimeEntry>, agora: Ms) -> Option<TimeEntry> {
    e.filter(|e| agora.0 - e.started_at.0 <= timeentries::TOLERANCIA_TIMER_MS)
}

fn em_andamento(e: &TimeEntry) -> Value {
    json!({ "taskId": e.task_id, "desde": e.started_at.0 })
}

pub(crate) async fn montar(pool: &SqlitePool, hoje: &str, agora: Ms) -> Result<Value, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let dia = agenda::dia(pool, hoje).await?;
    let itens: &[Value] = dia["tarefas"].as_array().map_or(&[], Vec::as_slice);
    let abertas: Vec<Task> =
        tasks::listar_tasks(pool, None, None, None).await.map_err(texto)?.into_iter().filter(|t| t.status != "done").collect();
    let aberta = vigente(timeentries::aberta(pool).await.map_err(texto)?, agora)
        // Contador de tarefa já concluída (por fora do app) não tem cartão para mostrar.
        .filter(|e| abertas.iter().any(|t| t.id == e.task_id));

    let ids: Vec<String> = abertas.iter().filter(|t| t.frequency.is_some()).map(|t| t.id.clone()).collect();
    let feitas: HashSet<String> = ocorrencias::listar_intervalo(pool, &ids, hoje, hoje)
        .await
        .map_err(texto)?
        .into_iter()
        .filter(|o| o.completed)
        .map(|o| o.task_id)
        .collect();
    let do_dia: HashSet<&str> = itens.iter().filter_map(|t| t["id"].as_str()).filter(|id| !feitas.contains(*id)).collect();

    let correndo = aberta.as_ref().map(|e| e.task_id.as_str());
    let focos = tarefas_dados::foco::mapa(pool).await.map_err(texto)?;
    let do_banco = dias::buscar(pool, hoje).await.map_err(texto)?.unwrap_or_else(|| dias::Dia::vazio(hoje));
    let escolhida = |id: &str| do_banco.escolhidas.iter().take(dias::MAXIMO).position(|e| e == id).map(|n| n + 1);
    let mut de_hoje: Vec<(Chave, &Task)> = abertas
        .iter()
        .filter_map(|t| chave(t, focos.get(&t.id), escolhida(&t.id), hoje, correndo, &do_dia, &abertas).map(|c| (c, t)))
        .collect();
    de_hoje.sort_by_key(|(c, _)| *c);
    let (claude, fila): (Vec<_>, Vec<_>) =
        de_hoje.into_iter().partition(|(_, t)| do_claude(t, focos.get(&t.id), hoje, correndo));

    let trabalho = worklog::ultimo_por_tarefa(pool).await.map_err(texto)?;
    let primeiras: Vec<&Task> = fila.iter().take(COM_HANDOFF).map(|(_, t)| *t).collect();
    let mut handoffs: HashMap<String, Value> = icm::de_varias(&primeiras, &trabalho, hoje).await;

    let mut item = |((grupo, ..), t): (Chave, &Task)| {
        // `abertas` vem por `order`: a primeira filha aberta é o próximo passo.
        let passo = abertas.iter().find(|f| f.parent_id.as_deref() == Some(t.id.as_str())).map(|f| f.title.as_str());
        json!({
            "id": t.id,
            "title": t.title,
            "workspace": t.workspace,
            "status": t.status,
            "plannedFor": t.planned_for,
            "plannedTime": t.planned_time,
            "deadline": t.deadline,
            "deadlineTime": t.deadline_time,
            "estimateMin": t.estimate_min,
            "recorrente": t.frequency.is_some(),
            "pasta": pasta(t),
            "caminho": t.source_path,
            "descricao": t.description,
            "grupo": GRUPOS[usize::from(grupo)],
            "comecePor": passo,
            "foco": foco::na_tela(focos.get(&t.id), t),
            "handoff": handoffs.remove(&t.id).unwrap_or(Value::Null),
            "escolhida": escolhida(&t.id),
        })
    };
    let fila: Vec<Value> = fila.into_iter().map(&mut item).collect();
    let claude: Vec<Value> = claude.into_iter().map(&mut item).collect();
    let externos: Vec<Value> = itens
        .iter()
        .filter(|t| t["externo"] == true)
        .map(|t| json!({ "title": t["title"], "plannedTime": t["plannedTime"] }))
        .collect();
    let parou = match fila.first().and_then(|t| t["id"].as_str()).filter(|_| aberta.is_none()) {
        Some(id) => contador_parou(pool, id, agora).await.map_err(texto)?,
        None => None,
    };
    Ok(json!({
        "hoje": hoje,
        "emAndamento": aberta.as_ref().map(em_andamento),
        "fila": fila,
        "doClaude": claude,
        "externos": externos,
        "carga": { "cargaMin": dia["cargaMin"], "capacidadeMin": dia["capacidadeMin"], "percentual": dia["percentual"] },
        "dia": {
            "modo": do_banco.modo,
            "escolhidas": do_banco.escolhidas,
            "comecou": do_banco.comecou_em.is_some(),
            "fechou": do_banco.fechou_em.is_some(),
            "primeiroPasso": do_banco.primeiro_passo,
            "primeiraHora": do_banco.primeira_hora,
        },
        "proximoCompromisso": proximo_compromisso(&externos, agora),
        "capturas": capturas::pendentes(pool).await.map_err(texto)?.len(),
        "diasFora": crate::dia::dias_fora(pool, hoje).await?,
        "contadorParou": parou,
    }))
}

pub async fn get(pool: &SqlitePool) -> Response {
    match montar(pool, &hoje_sp(), Ms::agora()).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}

pub async fn comecar(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    let Some(id) = corpo["taskId"].as_str().filter(|s| !s.is_empty()) else {
        return erro400("taskId is required");
    };
    match tasks::buscar_task(pool, id).await {
        Ok(Some(t)) if t.status == "done" => return erro400("This task is already done."),
        Ok(Some(_)) => {}
        Ok(None) => return erro400("Task not found."),
        Err(e) => return erro400(&e.to_string()),
    }
    match timeentries::iniciar(pool, id).await {
        Ok(Some(e)) => resposta(StatusCode::OK, &json!({ "emAndamento": em_andamento(&e) })),
        Ok(None) => erro400("Task not found."),
        Err(e) => erro400(&e.to_string()),
    }
}

/// Parar é escolha, não esquecimento: o motivo próprio separa isso do corte automático.
pub async fn parar(pool: &SqlitePool, req: Request) -> Response {
    let corpo = ler_json(req).await.unwrap_or(Value::Null);
    let Some(id) = corpo["taskId"].as_str().filter(|s| !s.is_empty()) else {
        return erro400("taskId is required");
    };
    let notas: Map<String, Value> =
        ["ondeParei", "proximoPasso"].into_iter().filter_map(|k| Some((k.to_string(), corpo.get(k)?.clone()))).collect();
    // Confere o texto antes de mexer no contador.
    let parcial = match foco::ler(&notas) {
        Ok(p) => p,
        Err(e) => return erro400(&e),
    };
    let parou = match timeentries::fechar_aberta(pool, Some(id), "pausada").await {
        Ok(e) => e.is_some(),
        Err(e) => return erro400(&e.to_string()),
    };
    if notas.is_empty() {
        return resposta(StatusCode::OK, &json!({ "parou": parou }));
    }
    match foco::gravar(pool, id, parcial, "ui").await {
        Ok((antes, _)) => {
            let volta: Map<String, Value> = notas
                .keys()
                .map(|k| {
                    let v = if k == "ondeParei" { &antes.onde_parei } else { &antes.proximo_passo };
                    (k.clone(), json!(v))
                })
                .collect();
            resposta(StatusCode::OK, &json!({ "parou": parou, "antes": volta }))
        }
        Err(e) => erro400(&e),
    }
}
