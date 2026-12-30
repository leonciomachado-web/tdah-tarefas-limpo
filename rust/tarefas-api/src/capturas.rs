//! A caixa de entrada (`/api/capturas`). Só existe em Rust.
//!
//! `POST { texto, origem?, separar? }` guarda; `GET` lista o que está pendente, com uma sugestão
//! calculada aqui, sem IA; `PATCH /{id}` recebe `{ estado }` ou `{ tarefa }`.

use axum::body::Body;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tarefas_dados::avisos::{self, TENTATIVAS_DA_CAIXA};
use tarefas_dados::capturas::{self, Captura, ORIGENS};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, tasks};
use tokio::sync::Mutex;
use unicode_normalization::UnicodeNormalization;

use crate::escrita::{erro400, ler_json};
use crate::sanitizar::limpar_texto;
use crate::tasks_get::hoje_sp;
use crate::tasks_post::{self, WORKSPACES};
use crate::{foco, json as resposta};

const MAX_TEXTO: usize = 2000;
const MAX_LINHAS: usize = 50;
const MAX_TITULO: usize = 120;
const DIAS_DE_PRAZO: u64 = 7;

/// Um pedido por vez mexe no estado de uma captura: clique duplo não cria duas tarefas.
static TRAVA: Mutex<()> = Mutex::const_new(());

fn sem_acento(s: &str) -> String {
    s.to_lowercase().nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect()
}

/// Corta entre palavras.
fn cortar(s: &str, maximo: usize) -> &str {
    let Some((fim, seguinte)) = s.char_indices().nth(maximo) else { return s };
    if seguinte.is_whitespace() {
        return s[..fim].trim_end();
    }
    s[..fim].rfind(char::is_whitespace).map_or(&s[..fim], |i| s[..i].trim_end())
}

fn minutos(s: &str) -> Option<i64> {
    let (n, unidade) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: i64 = n.parse().ok().filter(|n| (1..=99_999).contains(n))?;
    match unidade {
        "m" | "min" => Some(n),
        "h" => Some(n * 60),
        _ => None,
    }
}

fn palavras(texto: &str) -> std::collections::HashSet<String> {
    sem_acento(texto).split(|c: char| !c.is_alphanumeric()).filter(|p| p.chars().count() >= 4).map(String::from).collect()
}

/// Parecida = duas palavras em comum (ou a única que uma delas tem).
fn area_parecida(texto: &str, usadas: &[(String, String)]) -> Option<String> {
    let eu = palavras(texto);
    usadas.iter().find_map(|(outro, area)| {
        let outra = palavras(outro);
        let comuns = eu.intersection(&outra).count();
        (comuns >= 2 || (comuns == 1 && eu.len().min(outra.len()) == 1)).then(|| area.clone())
    })
}

/// `simples`: texto de e-mail, em que `#área` e `~30m` são só texto.
fn sugestao(texto: &str, usadas: &[(String, String)], hoje: &str, simples: bool) -> Value {
    let mut area = None;
    let mut duracao = None;
    let mut sobra = Vec::new();
    for palavra in texto.lines().next().unwrap_or_default().split_whitespace() {
        if simples {
            sobra.push(palavra);
        } else if area.is_none()
            && let Some(a) = palavra.strip_prefix('#').map(sem_acento).filter(|a| WORKSPACES.contains(&a.as_str()))
        {
            area = Some(a);
        } else if duracao.is_none()
            && let Some(m) = palavra.strip_prefix('~').and_then(minutos)
        {
            duracao = Some(m);
        } else {
            sobra.push(palavra);
        }
    }
    let prazo = chrono::NaiveDate::parse_from_str(hoje, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_add_days(chrono::Days::new(DIAS_DE_PRAZO)))
        .map(|d| d.format("%Y-%m-%d").to_string());
    json!({
        "titulo": cortar(&sobra.join(" "), MAX_TITULO),
        "area": area.or_else(|| area_parecida(texto, usadas)),
        "dia": Value::Null,
        "prazo": prazo,
        "minutos": duracao,
    })
}

#[derive(Serialize)]
struct ComSugestao {
    #[serde(flatten)]
    captura: Captura,
    sugestao: Value,
}

