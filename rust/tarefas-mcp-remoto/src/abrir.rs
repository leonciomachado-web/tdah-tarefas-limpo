//! Página `/abrir?id=<tarefa>`: do celular, manda o app local abrir a sessão do Claude da tarefa.
//! Desligada por padrão (`TAREFAS_REMOTO_ABRIR=1` liga). Separada do `/mcp`, que segue só leitura:
//! nenhum token do conector vale aqui, e a sessão daqui não vale lá.
//! Do navegador só entram o id da tarefa, o código do Google e o anti-CSRF. Nunca texto nem comando.
//! Logins pendentes e sessões ficam na memória: reiniciar o servidor encerra todas.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;
use tarefas_dados::remoto;
use url::form_urlencoded;

use crate::armazem::{Armazem, Relogio, aleatorio, sha256_hex};
use crate::ferramentas::Contexto;
use crate::identidade::Identidade;
use crate::limites::{Limite, chave_ip};

/// O retorno do Google é um só. O ponto não existe em base64url: um state do conector nunca começa assim.
const PREFIXO_ESTADO: &str = "abrir.";
pub const COOKIE_LOGIN: &str = "__Host-tarefas_abrir_login";
pub const COOKIE_SESSAO: &str = "__Host-tarefas_abrir";
const RETORNO: &str = "/oauth/google/callback";
/// Endereço fixo do app Tarefas neste PC.
pub const APP_LOCAL: &str = "http://127.0.0.1:3010";

const TTL_LOGIN_S: i64 = 10 * 60;
const TTL_SESSAO_S: i64 = 12 * 60 * 60;
/// Alto, com limite por IP baixo: poucos IPs não tiram a página do ar.
const TETO_LOGINS: usize = 5_000;
/// Começos de login e retornos do Google, por IP, em 15 min.
pub const LOGINS_POR_IP: u32 = 10;
/// A mesma tarefa não abre duas vezes neste intervalo (toque duplo, recarga).
const REPETICAO_S: i64 = 60;
const TETO_SESSOES: usize = 20;
/// Aberturas por hora, somando tudo.
pub const ABERTURAS_POR_HORA: u32 = 10;
const LIMITE_CORPO: usize = 4 * 1024;
/// Menor que o prazo do pedido em `servidor.rs`.
const PRAZO_APP: Duration = Duration::from_secs(25);

struct Login {
    nonce: String,
    id: String,
    expira: i64,
    geracao: i64,
}

struct Sessao {
    csrf: String,
    expira: i64,
    geracao: i64,
}

#[derive(Default)]
struct Memoria {
    /// sha256(state) -> login pendente.
    logins: HashMap<String, Login>,
    /// sha256(cookie) -> sessão.
    sessoes: HashMap<String, Sessao>,
    /// id da tarefa -> até quando não abre de novo.
    recentes: HashMap<String, i64>,
}

struct Mostrada {
    titulo: String,
    descricao: String,
    pasta: String,
}

impl Mostrada {
    /// Prende a confirmação ao que foi lido. Tamanhos na frente: um campo não invade o outro.
    fn resumo(&self, id: &str) -> String {
        let campos = [id, &self.titulo, &self.descricao, &self.pasta];
        sha256_hex(&campos.map(|c| format!("{}:{c}", c.len())).concat())
    }
}

pub struct Abrir {
    ctx: Contexto,
    armazem: Arc<Armazem>,
    identidade: Arc<dyn Identidade>,
    email_permitido: String,
    url_publica: String,
    app_local: String,
    http: reqwest::Client,
    agora: Relogio,
    memoria: Mutex<Memoria>,
    limite_pagina: Limite,
    limite_login: Limite,
    limite_retorno: Limite,
    limite_abertura: Limite,
}

