//! `mcp-remoto/oauth/provedor.ts` e `montar.ts`, mais o que o SDK fazia: metadados, `/authorize`,
//! retorno do Google, `/token` e `/revoke`. Um cliente pré-cadastrado, sem `/register`.
//! Nada aqui registra token, código, segredo ou query em log.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use url::{Url, form_urlencoded};

use crate::abrir::Abrir;
use crate::armazem::{Armazem, PedidoClaude, Recusa, Tokens, aleatorio};
use crate::config::ConfigAuth;
use crate::ferramentas::Contexto;
use crate::http::{Estado, FuturoBool, VerificadorToken, json_resp, rotas_com_oauth};
use crate::identidade::Identidade;
use crate::limites::{Limite, chave_ip};

pub const ESCOPOS_SUPORTADOS: [&str; 1] = ["offline_access"];
/// O state da ida ao Google fica preso ao navegador que pediu.
pub const COOKIE_ESTADO: &str = "__Host-tarefas_oauth_state";
const NOME_RECURSO: &str = "Tarefas do usuário (leitura)";

/// O `state` do cliente é guardado e devolvido no redirect. O TS não limita.
const LIMITE_STATE: usize = 1024;
/// SHA-256 em base64url sem preenchimento (RFC 7636, S256).
const TAMANHO_CHALLENGE: usize = 43;
const LIMITE_CORPO_TOKEN: usize = 16 * 1024;
const LIMITE_CORPO_AUTHORIZE: usize = 100 * 1024;
const JANELA: Duration = Duration::from_secs(15 * 60);
const FORMULARIO: &str = "application/x-www-form-urlencoded";

/// Verificador real do `/mcp`: token de acesso emitido por este servidor, válido e não revogado.
pub struct VerificadorArmazem(pub Arc<Armazem>);

impl VerificadorToken for VerificadorArmazem {
    fn verificar<'a>(&'a self, token: &'a str) -> FuturoBool<'a> {
        // Erro de banco recusa.
        Box::pin(async move { matches!(self.0.ler_acesso(token).await, Ok(Some(_))) })
    }
}

pub struct OAuth {
    armazem: Arc<Armazem>,
    identidade: Arc<dyn Identidade>,
    url_publica: String,
    url_recurso: String,
    redirect_uris: Vec<String>,
    email_permitido: String,
    limite_authorize: Limite,
    limite_token: Limite,
    limite_revoke: Limite,
    limite_retorno: Limite,
}

impl OAuth {
    pub fn novo(auth: &ConfigAuth, armazem: Arc<Armazem>, identidade: Arc<dyn Identidade>) -> Self {
        Self {
            armazem,
            identidade,
            url_publica: auth.url_publica.clone(),
            url_recurso: auth.url_recurso.clone(),
            redirect_uris: auth.redirect_uris_claude.clone(),
            email_permitido: auth.email_permitido.clone(),
            limite_authorize: Limite::novo(100, JANELA),
            limite_token: Limite::novo(50, JANELA),
            limite_revoke: Limite::novo(50, JANELA),
            limite_retorno: Limite::novo(30, JANELA),
        }
    }
}

/// Sem a página de abrir sessão.
pub fn montar(
    ctx: Contexto,
    hosts: Vec<String>,
    auth: &ConfigAuth,
    armazem: Arc<Armazem>,
    identidade: Arc<dyn Identidade>,
) -> Router {
    montar_com_abrir(ctx, hosts, auth, armazem, identidade, None)
}

/// Router completo e autenticado. Sirva com `into_make_service_with_connect_info::<SocketAddr>()`:
/// sem o endereço do par, o limite por IP vira um balde único.
pub fn montar_com_abrir(
    ctx: Contexto,
    mut hosts: Vec<String>,
    auth: &ConfigAuth,
    armazem: Arc<Armazem>,
    identidade: Arc<dyn Identidade>,
    abrir: Option<Arc<Abrir>>,
) -> Router {
    if !hosts.contains(&auth.host_publico) {
        hosts.push(auth.host_publico.clone());
    }
    let estado = Arc::new(Estado {
        ctx,
        hosts,
        url_publica: auth.url_publica.clone(),
        verificador: Arc::new(VerificadorArmazem(armazem.clone())),
    });
    rotas_com_oauth(estado, Arc::new(OAuth::novo(auth, armazem, identidade)), abrir)
}

// ---------------------------------------------------------------- respostas

