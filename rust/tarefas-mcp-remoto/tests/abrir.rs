//! Página `/abrir`. Banco temporário das migrações reais, Google falso e app local falso.
//! Nenhuma sessão do Claude é aberta e a porta 3010 nunca é chamada.

use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use axum::http::HeaderMap;
use tarefas_mcp_remoto::abrir::{ABERTURAS_POR_HORA, Abrir, COOKIE_LOGIN, COOKIE_SESSAO, LOGINS_POR_IP};
use tarefas_mcp_remoto::armazem::{Armazem, Relogio, aleatorio};
use tarefas_mcp_remoto::config::ler_config_auth;
use tarefas_mcp_remoto::ferramentas::Contexto;
use tarefas_mcp_remoto::identidade::{FuturoIdentidade, Identidade, IdentidadeConfirmada};
use tarefas_mcp_remoto::oauth::montar_com_abrir;
use url::Url;

const EMAIL: &str = "dono@exemplo.invalid";

/// O código é o próprio e-mail; `nv:` = não verificado; `falha` = o Google recusou.
struct GoogleFalso;
impl Identidade for GoogleFalso {
    fn url_de_login(&self, estado: &str, nonce: &str) -> String {
        format!("https://google.invalid/auth?state={estado}&nonce={nonce}")
    }
    fn confirmar<'a>(&'a self, codigo: &'a str, _nonce: &'a str) -> FuturoIdentidade<'a> {
        Box::pin(async move {
            if codigo == "falha" {
                return Err("falha simulada".into());
            }
            let (email, ok) = codigo.strip_prefix("nv:").map_or((codigo, true), |e| (e, false));
            Ok(IdentidadeConfirmada { email: email.into(), email_verificado: ok })
        })
    }
}

type Pedidos = Arc<Mutex<Vec<(String, String)>>>;

struct Amb {
    base: String,
    publica: String,
    http: reqwest::Client,
    armazem: Arc<Armazem>,
    agora: Arc<AtomicI64>,
    pedidos: Pedidos,
    falhar: Arc<Mutex<bool>>,
    pool: sqlx::SqlitePool,
}

struct Resp {
    status: u16,
    h: reqwest::header::HeaderMap,
    texto: String,
}
impl Resp {
    fn cab(&self, n: &str) -> &str {
        self.h.get(n).and_then(|v| v.to_str().ok()).unwrap_or("")
    }
    fn cookie(&self, nome: &str) -> Option<String> {
        self.h.get_all("set-cookie").iter().filter_map(|v| v.to_str().ok()).find_map(|c| {
            let (k, v) = c.split(';').next()?.split_once('=')?;
            (k == nome && !v.is_empty()).then(|| v.to_string())
        })
    }
}

