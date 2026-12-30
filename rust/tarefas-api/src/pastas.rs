//! `GET /api/pastas`: as pastas de trabalho (ICM) ligadas às tarefas abertas e as que têm `PRAZO:` pela frente.
//! `GET /api/pastas/tarefa/{id}`: `{ pasta }`, a pasta de uma tarefa, ou nulo. Só leitura. Só existe em Rust.
//!
//! O texto lido dos arquivos vai só para a resposta: nunca para o banco, o log ou aviso.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};
use tarefas_dados::modelos::{Task, WorkLog};
use tarefas_dados::{SqlitePool, sessoes, tasks, worklog};
use tarefas_icm::{Pasta, Selo};

use crate::escrita::erro400;
use crate::tasks_get::hoje_sp;
use crate::{icm, json as resposta};

const AREAS: [&str; 5] = ["financas", "musica", "atelier", "produtos", "comercial"];
const VALIDADE: Duration = Duration::from_secs(5 * 60);
const MAX_RESUMO: usize = 200;

/// Quando, de que raiz e de que dia é a varredura guardada.
type Guardada = (Instant, PathBuf, String, Arc<Vec<Pasta>>);
static VARREDURA: Mutex<Option<Guardada>> = Mutex::new(None);

/// A varredura das áreas, guardada por 5 minutos. A trava segura um segundo pedido até a primeira terminar.
fn varredura(raiz: &Path, hoje: &str) -> Arc<Vec<Pasta>> {
    let mut g = VARREDURA.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((em, r, dia, v)) = g.as_ref()
        && em.elapsed() < VALIDADE
        && r == raiz
        && dia == hoje
    {
        return v.clone();
    }
    let v = Arc::new(tarefas_icm::varrer(raiz, &AREAS, hoje));
    *g = Some((Instant::now(), raiz.to_path_buf(), hoje.to_string(), v.clone()));
    v
}

/// Lê as pastas uma vez, com o servidor recém-ligado: a primeira leitura do disco passa de 5 s, as seguintes não.
pub(crate) fn aquecer() {
    varredura(&icm::raiz(), &hoje_sp());
}

/// Um caminho para comparar: sem caixa, com `\` e sem barra no fim.
fn chave(caminho: &str) -> String {
    caminho.replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// O nome da pasta, sem a data do começo e sem hífens.
pub(crate) fn nome_legivel(caminho: &Path) -> String {
    let bruto = caminho.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let data = regex_lite::Regex::new(r"^\d{4}-\d{2}(?:-\d{2})?(?:[-_ ]+|$)").expect("expressão fixa");
    let sem = data.replace(bruto.trim_start_matches('_'), "").replace('-', " ");
    let mut letras = sem.trim().chars();
    letras.next().map_or(bruto.clone(), |p| p.to_uppercase().chain(letras).collect())
}

/// `AAAA-MM-DD` vira `Dec 28`.
pub(crate) fn dia_mes(data: &str) -> String {
    match (data.get(8..10), data.get(5..7)) {
        (Some(d), Some(m)) => {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let month = m.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1)));
            month.map_or_else(|| data.into(), |n| format!("{n} {}", d.trim_start_matches('0')))
        }
        _ => data.to_string(),
    }
}

fn cortar(s: &str) -> String {
    match s.char_indices().nth(MAX_RESUMO) {
        Some((i, _)) => format!("{}...", s[..i].trim_end()),
        None => s.to_string(),
    }
}

struct Linha {
    pasta: Pasta,
    tarefas: Vec<Task>,
}