fn cabecalho(r: &mut Response, nome: header::HeaderName, valor: &'static str) {
    r.headers_mut().insert(nome, HeaderValue::from_static(valor));
}

fn sem_cache(mut r: Response) -> Response {
    cabecalho(&mut r, header::CACHE_CONTROL, "no-store");
    r
}

fn cors(mut r: Response) -> Response {
    cabecalho(&mut r, header::ACCESS_CONTROL_ALLOW_ORIGIN, "*");
    r
}

fn preflight(pedido: &HeaderMap) -> Response {
    let mut r = cors(StatusCode::NO_CONTENT.into_response());
    cabecalho(&mut r, header::ACCESS_CONTROL_ALLOW_METHODS, "GET,HEAD,PUT,PATCH,POST,DELETE");
    cabecalho(&mut r, header::VARY, "Access-Control-Request-Headers");
    if let Some(v) = pedido.get(header::ACCESS_CONTROL_REQUEST_HEADERS) {
        r.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_HEADERS, v.clone());
    }
    r
}

fn erro(status: StatusCode, codigo: &str, descricao: &str) -> Response {
    sem_cache(json_resp(status, json!({"error": codigo, "error_description": descricao})))
}

fn pedido_invalido(descricao: &str) -> Response {
    erro(StatusCode::BAD_REQUEST, "invalid_request", descricao)
}

fn erro_interno() -> Response {
    erro(StatusCode::INTERNAL_SERVER_ERROR, "server_error", "Internal Server Error")
}

/// Só o lugar da falha: a mensagem do banco não vai para o log nem para o cliente.
fn falha_do_banco(onde: &str) -> Response {
    eprintln!("erro oauth: banco ({onde})");
    erro_interno()
}

fn metodo_nao_permitido(metodo: &Method, permitidos: &'static str) -> Response {
    let mut r = erro(
        StatusCode::METHOD_NOT_ALLOWED,
        "method_not_allowed",
        &format!("The method {metodo} is not allowed for this endpoint"),
    );
    cabecalho(&mut r, header::ALLOW, permitidos);
    r
}

fn redirecionar(destino: &str) -> Response {
    let Ok(v) = HeaderValue::from_str(destino) else { return erro_interno() };
    let mut r = sem_cache(StatusCode::FOUND.into_response());
    r.headers_mut().insert(header::LOCATION, v);
    r
}

/// Redireciona com parâmetros acrescentados (valores vazios ou ausentes ficam de fora).
fn redirecionar_com(redirect_uri: &str, pares: &[(&str, Option<&str>)]) -> Response {
    let Ok(mut u) = Url::parse(redirect_uri) else { return erro_interno() };
    {
        let mut q = u.query_pairs_mut();
        for (k, v) in pares {
            if let Some(v) = v.filter(|v| !v.is_empty()) {
                q.append_pair(k, v);
            }
        }
    }
    redirecionar(u.as_str())
}

// ---------------------------------------------------------------- entrada

type Pares = Vec<(String, String)>;

fn pares(texto: &[u8]) -> Pares {
    form_urlencoded::parse(texto).into_owned().collect()
}

/// `Err` se o campo aparece mais de uma vez.
fn campo<'a>(p: &'a Pares, nome: &str) -> Result<Option<&'a str>, ()> {
    let mut achados = p.iter().filter(|(k, _)| k == nome).map(|(_, v)| v.as_str());
    let primeiro = achados.next();
    if achados.next().is_some() { Err(()) } else { Ok(primeiro) }
}

fn obrigatorio<'a>(p: &'a Pares, nome: &str) -> Result<&'a str, ()> {
    campo(p, nome)?.ok_or(())
}

/// Campo opcional que, se vier, precisa ser URL. Devolve a forma normalizada (`new URL(x).href`).
fn campo_url(p: &Pares, nome: &str) -> Result<Option<String>, ()> {
    match campo(p, nome)? {
        None => Ok(None),
        Some(v) => Url::parse(v).map(|u| Some(u.as_str().to_string())).map_err(|_| ()),
    }
}