impl Abrir {
    pub fn novo(
        ctx: Contexto,
        armazem: Arc<Armazem>,
        identidade: Arc<dyn Identidade>,
        email_permitido: String,
        url_publica: String,
        app_local: String,
        agora: Relogio,
    ) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .timeout(PRAZO_APP)
            .build()
            .map_err(|_| "Falha ao preparar a conexão com o app local.")?;
        Ok(Self {
            ctx,
            armazem,
            identidade,
            email_permitido,
            url_publica,
            app_local,
            http,
            agora,
            memoria: Mutex::default(),
            limite_pagina: Limite::novo(60, Duration::from_secs(15 * 60)),
            limite_login: Limite::novo(LOGINS_POR_IP, Duration::from_secs(15 * 60)),
            limite_retorno: Limite::novo(LOGINS_POR_IP, Duration::from_secs(15 * 60)),
            limite_abertura: Limite::novo(ABERTURAS_POR_HORA, Duration::from_secs(60 * 60)),
        })
    }

    fn memoria(&self) -> MutexGuard<'_, Memoria> {
        let mut m = self.memoria.lock().unwrap_or_else(|e| e.into_inner());
        let t = (self.agora)();
        m.logins.retain(|_, l| l.expira >= t);
        m.sessoes.retain(|_, s| s.expira >= t);
        m.recentes.retain(|_, ate| *ate > t);
        m
    }

    /// Anti-CSRF da sessão válida. `revogar-tudo` muda a geração e derruba as sessões daqui também.
    async fn sessao(&self, h: &HeaderMap) -> Option<String> {
        let hash = sha256_hex(ler_cookie(h, COOKIE_SESSAO)?);
        let (csrf, geracao) = self.memoria().sessoes.get(&hash).map(|s| (s.csrf.clone(), s.geracao))?;
        (self.armazem.geracao().await.ok()? == geracao).then_some(csrf)
    }
}

/// `Err(req)` = não é desta página.
#[allow(clippy::result_large_err)]
pub(crate) async fn despachar(a: &Abrir, req: Request<Body>) -> Result<Response, Request<Body>> {
    let metodo = req.method().clone();
    let r = match req.uri().path() {
        "/abrir" if metodo == Method::GET => pagina_da_tarefa(a, req).await,
        "/abrir" if metodo == Method::POST => confirmar(a, req).await,
        "/abrir" => aviso(StatusCode::METHOD_NOT_ALLOWED, "Método não permitido."),
        RETORNO if metodo == Method::GET && estado_do_retorno(&req).starts_with(PREFIXO_ESTADO) => {
            retorno(a, req).await
        }
        _ => return Err(req),
    };
    Ok(proteger(r))
}

// ---------------------------------------------------------------- entrada

fn campo(texto: &[u8], nome: &str) -> Option<String> {
    let mut achados = form_urlencoded::parse(texto).filter(|(k, _)| k == nome).map(|(_, v)| v.into_owned());
    let primeiro = achados.next();
    if achados.next().is_some() { None } else { primeiro }
}

fn estado_do_retorno(req: &Request<Body>) -> String {
    campo(req.uri().query().unwrap_or("").as_bytes(), "state").unwrap_or_default()
}

fn id_valido(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn ler_cookie<'a>(h: &'a HeaderMap, nome: &str) -> Option<&'a str> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| k.trim() == nome)
        .map(|(_, v)| v.trim())
}

// ---------------------------------------------------------------- rotas

async fn pagina_da_tarefa(a: &Abrir, req: Request<Body>) -> Response {
    let ip = chave_ip(&req);
    if !a.limite_pagina.permite(&ip) {
        return aviso(StatusCode::TOO_MANY_REQUESTS, "Muitas tentativas. Tente mais tarde.");
    }
    let Some(id) = campo(req.uri().query().unwrap_or("").as_bytes(), "id").filter(|i| id_valido(i)) else {
        return aviso(StatusCode::BAD_REQUEST, "Endereço inválido.");
    };
    // Sem sessão, nada se diz sobre a tarefa, nem se ela existe.
    let Some(csrf) = a.sessao(req.headers()).await else {
        if !a.limite_login.permite(&ip) {
            return aviso(StatusCode::TOO_MANY_REQUESTS, "Muitas tentativas. Tente mais tarde.");
        }
        return ir_ao_google(a, id).await;
    };
    match tarefa(a, &id).await {
        Err(r) => *r,
        Ok(t) => formulario(&id, &t, &csrf),
    }
}