/// O motivo mais grave para a pasta pedir atenção: ordem, id e frase. E onde o prazo diverge do da tarefa.
struct Avaliada {
    motivo: Option<(u8, &'static str, String)>,
    divergencias: Vec<Value>,
}

fn avaliar(l: &Linha, trabalho: Option<i64>, hoje: &str) -> Avaliada {
    let nada = Avaliada { motivo: None, divergencias: Vec::new() };
    let Some(h) = l.pasta.handoff.as_ref().map(|a| &a.conteudo).filter(|h| !h.encerrado) else { return nada };
    let datas = || h.prazos.iter().filter(|p| p.legivel).filter_map(|p| p.data.as_deref());
    let futuros: Vec<&str> = datas().filter(|d| *d >= hoje).collect();

    let mut divergencias = Vec::new();
    if let [prazo] = futuros[..]
        && !l.tarefas.iter().any(|t| t.deadline.as_deref() == Some(prazo))
    {
        // Prazo antes do da pasta é etapa; só o que ficou depois preocupa, mesmo que seja data própria ("meta").
        let depois: Vec<&Task> = l
            .tarefas
            .iter()
            .filter(|t| t.deadline.as_deref().is_some_and(|d| d > prazo))
            .collect();
        if let [t] = depois[..] {
            divergencias.push(json!({ "prazoDoHandoff": prazo,
                "tarefa": { "id": t.id, "title": t.title, "deadline": t.deadline } }));
        }
    }

    let selos = tarefas_icm::selos(&l.pasta, trabalho, hoje);
    let motivo = if selos.contains(&Selo::PrazoVencido) {
        let d = datas().filter(|d| *d < hoje).max().unwrap_or(hoje);
        Some((0, Selo::PrazoVencido.id(), format!("The handoff has a deadline of {}, which has passed.", dia_mes(d))))
    } else if let Some(d) = futuros.iter().min().filter(|_| l.tarefas.is_empty()) {
        Some((1, "prazo-sem-tarefa", format!("The handoff has a deadline on {} and there is no task for it.", dia_mes(d))))
    } else if let Some(d) = divergencias.first() {
        let de = |v: &Value| dia_mes(v.as_str().unwrap_or_default());
        let frase = format!("The handoff says {} and the task says {}.", de(&d["prazoDoHandoff"]), de(&d["tarefa"]["deadline"]));
        Some((2, "prazo-diferente", frase))
    } else if selos.contains(&Selo::Velho) {
        Some((3, Selo::Velho.id(), "There was work here after the last change to the handoff.".to_string()))
    } else if selos.contains(&Selo::SemPasso) {
        Some((4, Selo::SemPasso.id(), Selo::SemPasso.frase().to_string()))
    } else {
        None
    };
    Avaliada { motivo, divergencias }
}

/// Junta as tarefas por pasta e acrescenta as achadas com prazo pela frente e sem tarefa.
fn juntar(raiz: &Path, hoje: &str, abertas: Vec<Task>) -> Vec<Linha> {
    let mut linhas: Vec<Linha> = Vec::new();
    let mut onde: HashMap<String, usize> = HashMap::new();
    let mut lidas: HashMap<String, Option<Pasta>> = HashMap::new();
    for t in abertas {
        let Some(caminho) = t.source_path.as_deref().map(str::trim).filter(|c| !c.is_empty()) else { continue };
        let lida = lidas.entry(caminho.to_string()).or_insert_with(|| tarefas_icm::abrir(raiz, caminho, hoje).ok());
        // Sem área é a própria raiz: o handoff dela é da casa toda, não de um projeto.
        let Some(p) = lida.clone().filter(|p| !p.area.is_empty()) else { continue };
        if p.caminho.components().any(|c| c.as_os_str().eq_ignore_ascii_case("_privado")) {
            continue;
        }
        let i = *onde.entry(chave(&p.caminho.to_string_lossy())).or_insert_with(|| {
            linhas.push(Linha { pasta: p.clone(), tarefas: Vec::new() });
            linhas.len() - 1
        });
        linhas[i].pasta.subiu = linhas[i].pasta.subiu.min(p.subiu);
        linhas[i].tarefas.push(t);
    }
    for p in varredura(raiz, hoje).iter() {
        let com_prazo = p.handoff.as_ref().is_some_and(|a| {
            a.conteudo.prazos.iter().any(|x| x.legivel && x.data.as_deref().is_some_and(|d| d >= hoje))
        });
        // A varredura devolve o caminho sob a raiz como foi pedida; `abrir` devolve o real.
        if !com_prazo {
            continue;
        }
        let Ok(p) = tarefas_icm::abrir(raiz, &p.caminho.to_string_lossy(), hoje) else { continue };
        if let std::collections::hash_map::Entry::Vacant(v) = onde.entry(chave(&p.caminho.to_string_lossy())) {
            v.insert(linhas.len());
            linhas.push(Linha { pasta: p, tarefas: Vec::new() });
        }
    }
    linhas
}

/// O último registro de trabalho da pasta: das conversas das tarefas dela ou abertas nela.
fn ultima<'a>(l: &Linha, registros: &'a [WorkLog], tarefa_da_sessao: &HashMap<String, String>) -> Option<&'a WorkLog> {
    let aqui = chave(&l.pasta.caminho.to_string_lossy());
    let ids: HashSet<&str> = l.tarefas.iter().map(|t| t.id.as_str()).collect();
    // `registros` vem do mais novo ao mais velho.
    registros
        .iter()
        .find(|w| tarefa_da_sessao.get(&w.session_id).is_some_and(|id| ids.contains(id.as_str())) || chave(&w.cwd) == aqui)
}