fn tipo_do_corpo(h: &HeaderMap) -> String {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

// ---------------------------------------------------------------- despacho

/// `Err(req)` = não é rota do OAuth.
#[allow(clippy::result_large_err)] // o `Err` devolve o próprio pedido ao `/mcp`
pub(crate) async fn despachar(o: &OAuth, req: Request<Body>) -> Result<Response, Request<Body>> {
    // Como no Express: sem diferença de maiúsculas e com uma barra final opcional.
    let caminho = req.uri().path().to_ascii_lowercase();
    let caminho = caminho.strip_suffix('/').unwrap_or(&caminho);
    Ok(match caminho {
        "/.well-known/oauth-authorization-server" => metadados(&req, metadados_do_emissor(o)),
        "/.well-known/oauth-protected-resource/mcp" => metadados(&req, metadados_do_recurso(o)),
        "/authorize" => authorize(o, req).await,
        "/token" => rota_de_cliente(o, req, Rota::Token).await,
        "/revoke" => rota_de_cliente(o, req, Rota::Revoke).await,
        "/oauth/google/callback" if req.method() == Method::GET => retorno_do_google(o, req).await,
        _ => return Err(req),
    })
}

fn emissor(o: &OAuth) -> String {
    format!("{}/", o.url_publica)
}

fn metadados_do_emissor(o: &OAuth) -> Value {
    let base = &o.url_publica;
    json!({
        "issuer": emissor(o),
        "authorization_endpoint": format!("{base}/authorize"),
        "response_types_supported": ["code"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint": format!("{base}/token"),
        "token_endpoint_auth_methods_supported": ["client_secret_post", "none"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "scopes_supported": ESCOPOS_SUPORTADOS,
        "revocation_endpoint": format!("{base}/revoke"),
        "revocation_endpoint_auth_methods_supported": ["client_secret_post"]
    })
}

fn metadados_do_recurso(o: &OAuth) -> Value {
    json!({
        "resource": o.url_recurso,
        "authorization_servers": [emissor(o)],
        "scopes_supported": ESCOPOS_SUPORTADOS,
        "resource_name": NOME_RECURSO
    })
}

fn metadados(req: &Request<Body>, corpo: Value) -> Response {
    match *req.method() {
        Method::GET => cors(json_resp(StatusCode::OK, corpo)),
        Method::OPTIONS => preflight(req.headers()),
        _ => cors(metodo_nao_permitido(req.method(), "GET, OPTIONS")),
    }
}

// ---------------------------------------------------------------- /authorize

async fn authorize(o: &OAuth, req: Request<Body>) -> Response {
    let metodo = req.method().clone();
    if metodo != Method::GET && metodo != Method::POST {
        return metodo_nao_permitido(&metodo, "GET, POST");
    }
    if !o.limite_authorize.permite(&chave_ip(&req)) {
        return erro(
            StatusCode::TOO_MANY_REQUESTS,
            "too_many_requests",
            "You have exceeded the rate limit for authorization requests",
        );
    }
    let p = if metodo == Method::GET {
        pares(req.uri().query().unwrap_or("").as_bytes())
    } else if tipo_do_corpo(req.headers()) == FORMULARIO {
        let Ok(b) = axum::body::to_bytes(req.into_body(), LIMITE_CORPO_AUTHORIZE).await else {
            return pedido_invalido("Corpo inválido.");
        };
        pares(&b)
    } else {
        return pedido_invalido("Content-Type deve ser application/x-www-form-urlencoded.");
    };

    // Fase 1: cliente e redirect_uri. Erro aqui NUNCA redireciona.
    let (Ok(client_id), Ok(redirect_pedido)) = (obrigatorio(&p, "client_id"), campo(&p, "redirect_uri")) else {
        return pedido_invalido("client_id ou redirect_uri inválido");
    };
    match o.armazem.id_do_cliente().await {
        Ok(Some(id)) if id == client_id => {}
        Ok(_) => return erro(StatusCode::BAD_REQUEST, "invalid_client", "Invalid client_id"),
        Err(_) => return falha_do_banco("authorize"),
    }
    let redirect_uri = match redirect_pedido {
        Some(u) if o.redirect_uris.iter().any(|r| r == u) => u.to_string(),
        Some(_) => return pedido_invalido("Unregistered redirect_uri"),
        None if o.redirect_uris.len() == 1 => o.redirect_uris[0].clone(),
        None => return pedido_invalido("redirect_uri must be specified when client has multiple registered URIs"),
    };

    // Fase 2: daqui em diante o erro volta ao redirect_uri.
    let lidos = (|| {
        if obrigatorio(&p, "response_type")? != "code" || obrigatorio(&p, "code_challenge_method")? != "S256" {
            return Err(());
        }
        let challenge = obrigatorio(&p, "code_challenge")?;
        let state = campo(&p, "state")?;
        if !challenge_valido(challenge) || state.is_some_and(|s| s.len() > LIMITE_STATE) {
            return Err(());
        }
        Ok((challenge, campo(&p, "scope")?, state, campo_url(&p, "resource")?))
    })();
    let erro_no_redirect = |codigo: &str, descricao: &str, state: Option<&str>| {
        redirecionar_com(
            &redirect_uri,
            &[("error", Some(codigo)), ("error_description", Some(descricao)), ("state", state)],
        )
    };
    // Como no SDK: se os parâmetros não passam na validação, o state não volta.
    let Ok((code_challenge, scope, state, resource)) = lidos else {
        return erro_no_redirect("invalid_request", "Parâmetros de autorização inválidos.", None);
    };
    if resource.as_deref().is_some_and(|r| r != o.url_recurso) {
        return erro_no_redirect("invalid_target", "resource não confere com este servidor", state);
    }

    let estado = aleatorio(32);
    let nonce = aleatorio(24);
    let pedido = PedidoClaude {
        client_id: client_id.to_string(),
        redirect_uri: redirect_uri.clone(),
        code_challenge: code_challenge.to_string(),
        state_claude: state.map(str::to_string),
        resource,
        // Cada escopo entra uma vez, por mais que venha repetido.
        scopes: ESCOPOS_SUPORTADOS
            .iter()
            .filter(|s| scope.unwrap_or("").split(' ').any(|x| x == **s))
            .map(|s| s.to_string())
            .collect(),
    };
    match o.armazem.guardar_estado_google(&estado, &nonce, &pedido).await {
        Ok(true) => {}
        Ok(false) => {
            return erro_no_redirect("temporarily_unavailable", "Muitos logins pendentes. Tente mais tarde.", state);
        }
        Err(_) => {
            eprintln!("erro oauth: banco (authorize)");
            return erro_no_redirect("server_error", "Internal Server Error", state);
        }
    }
    let mut r = redirecionar(&o.identidade.url_de_login(&estado, &nonce));
    gravar_cookie(&mut r, &estado, 600);
    r
}

fn challenge_valido(c: &str) -> bool {
    c.len() == TAMANHO_CHALLENGE && c.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn gravar_cookie(r: &mut Response, valor: &str, idade_s: u32) {
    let c = format!("{COOKIE_ESTADO}={valor}; Max-Age={idade_s}; Path=/; HttpOnly; Secure; SameSite=Lax");
    if let Ok(v) = HeaderValue::from_str(&c) {
        r.headers_mut().append(header::SET_COOKIE, v);
    }
}

// ---------------------------------------------------------------- retorno do Google

fn ler_cookie<'a>(h: &'a HeaderMap, nome: &str) -> Option<&'a str> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|parte| parte.split_once('='))
        .find(|(k, _)| k.trim() == nome)
        .map(|(_, v)| v.trim())
}

async fn retorno_do_google(o: &OAuth, req: Request<Body>) -> Response {
    if !o.limite_retorno.permite(&chave_ip(&req)) {
        return erro(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", "Muitas tentativas. Tente mais tarde.");
    }
    let p = pares(req.uri().query().unwrap_or("").as_bytes());
    let estado = campo(&p, "state").ok().flatten().unwrap_or("");
    let codigo_google = campo(&p, "code").ok().flatten().unwrap_or("");
    // O cookie é conferido ANTES de consumir: tentativa de outro navegador não gasta o state.
    let do_mesmo_navegador = !estado.is_empty() && ler_cookie(req.headers(), COOKIE_ESTADO) == Some(estado);
    let salvo = if do_mesmo_navegador {
        match o.armazem.consumir_estado_google(estado).await {
            Ok(s) => s,
            Err(_) => return falha_do_banco("retorno"),
        }
    } else {
        None
    };
    let Some((nonce, pedido, geracao)) = salvo else {
        return sem_cache(
            (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                "Pedido inválido ou expirado. Volte ao Claude e tente de novo.",
            )
                .into_response(),
        );
    };
    let recusou = p.iter().any(|(k, _)| k == "error") || codigo_google.is_empty();
    let mut r = concluir_retorno(o, &pedido, (!recusou).then_some(codigo_google), &nonce, geracao).await;
    cabecalho(&mut r, header::REFERRER_POLICY, "no-referrer");
    gravar_cookie(&mut r, "", 0);
    r
}

/// Só emite código se o e-mail for verificado E igual ao permitido (comparação exata, só ignora caixa).
async fn concluir_retorno(
    o: &OAuth,
    pedido: &PedidoClaude,
    codigo_google: Option<&str>,
    nonce: &str,
    geracao: i64,
) -> Response {
    let state = pedido.state_claude.as_deref();
    let voltar_erro = |e: &str| redirecionar_com(&pedido.redirect_uri, &[("error", Some(e)), ("state", state)]);
    let Some(codigo_google) = codigo_google else { return voltar_erro("access_denied") };
    match o.identidade.confirmar(codigo_google, nonce).await {
        Err(_) => return voltar_erro("server_error"),
        Ok(id) => {
            if !id.email_verificado || !id.email.trim().eq_ignore_ascii_case(o.email_permitido.trim()) {
                return voltar_erro("access_denied");
            }
        }
    }
    match o.armazem.emitir_codigo(pedido, geracao).await {
        Ok(Some(codigo)) => redirecionar_com(&pedido.redirect_uri, &[("code", Some(&codigo)), ("state", state)]),
        // Revogaram tudo no meio deste login.
        Ok(None) => voltar_erro("access_denied"),
        Err(_) => falha_do_banco("retorno"),
    }
}

// ---------------------------------------------------------------- /token e /revoke

#[derive(Clone, Copy)]
enum Rota {
    Token,
    Revoke,
}

fn decodificar_percentual(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut saida = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let par = b.get(i + 1..i + 3)?;
            if !par.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            saida.push(u8::from_str_radix(std::str::from_utf8(par).ok()?, 16).ok()?);
            i += 3;
        } else {
            saida.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(saida).ok()
}

/// `Authorization: Basic base64(id:segredo)`. `Ok(None)` = não há Basic utilizável.
fn ler_basic(h: &HeaderMap) -> Result<Option<(String, String)>, ()> {
    let Some(v) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) else { return Ok(None) };
    let Some((esquema, dado)) = v.split_once(char::is_whitespace) else { return Ok(None) };
    if !esquema.eq_ignore_ascii_case("basic") {
        return Ok(None);
    }
    let dado = dado.trim().trim_end_matches('=').replace('+', "-").replace('/', "_");
    let Some(texto) = URL_SAFE_NO_PAD.decode(dado).ok().and_then(|b| String::from_utf8(b).ok()) else {
        return Ok(None);
    };
    match texto.split_once(':') {
        Some((id, segredo)) if !id.is_empty() => Ok(Some((
            decodificar_percentual(id).ok_or(())?,
            decodificar_percentual(segredo).ok_or(())?,
        ))),
        _ => Ok(None),
    }
}

/// A guarda do cliente (antes de tudo, como no TS): corpo em formulário e segredo conferido por hash.
/// Devolve os campos do corpo e o client_id autenticado.
async fn autenticar_cliente(o: &OAuth, req: Request<Body>) -> Result<(Pares, String), Box<Response>> {
    let invalido = || Box::new(pedido_invalido("Corpo inválido."));
    if tipo_do_corpo(req.headers()) != FORMULARIO {
        return Err(Box::new(pedido_invalido("Content-Type deve ser application/x-www-form-urlencoded.")));
    }
    let Ok(basic) = ler_basic(req.headers()) else { return Err(invalido()) };
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), LIMITE_CORPO_TOKEN).await else {
        return Err(invalido());
    };
    let p = pares(&bytes);
    let mut vistos = std::collections::HashSet::new();
    if !p.iter().all(|(k, _)| vistos.insert(k.as_str())) {
        return Err(invalido());
    }
    let (id, segredo) = match basic {
        Some(par) => par,
        None => {
            let c = |n: &str| campo(&p, n).ok().flatten().unwrap_or("").to_string();
            (c("client_id"), c("client_secret"))
        }
    };
    let confere = if id.is_empty() || segredo.is_empty() {
        false
    } else {
        o.armazem.segredo_confere(&id, &segredo).await.map_err(|_| Box::new(falha_do_banco("cliente")))?
    };
    if !confere {
        return Err(Box::new(erro(StatusCode::UNAUTHORIZED, "invalid_client", "Credenciais de cliente inválidas.")));
    }
    Ok((p, id))
}