async fn ir_ao_google(a: &Abrir, id: String) -> Response {
    let Ok(geracao) = a.armazem.geracao().await else { return falha_interna("geracao") };
    let estado = format!("{PREFIXO_ESTADO}{}", aleatorio(32));
    let nonce = aleatorio(24);
    {
        let mut m = a.memoria();
        if m.logins.len() >= TETO_LOGINS {
            return aviso(StatusCode::SERVICE_UNAVAILABLE, "Muitos logins pendentes. Tente mais tarde.");
        }
        let expira = (a.agora)() + TTL_LOGIN_S;
        m.logins.insert(sha256_hex(&estado), Login { nonce: nonce.clone(), id, expira, geracao });
    }
    let mut r = redirecionar(StatusCode::FOUND, &a.identidade.url_de_login(&estado, &nonce));
    gravar_cookie(&mut r, COOKIE_LOGIN, &estado, TTL_LOGIN_S);
    r
}

async fn retorno(a: &Abrir, req: Request<Body>) -> Response {
    if !a.limite_retorno.permite(&chave_ip(&req)) {
        return aviso(StatusCode::TOO_MANY_REQUESTS, "Muitas tentativas. Tente mais tarde.");
    }
    let estado = estado_do_retorno(&req);
    // Outro navegador não gasta o login de quem pediu.
    let login = (ler_cookie(req.headers(), COOKIE_LOGIN) == Some(estado.as_str()))
        .then(|| a.memoria().logins.remove(&sha256_hex(&estado)))
        .flatten();
    let Some(login) = login else {
        return aviso(StatusCode::BAD_REQUEST, "Login inválido ou vencido. Toque na tarefa de novo.");
    };
    let codigo = campo(req.uri().query().unwrap_or("").as_bytes(), "code").filter(|c| !c.is_empty());
    let mut r = match codigo {
        None => aviso(StatusCode::FORBIDDEN, "Login recusado."),
        Some(c) => match a.identidade.confirmar(&c, &login.nonce).await {
            Err(_) => aviso(StatusCode::BAD_GATEWAY, "O login com o Google falhou. Toque na tarefa de novo."),
            Ok(i) if i.email_verificado && i.email.trim().eq_ignore_ascii_case(a.email_permitido.trim()) => {
                registrar("login", "aceito");
                criar_sessao(a, &login)
            }
            Ok(_) => {
                registrar("login", "recusado");
                aviso(StatusCode::FORBIDDEN, "Esta conta não tem acesso.")
            }
        },
    };
    gravar_cookie(&mut r, COOKIE_LOGIN, "", 0);
    r
}

fn criar_sessao(a: &Abrir, login: &Login) -> Response {
    let cookie = aleatorio(32);
    {
        let mut m = a.memoria();
        if m.sessoes.len() >= TETO_SESSOES
            && let Some(velha) = m.sessoes.iter().min_by_key(|(_, s)| s.expira).map(|(k, _)| k.clone())
        {
            m.sessoes.remove(&velha);
        }
        let nova = Sessao { csrf: aleatorio(32), expira: (a.agora)() + TTL_SESSAO_S, geracao: login.geracao };
        m.sessoes.insert(sha256_hex(&cookie), nova);
    }
    let mut r = redirecionar(StatusCode::SEE_OTHER, &format!("/abrir?id={}", login.id));
    gravar_cookie(&mut r, COOKIE_SESSAO, &cookie, TTL_SESSAO_S);
    r
}