pub(crate) async fn montar(pool: &SqlitePool, hoje: &str) -> Result<Value, String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let pendentes = capturas::pendentes(pool).await.map_err(texto)?;
    let usadas = capturas::areas_usadas(pool).await.map_err(texto)?;
    let lista: Vec<ComSugestao> = pendentes
        .into_iter()
        .map(|c| ComSugestao { sugestao: sugestao(&c.texto, &usadas, hoje, c.origem == "email"), captura: c })
        .collect();
    Ok(json!({ "total": lista.len(), "capturas": lista }))
}

pub async fn get(pool: &SqlitePool) -> Response {
    match montar(pool, &hoje_sp()).await {
        Ok(v) => resposta(StatusCode::OK, &v),
        Err(e) => erro400(&e),
    }
}

const ROTINA: &str = "Claude-Rotina-TarefasOrganizarCaixa";

/// "Organizar agora": dispara a rotina do Agendador, que roda o Claude só com 4 ferramentas do app. O texto das
/// anotações pode ser de outra pessoa (e-mail, celular), por isso nunca abre uma conversa com acesso a tudo.
pub(crate) async fn organizar(pool: &SqlitePool) -> Response {
    match capturas::pendentes(pool).await {
        Ok(v) if v.iter().any(|c| c.estado == "claude") => {}
        Ok(_) => return erro400("No note is marked for Claude to organize."),
        Err(e) => return erro400(&e.to_string()),
    }
    // Pedido da pessoa: as tentativas automáticas já gastas não contam.
    if let Err(e) = avisos::limpar(pool, TENTATIVAS_DA_CAIXA).await {
        return erro400(&e.to_string());
    }
    let disparou = tokio::task::spawn_blocking(|| {
        let mut c = std::process::Command::new(r"C:\Windows\System32\schtasks.exe");
        c.args(["/run", "/tn", ROTINA]);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        c.output().is_ok_and(|s| s.status.success())
    })
    .await
    .unwrap_or(false);
    if disparou {
        resposta(StatusCode::OK, &json!({ "organizando": true }))
    } else {
        erro400("The routine that organizes the inbox is not turned on on this computer.")
    }
}

/// Tira o marcador de lista do começo da linha ("- ", "* ", "1. ", "[ ] ").
fn sem_marcador(linha: &str) -> &str {
    let mut s = linha.trim();
    loop {
        let numero = s.find(|c: char| !c.is_ascii_digit()).filter(|n| (1..=3).contains(n));
        let resto = ["- ", "* ", "[ ] "]
            .iter()
            .find_map(|m| s.strip_prefix(m))
            .or_else(|| numero.and_then(|n| s[n..].strip_prefix(". ")));
        match resto {
            Some(r) => s = r.trim_start(),
            None => break,
        }
    }
    if matches!(s, "-" | "*" | "[ ]") { "" } else { s }
}

pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let Some(Value::Object(corpo)) = ler_json(req).await else { return erro400("the body must be a JSON object") };
    let Some(Value::String(texto)) = corpo.get("texto") else { return erro400("Write something to save.") };
    let origem = corpo.get("origem").and_then(Value::as_str).unwrap_or("tela");
    if !ORIGENS.contains(&origem) {
        return erro400(&format!("origem must be one of: {}", ORIGENS.join(", ")));
    }
    let texto = limpar_texto(texto);
    let partes: Vec<&str> = if corpo.get("separar") == Some(&Value::Bool(true)) {
        texto.lines().map(sem_marcador).filter(|l| !l.is_empty()).collect()
    } else {
        Some(texto.as_str()).filter(|t| !t.is_empty()).into_iter().collect()
    };
    if partes.is_empty() {
        return erro400("Write something to save.");
    }
    if partes.len() > MAX_LINHAS {
        return erro400("That is more than 50 lines. Save it in parts.");
    }
    if partes.iter().any(|p| p.chars().count() > MAX_TEXTO) {
        return erro400("Each note can have up to 2,000 characters. Save it in parts.");
    }
    let agora = Ms::agora();
    let mut criadas = Vec::new();
    for (i, parte) in partes.into_iter().enumerate() {
        // Um milissegundo entre as linhas guarda a ordem em que foram escritas.
        match capturas::criar(pool, parte, origem, None, Ms(agora.0 + i as i64)).await {
            Ok(c) => criadas.extend(c),
            Err(e) => return erro400(&e.to_string()),
        }
    }
    resposta(StatusCode::CREATED, &json!({ "capturas": criadas }))
}

pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let Some(Value::Object(mut corpo)) = ler_json(req).await else { return erro400("the body must be a JSON object") };
    let _vez = TRAVA.lock().await;
    let atual = match capturas::buscar(pool, id).await {
        Ok(Some(c)) => c,
        Ok(None) => return erro400("Note not found."),
        Err(e) => return erro400(&e.to_string()),
    };
    match (corpo.remove("estado"), corpo.remove("tarefa")) {
        (Some(Value::String(estado)), None) => mudar_estado(pool, atual, &estado).await,
        (None, Some(Value::Object(tarefa))) => virar_tarefa(pool, atual, tarefa).await,
        _ => erro400("Send estado or tarefa."),
    }
}

/// Sair de `tarefa` é o Desfazer: a anotação volta e a tarefa criada é encerrada como desistida.
async fn mudar_estado(pool: &SqlitePool, atual: Captura, estado: &str) -> Response {
    if !["aberta", "claude", "descartada"].contains(&estado) {
        return erro400("estado must be one of: aberta, claude, descartada");
    }
    let pronto = |c: &Captura| resposta(StatusCode::OK, &json!({ "captura": c, "antes": atual.estado }));
    if atual.estado == estado {
        return pronto(&atual);
    }
    if atual.estado == "tarefa" {
        if estado != "aberta" {
            return erro400("This note already became a task.");
        }
        if let Some(task_id) = atual.task_id.as_deref() {
            match tasks::buscar_task(pool, task_id).await {
                Ok(Some(t)) if t.status != "done" => {
                    if let Err(r) = crate::dia::desistir(pool, &t).await {
                        return r;
                    }
                }
                Ok(_) => {}
                Err(e) => return erro400(&e.to_string()),
            }
        }
    }
    match capturas::mudar(pool, &atual.id, estado, None, Ms::agora()).await {
        Ok(c) => pronto(&c),
        Err(e) => erro400(&e.to_string()),
    }
}

async fn virar_tarefa(pool: &SqlitePool, atual: Captura, mut tarefa: Map<String, Value>) -> Response {
    if !matches!(atual.estado.as_str(), "aberta" | "claude") {
        return erro400("This note was already handled. No new task was created.");
    }
    // O foco é conferido antes de criar, para um erro nele não deixar a tarefa pela metade.
    let extra = match tarefa.remove("foco") {
        None | Some(Value::Null) => None,
        Some(Value::Object(f)) => {
            if let Err(e) = foco::ler(&f) {
                return erro400(&e);
            }
            Some(f)
        }
        Some(_) => return erro400("foco must be an object"),
    };
    // Texto de fora não liga o alarme de prazo fatal, e a origem fica no histórico: é por ela que
    // `abrir-claude` trata o texto como dado e abre em modo de plano.
    let de_fora = capturas::de_fora(&atual.origem);
    if de_fora && let Some(d) = tarefa.get("description").and_then(Value::as_str).map(|d| foco::marcar_fatal(Some(d), false)) {
        tarefa.insert("description".into(), d.into());
    }
    let task = match tasks_post::criar(pool, &Value::Object(tarefa), if de_fora { "sugestao" } else { "ui" }).await {
        Ok(t) => t,
        Err(r) => return r,
    };
    let captura = match capturas::mudar(pool, &atual.id, "tarefa", Some(&task.id), Ms::agora()).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("tarefas-api: captura {} não marcada: {e}", atual.id);
            let error = format!(
                "The task \"{}\" was created, but the note is still in the inbox. Don't create it again: discard the note.",
                task.title
            );
            return resposta(StatusCode::BAD_REQUEST, &json!({ "error": error, "task": task }));
        }
    };
    let mut r = json!({ "captura": captura, "task": task });
    if let Some(f) = extra {
        let req = Request::new(Body::from(Value::Object(f).to_string()));
        if !foco::patch(pool, &task.id, req).await.status().is_success() {
            r["aviso"] =
                json!("The task was created, but the first step and the type of date were not saved. Fill them in its details.");
        }
    }
    resposta(StatusCode::OK, &r)
}