async fn rota_de_cliente(o: &OAuth, req: Request<Body>, rota: Rota) -> Response {
    if req.method() == Method::OPTIONS {
        return preflight(req.headers());
    }
    if req.method() != Method::POST {
        return cors(metodo_nao_permitido(req.method(), "POST"));
    }
    let chave = chave_ip(&req);
    let (p, client_id) = match autenticar_cliente(o, req).await {
        Ok(v) => v,
        Err(r) => return *r,
    };
    // Como no TS, o limite conta só quem passou pela guarda do cliente.
    let (limite, descricao) = match rota {
        Rota::Token => (&o.limite_token, "You have exceeded the rate limit for token requests"),
        Rota::Revoke => (&o.limite_revoke, "You have exceeded the rate limit for token revocation requests"),
    };
    if !limite.permite(&chave) {
        return cors(erro(StatusCode::TOO_MANY_REQUESTS, "too_many_requests", descricao));
    }
    cors(match rota {
        Rota::Token => token(o, &p, &client_id).await,
        Rota::Revoke => revoke(o, &p, &client_id).await,
    })
}

fn resposta_de_tokens(t: Tokens) -> Response {
    let mut v = json!({
        "access_token": t.acesso,
        "token_type": "bearer",
        "expires_in": t.expira_em,
        "refresh_token": t.renovacao,
    });
    if !t.scopes.is_empty() {
        v["scope"] = json!(t.scopes.join(" "));
    }
    sem_cache(json_resp(StatusCode::OK, v))
}