async fn banco(dir: &std::path::Path) -> sqlx::SqlitePool {
    let raiz = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut dirs: Vec<_> = std::fs::read_dir(raiz).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
    dirs.sort();
    let sql: String = dirs.iter().map(|d| std::fs::read_to_string(d.join("migration.sql")).unwrap() + "\n").collect();
    let caminho = dir.join("t.db");
    std::fs::File::create(&caminho).unwrap();
    let p = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    sqlx::raw_sql(&sql).execute(&p).await.unwrap();
    for (id, titulo, ws, status, pasta) in [
        ("boa", "Rever <b>relatório</b> & \"cia\"", "produtos", "todo", Some("E:\\work\\segredo-da-pasta")),
        ("feita", "Feita", "produtos", "done", Some("E:\\work")),
        ("sempasta", "Sem pasta", "produtos", "todo", None),
        ("vetada", "Vetada", "financas", "todo", Some("E:\\work")),
    ] {
        sqlx::query(r#"INSERT INTO "Task" ("id","title","workspace","status","order","sourcePath","description","createdAt","updatedAt") VALUES (?,?,?,?,0,?,'linha 1
<script>x</script> FIM',1,1)"#)
            .bind(id).bind(titulo).bind(ws).bind(status).bind(pasta).execute(&p).await.unwrap();
    }
    p
}

async fn subir(ligada: bool) -> Amb {
    let dir = std::env::temp_dir().join(format!("abrir-teste-{}-{}", std::process::id(), aleatorio(6)));
    std::fs::create_dir_all(&dir).unwrap();
    let (pedidos, falhar): (Pedidos, _) = (Arc::default(), Arc::new(Mutex::new(false)));
    let app = {
        let (p, f) = (pedidos.clone(), falhar.clone());
        axum::Router::new().route("/api/abrir-claude", axum::routing::post(move |h: HeaderMap, corpo: String| async move {
            p.lock().unwrap().push((h["origin"].to_str().unwrap().into(), corpo));
            if *f.lock().unwrap() {
                (axum::http::StatusCode::BAD_REQUEST, "{\"error\":\"caminho não existe: E:\\\\segredo\"}")
            } else {
                (axum::http::StatusCode::OK, "{\"ok\":true}")
            }
        }))
    };
    let l_app = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let app_local = format!("http://{}", l_app.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l_app, app).await.unwrap() });

    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let porta = l.local_addr().unwrap().port();
    let d = dir.to_string_lossy().into_owned();
    let auth = ler_config_auth(&move |k| match k {
        "TAREFAS_REMOTO_EMAIL_PERMITIDO" => Some(EMAIL.into()),
        "TAREFAS_REMOTO_DADOS" => Some(d.clone()),
        _ => None,
    }, porta).unwrap();
    let agora = Arc::new(AtomicI64::new(1_800_000_000));
    let relogio: Relogio = { let a = agora.clone(); Arc::new(move || a.load(Ordering::SeqCst)) };
    let armazem = Arc::new(Armazem::abrir(&auth.caminho_oauth_db, relogio.clone()).await.unwrap());
    let pool = banco(&dir).await;
    let ctx = Contexto { pool: pool.clone(), permitidos: vec!["produtos".into()] };
    let google = Arc::new(GoogleFalso);
    let abrir = ligada.then(|| Arc::new(Abrir::novo(ctx.clone(), armazem.clone(), google.clone(), EMAIL.into(), auth.url_publica.clone(), app_local, relogio).unwrap()));
    let r = montar_com_abrir(ctx, vec!["127.0.0.1".into()], &auth, armazem.clone(), google, abrir);
    tokio::spawn(async move { axum::serve(l, r.into_make_service_with_connect_info::<std::net::SocketAddr>()).await.unwrap() });
    Amb {
        base: format!("http://127.0.0.1:{porta}"),
        publica: auth.url_publica,
        http: reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).no_proxy().build().unwrap(),
        armazem, agora, pedidos, falhar, pool,
    }
}