async fn confirmar(a: &Abrir, req: Request<Body>) -> Response {
    let Some(csrf) = a.sessao(req.headers()).await else {
        return aviso(StatusCode::UNAUTHORIZED, "O login venceu. Toque na tarefa de novo.");
    };
    let origem = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_string);
    if origem.as_deref() != Some(a.url_publica.as_str()) {
        return aviso(StatusCode::FORBIDDEN, "Pedido recusado.");
    }
    let Ok(corpo) = axum::body::to_bytes(req.into_body(), LIMITE_CORPO).await else {
        return aviso(StatusCode::BAD_REQUEST, "Pedido inválido.");
    };
    let recebido = campo(&corpo, "csrf").unwrap_or_default();
    if !bool::from(recebido.as_bytes().ct_eq(csrf.as_bytes())) {
        return aviso(StatusCode::FORBIDDEN, "Pedido recusado.");
    }
    let Some(id) = campo(&corpo, "id").filter(|i| id_valido(i)) else {
        return aviso(StatusCode::BAD_REQUEST, "Pedido inválido.");
    };
    let mostrada = match tarefa(a, &id).await {
        Ok(t) => t,
        Err(r) => return *r,
    };
    // Resta só o instante até o app reler a tarefa no banco local.
    if campo(&corpo, "resumo").as_deref() != Some(mostrada.resumo(&id).as_str()) {
        return aviso(StatusCode::CONFLICT, "A tarefa mudou depois que você abriu esta página. Toque nela de novo.");
    }
    // Marcada antes de abrir, sob a mesma trava: dois toques juntos não passam os dois.
    let ate = (a.agora)() + REPETICAO_S;
    let repetida = {
        let mut m = a.memoria();
        let ja = m.recentes.contains_key(&id);
        if !ja {
            m.recentes.insert(id.clone(), ate);
        }
        ja
    };
    if repetida {
        return aviso(
            StatusCode::CONFLICT,
            "Esta tarefa acabou de ser pedida. Veja a lista de sessões do Claude ou espere 1 minuto.",
        );
    }
    if !a.limite_abertura.permite("todas") {
        registrar(&id, "limite");
        return aviso(StatusCode::TOO_MANY_REQUESTS, "Limite de aberturas por hora atingido.");
    }
    // Antes da chamada: se o celular cortar a conexão, o pedido já está no log.
    registrar(&id, "pedida");
    match mandar_abrir(a, &id).await {
        Ok(()) => {
            registrar(&id, "aberta");
            pagina(
                StatusCode::OK,
                &format!(
                    "<h1>Sessão aberta no computador</h1><p>Procure na lista de sessões do app do Claude:</p>\
                     <p class=t>{}</p><p>Ela pode levar alguns segundos para aparecer.</p>",
                    escapar(&mostrada.titulo)
                ),
            )
        }
        Err(msg) => {
            registrar(&id, "falhou");
            aviso(StatusCode::BAD_GATEWAY, msg)
        }
    }
}

/// O que a confirmação mostra da tarefa que pode ser aberta. Workspace vetado responde igual a inexistente.
async fn tarefa(a: &Abrir, id: &str) -> Result<Mostrada, Box<Response>> {
    let recusa = |s, m| Err(Box::new(aviso(s, m)));
    match remoto::ver_tarefa(&a.ctx.pool, id, &a.ctx.permitidos).await {
        Err(_) => Err(Box::new(falha_interna("tarefa"))),
        Ok(None) => recusa(StatusCode::NOT_FOUND, "Tarefa não encontrada."),
        Ok(Some(t)) if t.status == "done" => recusa(StatusCode::CONFLICT, "Esta tarefa já foi concluída."),
        Ok(Some(t)) if t.source_path.as_deref().is_none_or(|p| p.trim().is_empty()) => {
            recusa(StatusCode::CONFLICT, "Esta tarefa não tem pasta associada. Abra pelo computador.")
        }
        Ok(Some(t)) => Ok(Mostrada {
            titulo: t.title,
            descricao: t.description.unwrap_or_default(),
            pasta: t.source_path.unwrap_or_default(),
        }),
    }
}

