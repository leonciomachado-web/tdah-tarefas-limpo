//! Fatia 2: as 95 verificações de `scripts/test-oauth-mcp-remoto.ts`, uma a uma e na mesma ordem,
//! mais testes negativos próprios. Só 127.0.0.1 em porta 0, Google falso, relógio injetado e
//! `oauth.db` em pasta temporária. Nenhum banco real.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tarefas_mcp_remoto::armazem::{Armazem, PedidoClaude, Relogio, TETO_ESTADOS_GOOGLE, TTL_FAMILIA_S, aleatorio};
use tarefas_mcp_remoto::cliente::gerar_cliente;
use tarefas_mcp_remoto::config::{ConfigAuth, REDIRECT_CLAUDE, ler_config_auth, ler_credenciais_google};
use tarefas_mcp_remoto::ferramentas::Contexto;
use tarefas_mcp_remoto::identidade::{FuturoIdentidade, Identidade, IdentidadeConfirmada, conferir_id_token};
use tarefas_mcp_remoto::oauth::{COOKIE_ESTADO, montar};
use url::{Url, form_urlencoded};

const EMAIL: &str = "dono@exemplo.invalid";
const REDIRECT_LOOPBACK: &str = "http://localhost:9999/cb"; // só em teste

/// `None` = falha simulada.
type Liberacao = Option<(String, bool)>;

#[derive(Default)]
struct GoogleFalso {
    nonces: Mutex<HashMap<String, String>>,
    liberados: Mutex<HashMap<String, Liberacao>>,
}

impl GoogleFalso {
    fn liberar(&self, codigo: &str, id: Liberacao) {
        self.liberados.lock().unwrap().insert(codigo.into(), id);
    }
}

impl Identidade for GoogleFalso {
    fn url_de_login(&self, estado: &str, nonce: &str) -> String {
        self.nonces.lock().unwrap().insert(estado.into(), nonce.into());
        format!("https://google.invalid/auth?state={estado}&nonce={nonce}")
    }

    fn confirmar<'a>(&'a self, codigo: &'a str, nonce: &'a str) -> FuturoIdentidade<'a> {
        Box::pin(async move {
            let Some(Some((email, email_verificado))) = self.liberados.lock().unwrap().get(codigo).cloned() else {
                return Err("falha simulada".to_string());
            };
            if !self.nonces.lock().unwrap().values().any(|n| n == nonce) {
                return Err("nonce desconhecido".to_string());
            }
            Ok(IdentidadeConfirmada { email, email_verificado })
        })
    }
}

struct Ambiente {
    base: String,
    url_recurso: String,
    url_publica: String,
    dir: PathBuf,
    armazem: Arc<Armazem>,
    google: Arc<GoogleFalso>,
    client_id: String,
    segredo: String,
    agora: Arc<AtomicI64>,
    maior_ms: AtomicU64,
    cliente_http: reqwest::Client,
    servidor: tokio::task::JoinHandle<()>,
}

struct Resposta {
    status: u16,
    headers: reqwest::header::HeaderMap,
    texto: String,
    json: Value,
}

impl Resposta {
    fn cabecalho(&self, nome: &str) -> &str {
        self.headers.get(nome).and_then(|v| v.to_str().ok()).unwrap_or("")
    }
    fn location(&self) -> &str {
        self.cabecalho("location")
    }
    fn erro(&self) -> &str {
        self.json["error"].as_str().unwrap_or("")
    }
    fn texto_de(&self, campo: &str) -> String {
        self.json[campo].as_str().unwrap_or_else(|| panic!("sem {campo} na resposta (status {})", self.status)).to_string()
    }
}

fn param(url: &str, nome: &str) -> Option<String> {
    Url::parse(url).ok()?.query_pairs().find(|(k, _)| k == nome).map(|(_, v)| v.into_owned())
}

fn formulario(pares: &[(&str, &str)]) -> String {
    form_urlencoded::Serializer::new(String::new()).extend_pairs(pares).finish()
}

/// Troca ou acrescenta pares.
fn com<'a>(base: &[(&'a str, &'a str)], extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut v: Vec<_> = base.iter().filter(|(k, _)| !extra.iter().any(|(e, _)| e == k)).copied().collect();
    v.extend_from_slice(extra);
    v
}

fn sem<'a>(base: &[(&'a str, &'a str)], nome: &str) -> Vec<(&'a str, &'a str)> {
    base.iter().filter(|(k, _)| *k != nome).copied().collect()
}