fn concessao_invalida(descricao: &str) -> Response {
    erro(StatusCode::BAD_REQUEST, "invalid_grant", descricao)
}

fn desfecho(r: Result<Result<Tokens, Recusa>, sqlx::Error>) -> Response {
    match r {
        Err(_) => falha_do_banco("token"),
        Ok(Ok(t)) => resposta_de_tokens(t),
        Ok(Err(Recusa::CodigoInvalido)) => concessao_invalida("código inválido"),
        Ok(Err(Recusa::RedirectNaoConfere)) => concessao_invalida("redirect_uri não confere"),
        Ok(Err(Recusa::ResourceNaoConfere)) => concessao_invalida("resource não confere"),
        Ok(Err(Recusa::RenovacaoInvalida | Recusa::Reuso)) => concessao_invalida("token de renovação inválido"),
    }
}

/// PKCE S256: `base64url(sha256(verifier)) == challenge`.
fn pkce_confere(verifier: &str, challenge: &str) -> bool {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())) == challenge
}

async fn token(o: &OAuth, p: &Pares, client_id: &str) -> Response {
    let Ok(grant) = obrigatorio(p, "grant_type") else { return pedido_invalido("grant_type ausente") };
    match grant {
        "authorization_code" => {
            let (Ok(code), Ok(verifier), Ok(redirect_uri), Ok(resource)) = (
                obrigatorio(p, "code"),
                obrigatorio(p, "code_verifier"),
                campo(p, "redirect_uri"),
                campo_url(p, "resource"),
            ) else {
                return pedido_invalido("Parâmetros da troca do código inválidos.");
            };
            let pedido = match o.armazem.ler_codigo(code).await {
                Ok(Some(pedido)) if pedido.client_id == client_id => pedido,
                Ok(_) => return concessao_invalida("código inválido"),
                Err(_) => return falha_do_banco("token"),
            };
            if !pkce_confere(verifier, &pedido.code_challenge) {
                return concessao_invalida("code_verifier does not match the challenge");
            }
            desfecho(o.armazem.trocar_codigo(code, client_id, redirect_uri, resource.as_deref()).await)
        }
        "refresh_token" => {
            // `scope` e `resource` são validados e ignorados: o par novo repete os do original.
            let (Ok(rt), Ok(_), Ok(_)) =
                (obrigatorio(p, "refresh_token"), campo(p, "scope"), campo_url(p, "resource"))
            else {
                return pedido_invalido("Parâmetros da renovação inválidos.");
            };
            desfecho(o.armazem.renovar(rt, client_id).await)
        }
        _ => erro(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "The grant type is not supported by this authorization server.",
        ),
    }
}

async fn revoke(o: &OAuth, p: &Pares, client_id: &str) -> Response {
    let (Ok(t), Ok(_)) = (obrigatorio(p, "token"), campo(p, "token_type_hint")) else {
        return pedido_invalido("token ausente");
    };
    match o.armazem.revogar_por_token(t, client_id).await {
        Ok(()) => sem_cache(json_resp(StatusCode::OK, json!({}))),
        Err(_) => falha_do_banco("revoke"),
    }
}