/// A mesma rota do botão do app. O texto do erro local não vai ao navegador: pode trazer caminho.
async fn mandar_abrir(a: &Abrir, id: &str) -> Result<(), &'static str> {
    let r = a
        .http
        .post(format!("{}/api/abrir-claude", a.app_local))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, &a.app_local)
        .body(json!({"taskId": id}).to_string())
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "O app demorou a responder. Veja a lista de sessões antes de tentar de novo."
            } else {
                "O app Tarefas não respondeu no computador."
            }
        })?;
    let certo = r.status().is_success();
    let corpo: Value = r.text().await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    if certo && corpo["ok"] == true { Ok(()) } else { Err("O computador recusou a abertura. Abra pelo app Tarefas.") }
}

/// Uma linha por login e por abertura. Título, pasta, e-mail e código ficam de fora.
fn registrar(alvo: &str, desfecho: &str) {
    println!("{} abrir {alvo} {desfecho}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
}

// ---------------------------------------------------------------- respostas

fn escapar(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

const ESTILO: &str = "body{margin:0;background:#003a54;color:#fff;font:17px/1.5 system-ui,sans-serif}\
main{max-width:32rem;margin:0 auto;padding:32px 20px}h1{font-size:22px;line-height:1.3}h2{font-size:17px;margin:28px 0 8px}\
.d{white-space:pre-wrap;font-size:15px}\
.t{background:#012a3e;border-radius:16px;padding:16px;overflow-wrap:anywhere}\
button{width:100%;min-height:52px;border:0;border-radius:26px;background:#fed48c;color:#003a54;font:600 17px system-ui,sans-serif}";

fn pagina(status: StatusCode, miolo: &str) -> Response {
    let html = format!(
        "<!DOCTYPE html><html lang=pt-BR><head><meta charset=utf-8><meta name=viewport content=\"width=device-width\">\
         <title>Tarefas</title><style>{ESTILO}</style></head><body><main>{miolo}</main></body></html>"
    );
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

fn aviso(status: StatusCode, texto: &str) -> Response {
    pagina(status, &format!("<h1>{}</h1>", escapar(texto)))
}

fn falha_interna(onde: &str) -> Response {
    eprintln!("erro abrir: banco ({onde})");
    aviso(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno.")
}

/// A descrição inteira aparece: ela entra no pedido inicial da sessão, e o dono precisa ver antes.
fn formulario(id: &str, t: &Mostrada, csrf: &str) -> Response {
    let descricao = if t.descricao.trim().is_empty() { "(sem descrição)" } else { &t.descricao };
    pagina(
        StatusCode::OK,
        &format!(
            "<h1>Abrir esta tarefa no computador?</h1><p class=t>{}</p><form method=post action=/abrir>\
             <input type=hidden name=id value=\"{}\"><input type=hidden name=csrf value=\"{}\">\
             <input type=hidden name=resumo value=\"{}\">\
             <button>Abrir no computador</button></form>\
             <h2>O Claude vai receber este texto</h2><p class=\"t d\">{}</p><h2>Pasta</h2><p class=t>{}</p>",
            escapar(&t.titulo),
            escapar(id),
            escapar(csrf),
            t.resumo(id),
            escapar(descricao),
            escapar(&t.pasta)
        ),
    )
}

fn redirecionar(status: StatusCode, destino: &str) -> Response {
    match HeaderValue::from_str(destino) {
        Ok(v) => (status, [(header::LOCATION, v)]).into_response(),
        Err(_) => aviso(StatusCode::INTERNAL_SERVER_ERROR, "Erro interno."),
    }
}

fn gravar_cookie(r: &mut Response, nome: &str, valor: &str, idade_s: i64) {
    let c = format!("{nome}={valor}; Max-Age={idade_s}; Path=/; HttpOnly; Secure; SameSite=Lax");
    if let Ok(v) = HeaderValue::from_str(&c) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}

fn proteger(mut r: Response) -> Response {
    for (nome, valor) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // Com `no-referrer` o navegador mandaria `Origin: null` no POST.
        (header::REFERRER_POLICY, "same-origin"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'",
        ),
    ] {
        r.headers_mut().insert(nome, HeaderValue::from_static(valor));
    }
    r
}