impl Amb {
    async fn mandar(&self, b: reqwest::RequestBuilder) -> Resp {
        let r = b.send().await.unwrap();
        Resp { status: r.status().as_u16(), h: r.headers().clone(), texto: r.text().await.unwrap() }
    }
    async fn get(&self, caminho: &str, cookie: &str) -> Resp {
        self.mandar(self.http.get(format!("{}{caminho}", self.base)).header("cookie", cookie)).await
    }
    async fn post(&self, cookie: &str, origem: Option<&str>, corpo: String) -> Resp {
        let mut b = self.http.post(format!("{}/abrir", self.base)).header("cookie", cookie).header("content-type", "application/x-www-form-urlencoded");
        if let Some(o) = origem {
            b = b.header("origin", o);
        }
        self.mandar(b.body(corpo)).await
    }
    /// (state, cookie do login)
    async fn comecar(&self, id: &str) -> (String, String) {
        let r = self.get(&format!("/abrir?id={id}"), "").await;
        assert_eq!(r.status, 302);
        let u = Url::parse(r.cab("location")).unwrap();
        assert_eq!(u.host_str(), Some("google.invalid"));
        let estado = u.query_pairs().find(|(k, _)| k == "state").unwrap().1.into_owned();
        (estado, format!("{COOKIE_LOGIN}={}", r.cookie(COOKIE_LOGIN).unwrap()))
    }
    async fn voltar(&self, estado: &str, codigo: &str, cookie: &str) -> Resp {
        self.get(&format!("/oauth/google/callback?state={estado}&code={codigo}"), cookie).await
    }
    /// (cookie da sessão, csrf)
    async fn entrar(&self) -> (String, String) {
        let (e, c) = self.comecar("boa").await;
        let r = self.voltar(&e, EMAIL, &c).await;
        assert_eq!((r.status, r.cab("location")), (303, "/abrir?id=boa"));
        let cookie = format!("{COOKIE_SESSAO}={}", r.cookie(COOKIE_SESSAO).unwrap());
        let p = self.get("/abrir?id=boa", &cookie).await;
        assert_eq!(p.status, 200);
        let oculto = |n: &str| p.texto.split(&format!("name={n} value=\"")).nth(1).unwrap().split('"').next().unwrap().to_string();
        let csrf = format!("{}&resumo={}", oculto("csrf"), oculto("resumo"));
        (cookie, csrf)
    }
    fn chamadas(&self) -> usize {
        self.pedidos.lock().unwrap().len()
    }
}

#[tokio::test]
async fn desligada_nao_existe() {
    let a = subir(false).await;
    // 404 do servidor, não a página.
    assert_eq!(a.get("/abrir?id=boa", "").await.status, 404);
    assert_eq!(a.post("", Some(&a.publica), "id=boa".into()).await.status, 404);
}