fn como_json(mut l: Linha, a: &Avaliada, conversa: Option<&WorkLog>, hoje: &str) -> Value {
    l.tarefas.sort_by(|x, y| {
        let c = |t: &Task| (t.deadline.clone().unwrap_or_else(|| "9999".into()), t.order);
        c(x).cmp(&c(y))
    });
    let p = &l.pasta;
    let h = p.handoff.as_ref().map(|a| &a.conteudo);
    let passo = h.and_then(|h| h.passo.as_ref());
    let mut prazos: Vec<_> = h
        .iter()
        .flat_map(|h| &h.prazos)
        .filter(|x| x.legivel && x.data.as_deref().is_some_and(|d| d >= hoje))
        .collect();
    prazos.sort_by(|a, b| (&a.data, &a.hora).cmp(&(&b.data, &b.hora)));
    let caminho = p.caminho.to_string_lossy();
    json!({
        "chave": chave(&caminho),
        "nome": nome_legivel(&p.caminho),
        "area": p.area.to_lowercase(),
        "caminho": caminho,
        "passo": passo.map(|x| &x.texto),
        "passoData": passo.and_then(|x| x.data.as_ref()).or(h.and_then(|h| h.data_topo.as_ref())),
        "ambiguo": passo.is_some_and(|x| x.ambiguo),
        "selo": a.motivo.as_ref().map(|(_, id, frase)| json!({ "id": id, "frase": frase })),
        "prazos": prazos.iter().map(|x| json!({ "data": x.data, "hora": x.hora, "texto": x.texto })).collect::<Vec<_>>(),
        "modificado": p.handoff.as_ref().and_then(|a| dia_sp(a.modificado_ms)),
        "encerrado": h.is_some_and(|h| h.encerrado),
        "subiu": p.subiu,
        "tarefas": l.tarefas.iter().map(|t| json!({ "id": t.id, "title": t.title, "deadline": t.deadline,
            "plannedFor": t.planned_for, "status": t.status })).collect::<Vec<_>>(),
        "ultimaConversa": conversa.map(|w| json!({ "em": w.created_at, "resumo": w.summary.as_deref().map(cortar) })),
        "humanoCheca": p.contexto.as_ref().map_or(&[][..], |c| &c.conteudo.humano_checa),
        "divergencias": a.divergencias,
    })
}

/// O dia em São Paulo (UTC-3) de um instante em milissegundos.
fn dia_sp(ms: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms - 3 * 3_600_000).map(|d| d.format("%Y-%m-%d").to_string())
}

fn compor(
    raiz: &Path,
    hoje: &str,
    abertas: Vec<Task>,
    tarefa_da_sessao: &HashMap<String, String>,
    registros: &[WorkLog],
) -> Value {
    let primeiro = |v: &Value| v["prazos"][0]["data"].as_str().unwrap_or("9999").to_string();
    let nome = |v: &Value| v["nome"].as_str().unwrap_or_default().to_lowercase();
    let (mut atencao, mut em_dia, mut sem_handoff) = (Vec::new(), Vec::new(), Vec::new());
    let mut contagem: HashMap<String, usize> = HashMap::new();
    for l in juntar(raiz, hoje, abertas) {
        let conversa = ultima(&l, registros, tarefa_da_sessao);
        let a = avaliar(&l, conversa.map(|w| w.created_at.0), hoje);
        *contagem.entry(l.pasta.area.to_lowercase()).or_default() += 1;
        let tem = l.pasta.handoff.is_some();
        let v = como_json(l, &a, conversa, hoje);
        match a.motivo {
            _ if !tem => sem_handoff.push(v),
            Some((ordem, ..)) => atencao.push((ordem, v)),
            None => em_dia.push(v),
        }
    }
    atencao.sort_by_key(|(ordem, v)| (*ordem, primeiro(v), nome(v)));
    em_dia.sort_by_key(|v| (primeiro(v), nome(v)));
    sem_handoff.sort_by_key(nome);
    let mut areas: Vec<(String, usize)> = contagem.into_iter().collect();
    areas.sort_by_key(|(a, _)| (AREAS.iter().position(|x| x == a).unwrap_or(AREAS.len()), a.clone()));
    json!({
        "hoje": hoje,
        "atencao": atencao.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
        "emDia": em_dia,
        "semHandoff": sem_handoff,
        "areas": areas.into_iter().map(|(id, n)| json!({ "id": id, "n": n })).collect::<Vec<_>>(),
    })
}

pub(crate) async fn montar(pool: &SqlitePool, raiz: PathBuf, hoje: &str) -> Result<Value, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let abertas: Vec<Task> =
        tasks::listar_tasks(pool, None, None, None).await.map_err(texto)?.into_iter().filter(|t| t.status != "done").collect();
    let tarefa_da_sessao: HashMap<String, String> = sessoes::listar(pool)
        .await
        .map_err(texto)?
        .into_iter()
        .filter_map(|s| s.task_id.map(|t| (s.claude_session_id, t)))
        .collect();
    let registros = worklog::listar(pool).await.map_err(texto)?;
    let hoje = hoje.to_string();
    tokio::task::spawn_blocking(move || compor(&raiz, &hoje, abertas, &tarefa_da_sessao, &registros))
        .await
        .map_err(|e| e.to_string())
}

pub async fn get(pool: &SqlitePool) -> Response {
    match montar(pool, icm::raiz(), &hoje_sp()).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}

pub async fn da_tarefa(pool: &SqlitePool, id: &str) -> Response {
    let mut v = match montar(pool, icm::raiz(), &hoje_sp()).await {
        Ok(v) => v,
        Err(e) => return erro400(&e),
    };
    let todas: Vec<Value> =
        ["atencao", "emDia", "semHandoff"].iter().flat_map(|k| v[*k].as_array_mut().map(std::mem::take).unwrap_or_default()).collect();
    let pasta = todas
        .into_iter()
        .find(|p| p["tarefas"].as_array().is_some_and(|t| t.iter().any(|t| t["id"] == id)));
    resposta(StatusCode::OK, &json!({ "pasta": pasta }))
}