/// `(verifier, challenge)`
fn novo_par() -> (String, String) {
    let verifier = aleatorio(40);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

fn pasta(nome: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcp-oauth-teste-{nome}-{}-{}", std::process::id(), aleatorio(6)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(porta: u16, dir: &std::path::Path) -> ConfigAuth {
    let dir = dir.to_string_lossy().into_owned();
    ler_config_auth(
        &move |k| match k {
            "TAREFAS_REMOTO_EMAIL_PERMITIDO" => Some(EMAIL.into()),
            "TAREFAS_REMOTO_DADOS" => Some(dir.clone()),
            _ => None,
        },
        porta,
    )
    .unwrap()
}

async fn levantar(nome: &str) -> Ambiente {
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let porta = ouvinte.local_addr().unwrap().port();
    let dir = pasta(nome);
    let mut auth = config(porta, &dir);
    auth.redirect_uris_claude.push(REDIRECT_LOOPBACK.into());
    let agora = Arc::new(AtomicI64::new(1_800_000_000));
    let relogio: Relogio = {
        let a = agora.clone();
        Arc::new(move || a.load(Ordering::SeqCst))
    };
    let armazem = Arc::new(Armazem::abrir(&auth.caminho_oauth_db, relogio).await.unwrap());
    let (client_id, segredo) = gerar_cliente(&armazem).await.unwrap();
    let google = Arc::new(GoogleFalso::default());
    let ctx = Contexto { pool: sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap(), permitidos: vec![] };
    let hosts = vec!["localhost".into(), "127.0.0.1".into(), "[::1]".into()];
    let app = montar(ctx, hosts, &auth, armazem.clone(), google.clone());
    let servidor = tokio::spawn(async move {
        axum::serve(ouvinte, app.into_make_service_with_connect_info::<SocketAddr>()).await.unwrap()
    });
    Ambiente {
        base: format!("http://127.0.0.1:{porta}"),
        url_recurso: auth.url_recurso,
        url_publica: auth.url_publica,
        dir,
        armazem,
        google,
        client_id,
        segredo,
        agora,
        maior_ms: AtomicU64::new(0),
        cliente_http: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap(),
        servidor,
    }
}

impl Ambiente {
    async fn derrubar(self) -> PathBuf {
        self.servidor.abort();
        let _ = self.servidor.await;
        self.armazem.fechar().await;
        // O Windows demora a soltar o arquivo do banco depois do fechamento.
        for _ in 0..50 {
            if std::fs::remove_dir_all(&self.dir).is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        self.dir
    }

    fn avancar(&self, s: i64) {
        self.agora.fetch_add(s, Ordering::SeqCst);
    }

    async fn enviar(&self, metodo: &str, caminho: &str, headers: &[(&str, &str)], corpo: Option<String>) -> Resposta {
        let inicio = Instant::now();
        let mut b = self
            .cliente_http
            .request(metodo.parse().unwrap(), format!("{}{caminho}", self.base));
        for (k, v) in headers {
            b = b.header(*k, *v);
        }
        if let Some(c) = corpo {
            b = b.body(c);
        }
        let r = b.send().await.unwrap();
        let status = r.status().as_u16();
        let headers = r.headers().clone();
        let texto = r.text().await.unwrap();
        self.maior_ms.fetch_max(inicio.elapsed().as_millis() as u64, Ordering::SeqCst);
        let json = serde_json::from_str(&texto).unwrap_or(Value::Null);
        Resposta { status, headers, texto, json }
    }

    async fn get(&self, caminho: &str) -> Resposta {
        self.enviar("GET", caminho, &[], None).await
    }

    async fn form(&self, caminho: &str, pares: &[(&str, &str)]) -> Resposta {
        let h = [("content-type", "application/x-www-form-urlencoded")];
        self.enviar("POST", caminho, &h, Some(formulario(pares))).await
    }

    async fn callback(&self, codigo: &str, estado: &str, cookie: Option<&str>) -> Resposta {
        let caminho = format!("/oauth/google/callback?{}", formulario(&[("code", codigo), ("state", estado)]));
        match cookie {
            Some(c) => {
                let v = format!("outro=1; {COOKIE_ESTADO}={c}");
                self.enviar("GET", &caminho, &[("cookie", &v)], None).await
            }
            None => self.get(&caminho).await,
        }
    }

    fn pedido<'a>(&'a self, challenge: &'a str, state: &'a str) -> Vec<(&'a str, &'a str)> {
        vec![
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", REDIRECT_CLAUDE),
            ("response_type", "code"),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
            ("scope", "offline_access"),
            ("resource", self.url_recurso.as_str()),
        ]
    }

    async fn authorize(&self, pares: &[(&str, &str)]) -> Resposta {
        self.get(&format!("/authorize?{}", formulario(pares))).await
    }

    /// Passo 1 + 2: /authorize, Google falso, retorno. `id`: `None` = a conta permitida e verificada.
    async fn ate_callback(&self, challenge: &str, id: Option<Liberacao>) -> Retorno {
        let r1 = self.authorize(&self.pedido(challenge, "estado-claude-1")).await;
        let loc1 = r1.location().to_string();
        if r1.status != 302 || !loc1.starts_with("https://google.invalid/auth") {
            return Retorno { error: Some(format!("authorize:{}", r1.status)), location: loc1, ..Default::default() };
        }
        let estado = param(&loc1, "state").unwrap();
        let codigo_google = aleatorio(12);
        self.google.liberar(&codigo_google, id.unwrap_or_else(|| Some((EMAIL.into(), true))));
        let r2 = self.callback(&codigo_google, &estado, Some(&estado)).await;
        let loc2 = r2.location().to_string();
        if r2.status != 302 {
            return Retorno { error: Some(format!("callback:{}", r2.status)), location: loc2, ..Default::default() };
        }
        Retorno {
            code: param(&loc2, "code"),
            state: param(&loc2, "state"),
            error: param(&loc2, "error"),
            location: loc2,
        }
    }

    fn campos_da_troca<'a>(&'a self, code: &'a str, verifier: &'a str) -> Vec<(&'a str, &'a str)> {
        vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", REDIRECT_CLAUDE),
            ("client_id", self.client_id.as_str()),
            ("client_secret", self.segredo.as_str()),
            ("resource", self.url_recurso.as_str()),
        ]
    }

    async fn trocar(&self, code: &str, verifier: &str, extra: &[(&str, &str)]) -> Resposta {
        self.form("/token", &com(&self.campos_da_troca(code, verifier), extra)).await
    }

    async fn renovar(&self, rt: &str) -> Resposta {
        self.form(
            "/token",
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", rt),
                ("client_id", &self.client_id),
                ("client_secret", &self.segredo),
            ],
        )
        .await
    }

    async fn revogar(&self, token: &str) -> Resposta {
        self.form("/revoke", &[("token", token), ("client_id", &self.client_id), ("client_secret", &self.segredo)])
            .await
    }

    async fn mcp(&self, token: Option<&str>, corpo: Value) -> Resposta {
        let bearer = token.map(|t| format!("Bearer {t}"));
        let mut h = vec![("content-type", "application/json"), ("accept", "application/json, text/event-stream")];
        if let Some(b) = &bearer {
            h.push(("authorization", b));
        }
        self.enviar("POST", "/mcp", &h, Some(corpo.to_string())).await
    }

    async fn usar_mcp(&self, token: Option<&str>) -> Resposta {
        self.mcp(token, json!({"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}})).await
    }

    async fn entrar(&self) -> Sessao {
        let (verifier, challenge) = novo_par();
        let code = self.ate_callback(&challenge, None).await.code.unwrap();
        let t = self.trocar(&code, &verifier, &[]).await;
        Sessao { acesso: t.texto_de("access_token"), renovacao: t.texto_de("refresh_token"), code }
    }
}

#[derive(Default)]
struct Retorno {
    location: String,
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

struct Sessao {
    acesso: String,
    renovacao: String,
    code: String,
}

fn sem_query(url: &str) -> String {
    url.split('?').next().unwrap_or("").to_string()
}

// ================================================================ as 95 do TS

#[tokio::test(flavor = "multi_thread")]
async fn as_95_verificacoes_do_ts() {
    let mut total = 0u32;
    macro_rules! ok {
        ($cond:expr, $rotulo:expr) => {{
            total += 1;
            assert!($cond, "verificação {total}: {}", $rotulo);
        }};
    }
    let mut pastas = Vec::new();

    // ---- A. descoberta e 401
    let a = levantar("a").await;
    {
        let r = a.usar_mcp(None).await;
        let www = r.cabecalho("www-authenticate");
        ok!(r.status == 401, "POST /mcp sem token dá 401");
        ok!(
            www.contains(&format!("resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"", a.url_publica))
                && a.url_publica.starts_with("http://localhost:"),
            "o 401 traz WWW-Authenticate com resource_metadata"
        );
        ok!(a.get("/mcp").await.status == 401, "GET /mcp sem token também dá 401");
        let ruim = a.usar_mcp(Some("token-que-nao-existe")).await;
        ok!(
            ruim.status == 401 && ruim.cabecalho("www-authenticate").contains("invalid_token"),
            "token desconhecido dá 401 invalid_token"
        );
        let pr = a.get("/.well-known/oauth-protected-resource/mcp").await;
        ok!(pr.json["resource"] == json!(a.url_recurso), "resource igual à URL do MCP");
        ok!(pr.json["authorization_servers"].as_array().is_some_and(|v| v.len() == 1), "um authorization_server");
        let m = a.get("/.well-known/oauth-authorization-server").await;
        ok!(m.json["code_challenge_methods_supported"] == json!(["S256"]), "PKCE S256 anunciado");
        ok!(m.status == 200 && m.json.get("registration_endpoint").is_none(), "sem registration_endpoint");
        ok!(
            m.json["scopes_supported"].as_array().is_some_and(|v| v.contains(&json!("offline_access"))),
            "offline_access em scopes_supported"
        );
        ok!(
            m.json["grant_types_supported"].as_array().is_some_and(|v| v.contains(&json!("refresh_token"))),
            "grant refresh_token anunciado"
        );
        let reg = a.enviar("POST", "/register", &[("content-type", "application/json")], Some("{}".into())).await;
        ok!(reg.status == 404, "/register responde 404");
    }

    // ---- B. fluxo completo
    {
        let (verifier, challenge) = novo_par();
        let r = a.ate_callback(&challenge, None).await;
        ok!(
            r.code.is_some() && r.state.as_deref() == Some("estado-claude-1") && r.error.is_none(),
            "o retorno traz código e devolve o state do Claude"
        );
        ok!(sem_query(&r.location) == REDIRECT_CLAUDE, "o retorno vai ao endereço do Claude");
        let t = a.trocar(&r.code.unwrap(), &verifier, &[]).await;
        ok!(
            t.status == 200
                && t.json["token_type"] == json!("bearer")
                && t.json["expires_in"] == json!(3600)
                && t.json["refresh_token"].is_string(),
            "troca dá acesso (1 h) e renovação"
        );
        ok!(t.json["scope"] == json!("offline_access"), "escopo offline_access");
        // Sem o cliente do SDK: initialize, notificação e tools/list direto por HTTP.
        let token = t.texto_de("access_token");
        let ini = json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"teste","version":"0"}}});
        assert_eq!(a.mcp(Some(&token), ini).await.status, 200);
        assert_eq!(a.mcp(Some(&token), json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await.status, 202);
        let lista = a.usar_mcp(Some(&token)).await;
        let mut nomes: Vec<&str> = lista.json["result"]["tools"]
            .as_array()
            .map(|v| v.iter().filter_map(|x| x["name"].as_str()).collect())
            .unwrap_or_default();
        nomes.sort();
        ok!(nomes == ["listar_objetivos", "listar_tarefas", "ver_tarefa"], "com o token, lista as 3 ferramentas");
        ok!(!t.texto.contains(&a.segredo), "a resposta de token não repete o segredo");
    }

    // ---- C. contas recusadas
    {
        let (_, challenge) = novo_par();
        let conta = |e: String, v: bool| Some(Some((e, v)));
        let outra = a.ate_callback(&challenge, conta("outra@exemplo.invalid".into(), true)).await;
        ok!(
            outra.error.as_deref() == Some("access_denied")
                && outra.code.is_none()
                && outra.state.as_deref() == Some("estado-claude-1"),
            "outra conta é recusada"
        );
        let nv = a.ate_callback(&challenge, conta(EMAIL.into(), false)).await;
        ok!(nv.error.as_deref() == Some("access_denied") && nv.code.is_none(), "e-mail não verificado é recusado");
        let pref = a.ate_callback(&challenge, conta(format!("x{EMAIL}"), true)).await;
        ok!(pref.error.as_deref() == Some("access_denied"), "e-mail com prefixo extra é recusado");
        let maiusc = a.ate_callback(&challenge, conta(EMAIL.to_uppercase(), true)).await;
        ok!(maiusc.code.is_some(), "mesmo e-mail em maiúsculas é aceito");
        let falha = a.ate_callback(&challenge, Some(None)).await;
        ok!(falha.error.as_deref() == Some("server_error") && falha.code.is_none(), "falha do Google: server_error");
    }

    // ---- D. state da ida ao Google
    {
        let s = a.get("/oauth/google/callback?code=abc&state=inexistente").await;
        ok!(s.status == 400 && s.location().is_empty(), "state desconhecido dá 400 sem redirecionar");
        let (_, challenge) = novo_par();
        let r1 = a.authorize(&a.pedido(&challenge, "s")).await;
        let estado = param(r1.location(), "state").unwrap();
        a.google.liberar("g1", Some((EMAIL.into(), true)));
        let a1 = a.callback("g1", &estado, Some(&estado)).await;
        let a2 = a.callback("g1", &estado, Some(&estado)).await;
        ok!(a1.status == 302 && a2.status == 400, "o state só vale uma vez");
        let r3 = a.authorize(&a.pedido(&challenge, "s")).await;
        let estado2 = param(r3.location(), "state").unwrap();
        a.avancar(11 * 60);
        let venc = a.callback("g1", &estado2, Some(&estado2)).await;
        ok!(venc.status == 400, "state vencido é recusado");
        a.avancar(-11 * 60);
        ok!(a.ate_callback(&challenge, None).await.code.is_some(), "(controle) o fluxo normal continua");
    }

    // ---- D2. state preso ao navegador
    {
        let c = levantar("c").await;
        let iniciar = async || {
            let (_, challenge) = novo_par();
            let r = c.authorize(&c.pedido(&challenge, "s")).await;
            (param(r.location(), "state").unwrap(), r.cabecalho("set-cookie").to_string())
        };
        let (estado1, cookie1) = iniciar().await;
        ok!(cookie1.starts_with(&format!("{COOKIE_ESTADO}={estado1};")), "o /authorize grava o state num cookie");
        let atributos: Vec<String> = cookie1.split(';').map(|x| x.trim().to_lowercase()).collect();
        ok!(
            ["httponly", "secure", "samesite=lax", "path=/", "max-age=600"].iter().all(|x| atributos.iter().any(|y| y == x)),
            "atributos do cookie"
        );
        c.google.liberar("g9", Some((EMAIL.into(), true)));
        let sem_c = c.callback("g9", &estado1, None).await;
        ok!(sem_c.status == 400 && sem_c.location().is_empty(), "retorno sem o cookie dá 400");
        let (estado2, _) = iniciar().await;
        let trocado = c.callback("g9", &estado1, Some(&estado2)).await;
        ok!(trocado.status == 400 && trocado.location().is_empty(), "cookie de outro pedido dá 400");
        let certo = c.callback("g9", &estado1, Some(&estado1)).await;
        ok!(certo.status == 302 && certo.location().contains("code="), "as recusas não gastam o state");
        let limpeza = certo.cabecalho("set-cookie").to_lowercase();
        ok!(
            limpeza.starts_with(&format!("{}=;", COOKIE_ESTADO.to_lowercase())) && limpeza.contains("max-age=0"),
            "o retorno aceito apaga o cookie"
        );
        pastas.push(c.derrubar().await);
    }

    // ---- E. /authorize
    {
        let (_, challenge) = novo_par();
        let base = sem(&sem(&a.pedido(&challenge, "s"), "scope"), "resource");
        let fora = a.authorize(&com(&base, &[("redirect_uri", "https://evil.invalid/cb")])).await;
        ok!(fora.status == 400 && fora.location().is_empty(), "redirect_uri fora da lista não redireciona");
        let outro = a.authorize(&com(&base, &[("redirect_uri", "http://localhost:1234/outro")])).await;
        ok!(outro.status == 400, "loopback com caminho diferente é recusado");
        let cli = a.authorize(&com(&base, &[("client_id", "desconhecido")])).await;
        ok!(cli.status == 400, "client_id desconhecido é recusado");
        let res = a.authorize(&com(&base, &[("resource", "https://outro.invalid/mcp")])).await;
        ok!(res.status == 302 && res.location().contains("error=invalid_target"), "resource diferente: invalid_target");
        let plain = a.authorize(&com(&base, &[("code_challenge_method", "plain")])).await;
        ok!(plain.status == 302 && plain.location().contains("error="), "PKCE plain é recusado");
    }

    // ---- F. /token: credenciais e formato
    {
        let (verifier, challenge) = novo_par();
        let code = a.ate_callback(&challenge, None).await.code.unwrap();
        let base = sem(&a.campos_da_troca(&code, &verifier), "client_secret");
        for caminho in ["/token", "/token/", "/TOKEN", "/Token/"] {
            let errado = a.form(caminho, &com(&base, &[("client_secret", "segredo-errado")])).await;
            ok!(errado.status == 401 && errado.erro() == "invalid_client", format!("segredo errado em {caminho}"));
            let ausente = a.form(caminho, &base).await;
            ok!(ausente.status == 401 && ausente.erro() == "invalid_client", format!("segredo ausente em {caminho}"));
            let inventado = "x".repeat(43);
            let interno = a.form(caminho, &com(&base, &[("client_secret", &inventado)])).await;
            ok!(interno.status == 401, format!("segredo inventado em {caminho}"));
        }
        let id = a.form("/token", &com(&base, &[("client_id", "outro"), ("client_secret", &a.segredo)])).await;
        ok!(id.status == 401 && id.erro() == "invalid_client", "client_id desconhecido: 401");
        let como_json: serde_json::Map<String, Value> = com(&base, &[("client_secret", &a.segredo)])
            .iter()
            .map(|(k, v)| (k.to_string(), json!(v)))
            .collect();
        let tipo = [("content-type", "application/json")];
        let j = a.enviar("POST", "/token", &tipo, Some(Value::Object(como_json).to_string())).await;
        ok!(j.status == 400 && j.erro() == "invalid_request", "/token recusa JSON");
        ok!(a.enviar("POST", "/token", &tipo, Some("{ruim".into())).await.status == 400, "JSON quebrado dá 400");
        ok!(a.get("/token").await.status == 405, "GET /token dá 405");
        let rev = a.form("/revoke", &[("token", "qualquer"), ("client_id", &a.client_id), ("client_secret", "errado")]).await;
        ok!(rev.status == 401, "segredo errado em /revoke");
        let rev = a.form("/REVOKE/", &[("token", "qualquer"), ("client_id", &a.client_id)]).await;
        ok!(rev.status == 401, "segredo ausente em /REVOKE/");
        let bom = a.trocar(&code, &verifier, &[]).await;
        ok!(bom.status == 200, "o código ainda vale depois das recusas");
        let rt = bom.texto_de("refresh_token");
        let basic = format!("Basic {}", STANDARD.encode(format!("{}:{}", a.client_id, a.segredo)));
        let h = [("content-type", "application/x-www-form-urlencoded"), ("authorization", basic.as_str())];
        let via = a.enviar("POST", "/token", &h, Some(formulario(&[("grant_type", "refresh_token"), ("refresh_token", &rt)]))).await;
        ok!(via.status == 200, "client_secret_basic funciona");
    }

    // ---- G. código: PKCE, redirect, reuso
    {
        let (verifier, challenge) = novo_par();
        let code = a.ate_callback(&challenge, None).await.code.unwrap();
        let errado = a.trocar(&code, &aleatorio(40), &[]).await;
        ok!(errado.status == 400 && errado.erro() == "invalid_grant", "code_verifier errado");
        ok!(a.trocar(&code, &verifier, &[]).await.status == 200, "o PKCE errado não consome o código");
        let ra = a.ate_callback(&challenge, None).await.code.unwrap();
        let redir = a.trocar(&ra, &verifier, &[("redirect_uri", REDIRECT_LOOPBACK)]).await;
        ok!(redir.status == 400 && redir.erro() == "invalid_grant", "redirect_uri diferente");
        let rb = a.ate_callback(&challenge, None).await.code.unwrap();
        let res = a.trocar(&rb, &verifier, &[("resource", "https://outro.invalid/mcp")]).await;
        ok!(res.status == 400 && res.erro() == "invalid_grant", "resource diferente");
        ok!(a.trocar(&ra, &verifier, &[]).await.status == 400, "código com redirect errado não se reaproveita");
        let rc = a.ate_callback(&challenge, None).await.code.unwrap();
        let primeira = a.trocar(&rc, &verifier, &[]).await;
        ok!(primeira.status == 200 && primeira.json["access_token"].is_string(), "troca com código novo");
        let tk = primeira.texto_de("access_token");
        ok!(a.usar_mcp(Some(&tk)).await.status == 200, "o token entra no /mcp antes do reuso");
        let segunda = a.trocar(&rc, &verifier, &[]).await;
        ok!(segunda.status == 400 && segunda.erro() == "invalid_grant", "código usado duas vezes falha");
        ok!(a.usar_mcp(Some(&tk)).await.status == 401, "reuso do código revoga o token");
        let (v2, c2) = novo_par();
        let r2 = a.ate_callback(&c2, None).await.code.unwrap();
        a.avancar(6 * 60);
        let venc = a.trocar(&r2, &v2, &[]).await;
        ok!(venc.status == 400 && venc.erro() == "invalid_grant", "código vencido");
        a.avancar(-6 * 60);
        let lixo = a.trocar("codigo-inexistente", &v2, &[]).await;
        ok!(lixo.status == 400 && lixo.erro() == "invalid_grant", "código inexistente");
    }

    // ---- H. renovação, revogação e expiração
    {
        let s = a.entrar().await;
        let r1 = a.renovar(&s.renovacao).await;
        ok!(
            r1.status == 200 && r1.json["refresh_token"].is_string() && r1.json["refresh_token"] != json!(s.renovacao),
            "renovação devolve token de renovação novo"
        );
        ok!(r1.json["access_token"] != json!(s.acesso), "e um acesso novo");
        let velho = a.renovar(&s.renovacao).await;
        ok!(velho.status == 400 && velho.erro() == "invalid_grant", "o antigo falha");
        ok!(a.renovar(&r1.texto_de("refresh_token")).await.status == 400, "reuso revoga a família");
        ok!(a.usar_mcp(Some(&r1.texto_de("access_token"))).await.status == 401, "o acesso da família cai");
        let lixo = a.renovar("renovacao-inexistente").await;
        ok!(lixo.status == 400 && lixo.erro() == "invalid_grant", "renovação inexistente");

        let t = a.entrar().await;
        ok!(a.usar_mcp(Some(&t.acesso)).await.status == 200, "acesso válido entra");
        ok!(a.revogar(&t.acesso).await.status == 200, "/revoke responde 200");
        ok!(a.usar_mcp(Some(&t.acesso)).await.status == 401, "token revogado falha");
        ok!(a.renovar(&t.renovacao).await.status == 400, "revogar o acesso derruba a renovação");
        ok!(a.revogar("nao-existe").await.status == 200, "revogar desconhecido não dá erro");

        let u = a.entrar().await;
        a.avancar(3601);
        ok!(a.usar_mcp(Some(&u.acesso)).await.status == 401, "acesso vencido falha");
        let ainda = a.renovar(&u.renovacao).await;
        ok!(ainda.status == 200, "a renovação ainda vale");
        ok!(a.usar_mcp(Some(&ainda.texto_de("access_token"))).await.status == 200, "o novo acesso entra");
        a.avancar(31 * 24 * 3600);
        let fim = a.renovar(&ainda.texto_de("refresh_token")).await;
        ok!(fim.status == 400 && fim.erro() == "invalid_grant", "renovação vencida");
        a.avancar(-(3601 + 31 * 24 * 3600));
    }

    // ---- I. o armazém só guarda hashes
    {
        let s = a.entrar().await;
        let caminho = a.dir.join("oauth.db");
        let leitura = sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(&caminho))
            .await
            .unwrap();
        let mut tudo = String::new();
        for (tabela, colunas) in [
            ("cliente", "id || segredo_hash"),
            ("codigo", "hash || pedido || familia"),
            ("acesso", "hash || client_id || familia || ifnull(resource,'') || scopes"),
            ("renovacao", "hash || client_id || familia || ifnull(resource,'') || scopes"),
            ("estado_google", "estado_hash || nonce || pedido"),
        ] {
            let linhas: Vec<(String,)> =
                sqlx::query_as(&format!("SELECT {colunas} FROM {tabela}")).fetch_all(&leitura).await.unwrap();
            for (l,) in linhas {
                tudo.push_str(&l);
                tudo.push('\n');
            }
        }
        leitura.close().await;
        for nome in ["oauth.db", "oauth.db-wal"] {
            tudo.push_str(&String::from_utf8_lossy(&std::fs::read(a.dir.join(nome)).unwrap_or_default()));
        }
        ok!(
            tudo.contains(&a.client_id)
                && [&s.acesso, &s.renovacao, &s.code, &a.segredo].iter().all(|x| !tudo.contains(x.as_str())),
            "o arquivo só guarda hashes"
        );
        ok!(gerar_cliente(&a.armazem).await.is_err(), "recusa um segundo cliente");
    }

    // ---- J. id_token
    {
        let agora = 1_800_000_000i64;
        let base = json!({"iss":"https://accounts.google.com","aud":"cid","exp":agora+100,"nonce":"n1","email":EMAIL,"email_verified":true});
        let conferir = |p: &Value, n: &str| conferir_id_token(p, "cid", n, agora);
        let com_campo = |k: &str, v: Value| {
            let mut p = base.clone();
            p[k] = v;
            p
        };
        ok!(conferir(&base, "n1").is_ok_and(|i| i.email == EMAIL), "id_token correto");
        ok!(conferir(&com_campo("iss", json!("https://evil.invalid")), "n1").is_err(), "emissor errado");
        ok!(conferir(&com_campo("aud", json!("outro")), "n1").is_err(), "público errado");
        ok!(conferir(&com_campo("exp", json!(agora - 1)), "n1").is_err(), "vencido");
        ok!(conferir(&base, "n2").is_err(), "nonce diferente");
        ok!(conferir(&com_campo("email", Value::Null), "n1").is_err(), "sem e-mail");
        ok!(conferir(&com_campo("email_verified", json!(false)), "n1").is_ok_and(|i| !i.email_verificado), "não verificado");
    }

    // ---- K. tempo de resposta
    ok!(a.maior_ms.load(Ordering::SeqCst) < 10_000, "nenhuma rota passou de 10 s");

    // ---- L. limite do retorno do Google
    {
        let b = levantar("b").await;
        let mut bloqueou = false;
        for i in 0..60 {
            if b.get(&format!("/oauth/google/callback?code=x&state=y{i}")).await.status == 429 {
                bloqueou = true;
                break;
            }
        }
        ok!(bloqueou, "o retorno do Google tem limite por IP");
        pastas.push(b.derrubar().await);
    }

    pastas.push(a.derrubar().await);
    ok!(pastas.iter().all(|d| !d.exists()), "armazéns temporários apagados");
    assert_eq!(total, 95, "contagem de verificações");
}

// ================================================================ negativos próprios

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn corrida_no_codigo_e_na_renovacao_nao_deixa_token_vivo() {
    let a = levantar("corrida").await;
    for _ in 0..4 {
        let (verifier, challenge) = novo_par();
        let code = a.ate_callback(&challenge, None).await.code.unwrap();
        let (r1, r2, r3, r4) = tokio::join!(
            a.trocar(&code, &verifier, &[]),
            a.trocar(&code, &verifier, &[]),
            a.trocar(&code, &verifier, &[]),
            a.trocar(&code, &verifier, &[])
        );
        let todos = [r1, r2, r3, r4];
        let bons: Vec<_> = todos.iter().filter(|r| r.status == 200).collect();
        assert_eq!(bons.len(), 1);
        assert!(todos.iter().all(|r| r.status == 200 || r.erro() == "invalid_grant"));
        assert_eq!(a.usar_mcp(Some(&bons[0].texto_de("access_token"))).await.status, 401);
        assert_eq!(a.renovar(&bons[0].texto_de("refresh_token")).await.status, 400);
    }
    for _ in 0..4 {
        let s = a.entrar().await;
        let (r1, r2, r3) =
            tokio::join!(a.renovar(&s.renovacao), a.renovar(&s.renovacao), a.renovar(&s.renovacao));
        let todos = [r1, r2, r3];
        let bons: Vec<_> = todos.iter().filter(|r| r.status == 200).collect();
        assert_eq!(bons.len(), 1);
        assert_eq!(a.usar_mcp(Some(&bons[0].texto_de("access_token"))).await.status, 401);
        assert_eq!(a.usar_mcp(Some(&s.acesso)).await.status, 401);
    }
    a.derrubar().await;
}

#[tokio::test]
async fn formatos_e_parametros_recusados() {
    let a = levantar("formatos").await;
    let (verifier, challenge) = novo_par();
    let code = a.ate_callback(&challenge, None).await.code.unwrap();

    // campo repetido e corpo grande: recusados antes de consumir qualquer coisa
    let mut repetido = a.campos_da_troca(&code, &verifier);
    repetido.push(("code", "outro"));
    assert_eq!(a.form("/token", &repetido).await.status, 400);
    let grande = "a".repeat(17 * 1024);
    let r = a.form("/token", &com(&a.campos_da_troca(&code, &verifier), &[("lixo", &grande)])).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_request"));
    let r = a.form("/revoke", &[("token", "a"), ("token", "b"), ("client_id", &a.client_id), ("client_secret", &a.segredo)]).await;
    assert_eq!(r.status, 400);
    let r = a.trocar(&code, &verifier, &[("grant_type", "password")]).await;
    assert_eq!((r.status, r.erro()), (400, "unsupported_grant_type"));
    let r = a.form("/token", &sem(&a.campos_da_troca(&code, &verifier), "code_verifier")).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_request"));
    assert_eq!(a.trocar(&code, &verifier, &[]).await.status, 200);

    // redirect_uri: comparação exata
    for ruim in [
        "https://claude.ai/api/mcp/auth_callback/",
        "https://claude.ai/api/mcp/auth_callback?x=1",
        "https://claude.ai:443/api/mcp/auth_callback",
        "https://CLAUDE.ai/api/mcp/auth_callback",
        "https://claude.ai.evil.invalid/api/mcp/auth_callback",
        "http://localhost:1234/cb",
        "",
    ] {
        let r = a.authorize(&com(&a.pedido(&challenge, "s"), &[("redirect_uri", ruim)])).await;
        assert_eq!((r.status, r.location()), (400, ""), "{ruim}");
    }
    // sem redirect_uri com duas registradas
    assert_eq!(a.authorize(&sem(&a.pedido(&challenge, "s"), "redirect_uri")).await.status, 400);
    for campo in ["client_id", "redirect_uri"] {
        let mut p = a.pedido(&challenge, "s");
        p.push((campo, REDIRECT_CLAUDE));
        let r = a.authorize(&p).await;
        assert_eq!((r.status, r.location()), (400, ""), "{campo} repetido");
    }
    for campo in ["state", "code_challenge", "response_type", "resource"] {
        let mut p = a.pedido(&challenge, "s");
        p.push((campo, "x"));
        let r = a.authorize(&p).await;
        assert_eq!(param(r.location(), "error").as_deref(), Some("invalid_request"), "{campo} repetido");
        assert!(param(r.location(), "state").is_none());
        assert!(r.cabecalho("set-cookie").is_empty());
    }
    for (k, v) in [("response_type", "token"), ("code_challenge_method", "s256"), ("resource", "nao-e-url")] {
        let r = a.authorize(&com(&a.pedido(&challenge, "s"), &[(k, v)])).await;
        assert_eq!(param(r.location(), "error").as_deref(), Some("invalid_request"), "{k}={v}");
    }
    let r = a.authorize(&sem(&a.pedido(&challenge, "s"), "code_challenge")).await;
    assert_eq!(param(r.location(), "error").as_deref(), Some("invalid_request"));

    // POST /authorize por formulário; escopo desconhecido é descartado
    let r = a.form("/authorize", &com(&a.pedido(&challenge, "s"), &[("scope", "admin offline_access")])).await;
    assert!(r.status == 302 && r.location().starts_with("https://google.invalid/"));
    assert_eq!(a.enviar("PUT", "/authorize", &[], None).await.status, 405);

    // Host não permitido vale para todas as rotas do OAuth
    for (metodo, caminho) in [
        ("GET", "/authorize"),
        ("POST", "/token"),
        ("POST", "/revoke"),
        ("GET", "/oauth/google/callback"),
        ("GET", "/.well-known/oauth-authorization-server"),
        ("GET", "/.well-known/oauth-protected-resource/mcp"),
    ] {
        let r = a.enviar(metodo, caminho, &[("host", "evil.invalid")], None).await;
        assert_eq!(r.status, 403, "{caminho}");
    }
    a.derrubar().await;
}

#[tokio::test]
async fn metadados_exatos() {
    let a = levantar("metadados").await;
    let b = &a.url_publica;
    let m = a.get("/.well-known/oauth-authorization-server").await;
    assert_eq!(
        m.json,
        json!({
            "issuer": format!("{b}/"),
            "authorization_endpoint": format!("{b}/authorize"),
            "response_types_supported": ["code"],
            "code_challenge_methods_supported": ["S256"],
            "token_endpoint": format!("{b}/token"),
            "token_endpoint_auth_methods_supported": ["client_secret_post", "none"],
            "grant_types_supported": ["authorization_code", "refresh_token"],
            "scopes_supported": ["offline_access"],
            "revocation_endpoint": format!("{b}/revoke"),
            "revocation_endpoint_auth_methods_supported": ["client_secret_post"]
        })
    );
    assert_eq!(m.cabecalho("access-control-allow-origin"), "*");
    let p = a.get("/.well-known/oauth-protected-resource/mcp").await;
    assert_eq!(
        p.json,
        json!({
            "resource": format!("{b}/mcp"),
            "authorization_servers": [format!("{b}/")],
            "scopes_supported": ["offline_access"],
            "resource_name": "Tarefas do usuário (leitura)"
        })
    );
    assert_eq!(a.enviar("OPTIONS", "/token", &[], None).await.status, 204);
    a.derrubar().await;
}

#[tokio::test]
async fn so_token_de_acesso_entra_no_mcp_e_erro_do_google_nega() {
    let a = levantar("bearer").await;
    let s = a.entrar().await;
    for t in [&s.renovacao, &s.code, &a.segredo, &a.client_id, &String::new()] {
        assert_eq!(a.usar_mcp(Some(t)).await.status, 401);
    }
    assert_eq!(a.usar_mcp(Some(&s.acesso)).await.status, 200);

    // parâmetro error no retorno, mesmo com code válido: nunca emite código
    let (_, challenge) = novo_par();
    let r1 = a.authorize(&a.pedido(&challenge, "s")).await;
    let estado = param(r1.location(), "state").unwrap();
    a.google.liberar("g", Some((EMAIL.into(), true)));
    let caminho = format!("/oauth/google/callback?code=g&state={estado}&error=access_denied");
    let cookie = format!("{COOKIE_ESTADO}={estado}");
    let r = a.enviar("GET", &caminho, &[("cookie", &cookie)], None).await;
    assert_eq!(param(r.location(), "error").as_deref(), Some("access_denied"));
    assert!(param(r.location(), "code").is_none());
    assert_eq!(r.cabecalho("referrer-policy"), "no-referrer");
    assert_eq!(r.cabecalho("cache-control"), "no-store");

    // state repetido na query: recusado sem gastar o state
    let r2 = a.authorize(&a.pedido(&challenge, "s")).await;
    let estado = param(r2.location(), "state").unwrap();
    let cookie = format!("{COOKIE_ESTADO}={estado}");
    let caminho = format!("/oauth/google/callback?code=g&state={estado}&state={estado}");
    assert_eq!(a.enviar("GET", &caminho, &[("cookie", &cookie)], None).await.status, 400);
    assert_eq!(a.callback("g", &estado, Some(&estado)).await.status, 302);
    a.derrubar().await;
}

#[tokio::test]
async fn limites_de_taxa() {
    let a = levantar("taxa").await;
    // retorno do Google: 30 por IP informado pela Cloudflare (o par é loopback)
    let chamar = async |ip: &str| {
        a.enviar("GET", "/oauth/google/callback?code=x&state=y", &[("cf-connecting-ip", ip)], None).await.status
    };
    for _ in 0..30 {
        assert_eq!(chamar("203.0.113.1").await, 400);
    }
    assert_eq!(chamar("203.0.113.1").await, 429);
    assert_eq!(chamar("203.0.113.2").await, 400);
    assert_eq!(a.get("/oauth/google/callback?code=x&state=y").await.status, 400);

    // /token e /revoke: 50 cada, contando só quem passou pela guarda (como no TS)
    let ruim = [("token", "x"), ("client_id", a.client_id.as_str()), ("client_secret", "errado")];
    for _ in 0..60 {
        assert_eq!(a.form("/revoke", &ruim).await.status, 401);
    }
    for _ in 0..50 {
        assert_eq!(a.revogar("x").await.status, 200);
        assert_eq!(a.renovar("x").await.status, 400);
    }
    assert_eq!(a.revogar("x").await.status, 429);
    assert_eq!(a.renovar("x").await.status, 429);

    // /authorize: 100
    for _ in 0..100 {
        assert_eq!(a.get("/authorize").await.status, 400);
    }
    assert_eq!(a.get("/authorize").await.status, 429);
    a.derrubar().await;
}

#[test]
fn configuracao_falha_fechada() {
    let ler = |url: Option<&str>, email: Option<&str>, dados: Option<&str>| {
        ler_config_auth(
            &|k| match k {
                "TAREFAS_REMOTO_URL_PUBLICA" => url.map(str::to_string),
                "TAREFAS_REMOTO_EMAIL_PERMITIDO" => email.map(str::to_string),
                "TAREFAS_REMOTO_DADOS" => dados.map(str::to_string),
                _ => None,
            },
            3020,
        )
    };
    let c = ler(Some("https://Tarefas.Exemplo.test/"), Some(" a@b.co "), Some("x")).unwrap();
    assert_eq!(c.url_publica, "https://tarefas.exemplo.test");
    assert_eq!(c.url_recurso, "https://tarefas.exemplo.test/mcp");
    assert_eq!(c.redirect_uri_google, "https://tarefas.exemplo.test/oauth/google/callback");
    assert_eq!(c.redirect_uris_claude, [REDIRECT_CLAUDE]);
    assert_eq!(c.email_permitido, "a@b.co");
    assert!(c.caminho_oauth_db.is_absolute() && c.caminho_oauth_db.ends_with("oauth.db"));
    assert_eq!(ler(None, Some("a@b.co"), Some("x")).unwrap().url_publica, "http://localhost:3020");
    for url in [
        "http://tarefas.exemplo.test",
        "http://[::1]:3020",
        "ftp://localhost",
        "https://x.test/caminho",
        "https://x.test/?a=1",
        "https://x.test/#f",
        "nada",
    ] {
        assert!(ler(Some(url), Some("a@b.co"), Some("x")).is_err(), "{url}");
    }
    for email in ["", "a", "a@b", "a@.c", "a@b.", "a b@c.de", "a@@b.co"] {
        assert!(ler(None, Some(email), Some("x")).is_err(), "{email}");
    }
    assert!(ler(None, None, Some("x")).is_err());
    assert!(ler(None, Some("a@b.co"), None).is_err());
    assert!(ler(None, Some("a@b.co"), Some("")).is_err());
    assert!(ler_credenciais_google(&|_| None).is_err());
    assert!(ler_credenciais_google(&|_| Some(String::new())).is_err());
}

#[test]
fn binario_recusa_argumento_estranho_e_gera_o_cliente_uma_vez() {
    let exe = env!("CARGO_BIN_EXE_tarefas-mcp-remoto");
    let rodar = |args: &[&str], dados: Option<&std::path::Path>| {
        let mut c = std::process::Command::new(exe);
        c.args(args).env_remove("TAREFAS_REMOTO_DADOS");
        if let Some(d) = dados {
            c.env("TAREFAS_REMOTO_DADOS", d);
        }
        c.output().unwrap()
    };
    let dir = pasta("binario");
    for args in [&["--sem-auth"][..], &["servir"], &["gerar-cliente", "x"]] {
        assert_eq!(rodar(args, Some(&dir)).status.code(), Some(2), "{args:?}");
    }
    assert!(!dir.join("oauth.db").exists());
    assert_eq!(rodar(&["gerar-cliente"], None).status.code(), Some(1));
    let ok = rodar(&["gerar-cliente"], Some(&dir));
    assert_eq!(ok.status.code(), Some(0));
    let tela = String::from_utf8_lossy(&ok.stdout).into_owned();
    let arquivo = std::fs::read_to_string(dir.join("cliente-claude.txt")).unwrap();
    for linha in arquivo.lines().filter(|l| l.starts_with("client_")) {
        assert!(tela.contains(linha.split_whitespace().nth(1).unwrap()), "a tela mostra os mesmos valores");
    }
    assert_eq!(rodar(&["gerar-cliente"], Some(&dir)).status.code(), Some(1));
    assert_eq!(std::fs::read_to_string(dir.join("cliente-claude.txt")).unwrap(), arquivo);
    std::fs::remove_file(dir.join("cliente-claude.txt")).unwrap();
    // cliente já gravado no oauth.db: recusa mesmo sem a cópia, e não cria arquivo novo
    assert_eq!(rodar(&["gerar-cliente"], Some(&dir)).status.code(), Some(1));
    assert!(!dir.join("cliente-claude.txt").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[tokio::test]
async fn state_e_code_challenge_tem_tamanho_limitado() {
    let a = levantar("tamanhos").await;
    let (_, challenge) = novo_par();

    let no_limite = "s".repeat(1024);
    let r = a.authorize(&a.pedido(&challenge, &no_limite)).await;
    assert!(r.status == 302 && r.location().starts_with("https://google.invalid/"));
    // acima do limite: nem em bytes (513 caracteres de 2 bytes), e o state não volta
    for grande in ["s".repeat(1025), "é".repeat(513)] {
        let r = a.authorize(&a.pedido(&challenge, &grande)).await;
        assert_eq!(param(r.location(), "error").as_deref(), Some("invalid_request"));
        assert!(param(r.location(), "state").is_none());
        assert!(r.cabecalho("set-cookie").is_empty());
    }

    let curto = &challenge[..42];
    let longo = format!("{challenge}a");
    let enorme = "a".repeat(20_000);
    for ruim in ["", curto, &longo, &enorme, &format!("{curto}="), &format!("{curto}+"), &format!("{curto}/")] {
        let r = a.authorize(&a.pedido(ruim, "s")).await;
        assert_eq!(param(r.location(), "error").as_deref(), Some("invalid_request"), "challenge de {} bytes", ruim.len());
        assert!(r.cabecalho("set-cookie").is_empty());
    }

    // escopo repetido não engorda a linha
    let repetido = "offline_access ".repeat(2000);
    let r = a.authorize(&com(&a.pedido(&challenge, "s"), &[("scope", &repetido)])).await;
    let estado = param(r.location(), "state").unwrap();
    let (_, pedido, _) = a.armazem.consumir_estado_google(&estado).await.unwrap().unwrap();
    assert_eq!(pedido.scopes, ["offline_access"]);
    a.derrubar().await;
}

#[tokio::test]
async fn teto_de_logins_pendentes_recusa_o_novo_sem_apagar_os_antigos() {
    let a = levantar("teto").await;
    let (_, challenge) = novo_par();
    let r = a.authorize(&a.pedido(&challenge, "primeiro")).await;
    let em_andamento = param(r.location(), "state").unwrap();

    let pedido = PedidoClaude {
        client_id: a.client_id.clone(),
        redirect_uri: REDIRECT_CLAUDE.into(),
        code_challenge: challenge.clone(),
        state_claude: None,
        resource: None,
        scopes: vec![],
    };
    for i in 1..TETO_ESTADOS_GOOGLE {
        assert!(a.armazem.guardar_estado_google(&format!("e{i}"), "n", &pedido).await.unwrap());
    }
    assert!(!a.armazem.guardar_estado_google("um-a-mais", "n", &pedido).await.unwrap());
    assert!(a.armazem.consumir_estado_google("um-a-mais").await.unwrap().is_none());

    let r = a.authorize(&a.pedido(&challenge, "s")).await;
    assert_eq!(sem_query(r.location()), REDIRECT_CLAUDE);
    assert_eq!(param(r.location(), "error").as_deref(), Some("temporarily_unavailable"));
    assert_eq!(param(r.location(), "state").as_deref(), Some("s"));
    assert!(r.cabecalho("set-cookie").is_empty());

    // o login que já estava em andamento conclui e libera uma vaga
    a.google.liberar("g", Some((EMAIL.into(), true)));
    let r = a.callback("g", &em_andamento, Some(&em_andamento)).await;
    assert!(param(r.location(), "code").is_some());
    let r = a.authorize(&a.pedido(&challenge, "s")).await;
    assert!(r.location().starts_with("https://google.invalid/"));
    assert!(a.authorize(&a.pedido(&challenge, "s")).await.location().contains("temporarily_unavailable"));

    // vencidos saem antes da contagem
    a.avancar(11 * 60);
    let r = a.authorize(&a.pedido(&challenge, "s")).await;
    assert!(r.location().starts_with("https://google.invalid/"));
    a.derrubar().await;
}

async fn sql(a: &Ambiente, comando: &str) -> i64 {
    let p = sqlx::SqlitePool::connect_with(sqlx::sqlite::SqliteConnectOptions::new().filename(a.dir.join("oauth.db")))
        .await
        .unwrap();
    let n: Option<(i64,)> = sqlx::query_as(comando).fetch_optional(&p).await.unwrap();
    p.close().await;
    n.map_or(0, |v| v.0)
}

const DIA: i64 = 24 * 60 * 60;

#[tokio::test]
async fn familia_de_tokens_acaba_90_dias_depois_do_login() {
    let a = levantar("familia").await;
    let (verifier, challenge) = novo_par();
    let code = a.ate_callback(&challenge, None).await.code.unwrap();
    a.avancar(4 * 60); // a troca vem depois: o prazo conta do login, não dela
    let t = a.trocar(&code, &verifier, &[]).await;
    let mut rt = t.texto_de("refresh_token");
    let mut passado = 4 * 60;
    for dia in [29, 58, 87] {
        a.avancar(dia * DIA - passado);
        passado = dia * DIA;
        let r = a.renovar(&rt).await;
        assert_eq!((r.status, r.json["expires_in"].as_i64()), (200, Some(3600)), "dia {dia}");
        rt = r.texto_de("refresh_token");
    }
    // a 10 minutos do fim: o acesso sai cortado
    a.avancar(TTL_FAMILIA_S - 600 - passado);
    let r = a.renovar(&rt).await;
    assert_eq!((r.status, r.json["expires_in"].as_i64()), (200, Some(600)));
    let (acesso, rt) = (r.texto_de("access_token"), r.texto_de("refresh_token"));
    a.avancar(599);
    assert_eq!(a.usar_mcp(Some(&acesso)).await.status, 200);
    a.avancar(1);
    assert_eq!(a.usar_mcp(Some(&acesso)).await.status, 401, "não vale além da família");
    assert!(sql(&a, "SELECT COUNT(*) FROM acesso WHERE revogado = 0").await > 0);
    let r = a.renovar(&rt).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_grant"));
    for tabela in ["acesso", "renovacao"] {
        assert_eq!(sql(&a, &format!("SELECT COUNT(*) FROM {tabela} WHERE revogado = 0")).await, 0, "{tabela}");
    }
    a.derrubar().await;
}

#[tokio::test]
async fn sem_o_prazo_da_familia_nada_vale() {
    let a = levantar("sem-prazo").await;
    let s = a.entrar().await;
    sql(&a, "UPDATE acesso SET limite_familia = NULL").await;
    sql(&a, "UPDATE renovacao SET limite_familia = NULL").await;
    assert_eq!(a.usar_mcp(Some(&s.acesso)).await.status, 401);
    let r = a.renovar(&s.renovacao).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_grant"));
    assert_eq!(sql(&a, "SELECT COUNT(*) FROM renovacao WHERE revogado = 0").await, 0);
    let (verifier, challenge) = novo_par();
    let code = a.ate_callback(&challenge, None).await.code.unwrap();
    sql(&a, "UPDATE codigo SET limite_familia = NULL").await;
    let r = a.trocar(&code, &verifier, &[]).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_grant"));
    a.derrubar().await;
}

fn revogar_pelo_binario(dados: Option<&std::path::Path>) -> std::process::Output {
    let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_tarefas-mcp-remoto"));
    c.arg("revogar-tudo").env_remove("TAREFAS_REMOTO_DADOS");
    if let Some(d) = dados {
        c.env("TAREFAS_REMOTO_DADOS", d);
    }
    c.output().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn revogar_tudo_por_outro_processo_com_o_servidor_no_ar() {
    let a = levantar("revogar").await;
    // o binário usa o relógio do sistema: o servidor de teste passa a usar a mesma hora
    a.agora.store(chrono::Utc::now().timestamp(), Ordering::SeqCst);
    let s = a.entrar().await;
    let (verifier, challenge) = novo_par();
    let codigo_pendente = a.ate_callback(&challenge, None).await.code.unwrap();
    let r = a.authorize(&a.pedido(&challenge, "s")).await;
    let pendente = param(r.location(), "state").unwrap();
    assert_eq!(a.usar_mcp(Some(&s.acesso)).await.status, 200);

    let saida = revogar_pelo_binario(Some(&a.dir));
    assert_eq!(saida.status.code(), Some(0), "{}", String::from_utf8_lossy(&saida.stderr));
    let tela = String::from_utf8_lossy(&saida.stdout);
    assert!(
        tela.contains("1 tokens de acesso, 1 de renovação, 1 códigos pendentes e 1 logins pendentes"),
        "{tela}"
    );

    assert_eq!(a.usar_mcp(Some(&s.acesso)).await.status, 401);
    let r = a.renovar(&s.renovacao).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_grant"));
    let r = a.trocar(&codigo_pendente, &verifier, &[]).await;
    assert_eq!((r.status, r.erro()), (400, "invalid_grant"));
    a.google.liberar("g", Some((EMAIL.into(), true)));
    let r = a.callback("g", &pendente, Some(&pendente)).await;
    assert_eq!((r.status, r.location()), (400, ""));
    // o cliente continua: dá para entrar de novo
    let novo = a.entrar().await;
    assert_eq!(a.usar_mcp(Some(&novo.acesso)).await.status, 200);
    a.derrubar().await;
}

#[tokio::test]
async fn login_consumido_antes_do_revogar_tudo_nao_emite_codigo() {
    let a = levantar("meio").await;
    let (_, challenge) = novo_par();
    let r = a.authorize(&a.pedido(&challenge, "s")).await;
    let estado = param(r.location(), "state").unwrap();
    let (_, pedido, geracao) = a.armazem.consumir_estado_google(&estado).await.unwrap().unwrap();
    a.armazem.revogar_tudo().await.unwrap(); // enquanto o Google ainda responde
    assert!(a.armazem.emitir_codigo(&pedido, geracao).await.unwrap().is_none());
    a.derrubar().await;
}

#[test]
fn revogar_tudo_sem_pasta_ou_banco_nao_cria_nada() {
    let dir = pasta("revogar-vazio");
    let falta = dir.join("nao-existe");
    for (dados, trecho) in [(None, "TAREFAS_REMOTO_DADOS"), (Some(falta.as_path()), "não existe"), (Some(dir.as_path()), "Não há oauth.db")] {
        let r = revogar_pelo_binario(dados);
        assert_eq!(r.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&r.stderr).contains(trecho), "{trecho}");
    }
    assert!(!falta.exists() && std::fs::read_dir(&dir).unwrap().next().is_none());
    // arquivo que não é um armazém: erro, sem criar tabela nele
    std::fs::write(dir.join("oauth.db"), b"").unwrap();
    assert_eq!(revogar_pelo_binario(Some(&dir)).status.code(), Some(1));
    assert_eq!(std::fs::metadata(dir.join("oauth.db")).unwrap().len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