#[tokio::test]
async fn caminho_feliz() {
    let a = subir(true).await;
    let (cookie, csrf) = a.entrar().await;
    let p = a.get("/abrir?id=boa", &cookie).await;
    assert!(p.texto.contains("Rever &lt;b&gt;relatório&lt;/b&gt; &amp; &quot;cia&quot;"));
    assert!(p.texto.contains("linha 1\n&lt;script&gt;x&lt;/script&gt; FIM"), "a descrição inteira, escapada");
    assert!(p.texto.contains("E:\\work\\segredo-da-pasta") && !p.texto.contains("<script"));
    assert!(p.cab("content-security-policy").contains("default-src 'none'"));
    assert!(p.cab("content-security-policy").contains("frame-ancestors 'none'"));
    assert_eq!(p.cab("cache-control"), "no-store");
    assert_eq!(a.chamadas(), 0, "ver a página não abre nada");
    let r = a.post(&cookie, Some(&a.publica), format!("id=boa&csrf={csrf}&prompt=rm")).await;
    assert_eq!(r.status, 200, "{}", r.texto);
    let ps = a.pedidos.lock().unwrap().clone();
    assert_eq!(ps.len(), 1);
    assert_eq!(ps[0].1, r#"{"taskId":"boa"}"#, "só o id chega ao app");
    assert!(ps[0].0.starts_with("http://127.0.0.1:"));
    let corpo = format!("id=boa&csrf={csrf}");
    assert_eq!(a.post(&cookie, Some(&a.publica), corpo.clone()).await.status, 409, "toque duplo");
    assert_eq!(a.chamadas(), 1);
    a.agora.fetch_add(61, Ordering::SeqCst);
    let (x, y) = tokio::join!(a.post(&cookie, Some(&a.publica), corpo.clone()), a.post(&cookie, Some(&a.publica), corpo));
    let mut s = [x.status, y.status];
    s.sort();
    assert_eq!((s, a.chamadas()), ([200, 409], 2), "dois toques juntos");
}

#[tokio::test]
async fn sem_login_nao_diz_nem_faz_nada() {
    let a = subir(true).await;
    for id in ["boa", "naoexiste", "vetada"] {
        let r = a.get(&format!("/abrir?id={id}"), "").await;
        assert_eq!((r.status, r.texto.as_str()), (302, ""));
    }
    assert_eq!(a.post("", Some(&a.publica), "id=boa&csrf=x".into()).await.status, 401);
    assert_eq!(a.post(&format!("{COOKIE_SESSAO}=inventado"), Some(&a.publica), "id=boa&csrf=x".into()).await.status, 401);
    for ruim in ["", "?id=", "?id=a%20b", "?id=../x", "?id=a&id=b", "?id=%27%3Bcalc"] {
        assert_eq!(a.get(&format!("/abrir{ruim}"), "").await.status, 400, "{ruim}");
    }
    assert_eq!(a.chamadas(), 0);
}

#[tokio::test]
async fn login_so_da_conta_certa_e_do_mesmo_navegador() {
    let a = subir(true).await;
    for (codigo, status) in [("outra@exemplo.invalid", 403), ("nv:dono@exemplo.invalid", 403), ("falha", 502), ("", 403)] {
        let (e, c) = a.comecar("boa").await;
        let r = a.voltar(&e, codigo, &c).await;
        assert_eq!(r.status, status, "{codigo}");
        assert!(r.cookie(COOKIE_SESSAO).is_none());
    }
    let (e, c) = a.comecar("boa").await;
    assert_eq!(a.voltar(&e, EMAIL, "").await.status, 400, "outro navegador");
    assert_eq!(a.voltar(&e, EMAIL, &c).await.status, 303, "o dono ainda entra");
    assert_eq!(a.voltar(&e, EMAIL, &c).await.status, 400, "uso único");
    let (e, c) = a.comecar("boa").await;
    a.agora.fetch_add(601, Ordering::SeqCst);
    assert_eq!(a.voltar(&e, EMAIL, &c).await.status, 400, "vencido");
}

#[tokio::test]
async fn confirmacao_exige_origem_e_csrf() {
    let a = subir(true).await;
    let (cookie, csrf) = a.entrar().await;
    let (_, outro) = a.entrar().await;
    let bom = format!("id=boa&csrf={csrf}");
    for o in [None, Some("null"), Some("https://mal.invalid"), Some("http://127.0.0.1:1")] {
        assert_eq!(a.post(&cookie, o, bom.clone()).await.status, 403, "{o:?}");
    }
    for c in ["id=boa".to_string(), "id=boa&csrf=".into(), format!("id=boa&csrf={outro}"), format!("id=boa&csrf={csrf}&csrf=x")] {
        assert_eq!(a.post(&cookie, Some(&a.publica), c).await.status, 403);
    }
    assert_eq!(a.post(&cookie, Some(&a.publica), format!("id=a%3Bb&csrf={csrf}")).await.status, 400);
    assert_eq!(a.chamadas(), 0);
}

#[tokio::test]
async fn sessao_vence_e_a_revogacao_derruba() {
    let a = subir(true).await;
    let (c1, t1) = a.entrar().await;
    a.agora.fetch_add(12 * 3600 + 1, Ordering::SeqCst);
    assert_eq!(a.get("/abrir?id=boa", &c1).await.status, 302);
    assert_eq!(a.post(&c1, Some(&a.publica), format!("id=boa&csrf={t1}")).await.status, 401);
    let (c2, t2) = a.entrar().await;
    let (e, c) = a.comecar("boa").await; // login em curso quando a revogação acontece
    a.armazem.revogar_tudo().await.unwrap();
    assert_eq!(a.post(&c2, Some(&a.publica), format!("id=boa&csrf={t2}")).await.status, 401);
    let r = a.voltar(&e, EMAIL, &c).await;
    let c3 = format!("{COOKIE_SESSAO}={}", r.cookie(COOKIE_SESSAO).unwrap_or_default());
    assert_eq!(a.get("/abrir?id=boa", &c3).await.status, 302, "login de antes da revogação não vale");
    assert_eq!(a.chamadas(), 0);
}

#[tokio::test]
async fn tarefas_que_nao_abrem() {
    let a = subir(true).await;
    let (cookie, csrf) = a.entrar().await;
    for (id, status) in [("feita", 409), ("sempasta", 409), ("vetada", 404), ("naoexiste", 404)] {
        assert_eq!(a.get(&format!("/abrir?id={id}"), &cookie).await.status, status, "{id}");
        assert_eq!(a.post(&cookie, Some(&a.publica), format!("id={id}&csrf={csrf}")).await.status, status, "{id}");
    }
    assert_eq!(a.chamadas(), 0);
    *a.falhar.lock().unwrap() = true;
    let r = a.post(&cookie, Some(&a.publica), format!("id=boa&csrf={csrf}")).await;
    assert_eq!(r.status, 502);
    assert!(!r.texto.contains("segredo"), "o erro local não vaza");
}

#[tokio::test]
async fn tarefa_que_mudou_depois_de_lida_nao_abre() {
    for coluna in ["title", "description", "sourcePath"] {
        let a = subir(true).await;
        let (cookie, csrf) = a.entrar().await;
        sqlx::query(&format!(r#"UPDATE "Task" SET "{coluna}" = 'E:\work trocado' WHERE "id" = 'boa'"#)).execute(&a.pool).await.unwrap();
        assert_eq!(a.post(&cookie, Some(&a.publica), format!("id=boa&csrf={csrf}")).await.status, 409, "{coluna}");
        let so_csrf = csrf.split('&').next().unwrap();
        assert_eq!(a.post(&cookie, Some(&a.publica), format!("id=boa&csrf={so_csrf}")).await.status, 409, "sem resumo");
        assert_eq!(a.chamadas(), 0);
    }
}

#[tokio::test]
async fn inicio_de_login_tem_limite_por_ip() {
    let a = subir(true).await;
    let (cookie, _) = a.entrar().await; // gasta 1
    for _ in 1..LOGINS_POR_IP {
        assert_eq!(a.get("/abrir?id=boa", "").await.status, 302);
    }
    assert_eq!(a.get("/abrir?id=boa", "").await.status, 429);
    assert_eq!(a.get("/abrir?id=boa", &cookie).await.status, 200, "quem já entrou não é afetado");
    let r = a.mandar(a.http.get(format!("{}/abrir?id=boa", a.base)).header("cf-connecting-ip", "203.0.113.9")).await;
    assert_eq!(r.status, 302, "outro IP segue entrando");
}

#[tokio::test]
async fn teto_de_aberturas_por_hora() {
    let a = subir(true).await;
    let (cookie, csrf) = a.entrar().await;
    let corpo = format!("id=boa&csrf={csrf}");
    for _ in 0..ABERTURAS_POR_HORA {
        assert_eq!(a.post(&cookie, Some(&a.publica), corpo.clone()).await.status, 200);
        a.agora.fetch_add(61, Ordering::SeqCst);
    }
    assert_eq!(a.post(&cookie, Some(&a.publica), corpo).await.status, 429);
    assert_eq!(a.chamadas(), ABERTURAS_POR_HORA as usize);
}

#[tokio::test]
async fn a_sessao_da_pagina_nao_vale_no_conector() {
    let a = subir(true).await;
    let (cookie, _) = a.entrar().await;
    let valor = cookie.split_once('=').unwrap().1.to_string();
    let r = a.mandar(a.http.post(format!("{}/mcp", a.base)).header("cookie", &cookie).bearer_auth(valor).body("{}")).await;
    assert_eq!(r.status, 401);
    // O retorno do conector (state sem o prefixo) segue no OAuth dele.
    let r = a.voltar("abc", EMAIL, "").await;
    assert_eq!((r.status, r.cab("content-type")), (400, "text/plain; charset=utf-8"));
}
