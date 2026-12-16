use std::ffi::OsString;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

const ROOT: &str = match option_env!("RUST_ANYTHING_REPO") {
    Some(root) => root,
    None => concat!(env!("CARGO_MANIFEST_DIR"), "/../.."),
};
const RUN: &[&str] = &["node", "server.mjs", "-p", "{port}"];
const FALLBACK_LOG: &str = "RUST_ANYTHING_FALLBACK_LOG";
const READY: Option<&str> = Some("GET /api/goals");

fn resolve(word: &str, port: u16) -> OsString {
    let word = word.replace("{port}", &port.to_string());
    if word.starts_with('-') {
        return word.into();
    }
    let path = Path::new(ROOT).join(&word);
    let looks_like_path = word.contains('/') || word.contains('\\') || path.is_file();
    if looks_like_path && path.exists() {
        return std::path::absolute(&path).unwrap_or(path).into_os_string();
    }
    word.into()
}

fn log() -> Option<std::fs::File> {
    let path = std::env::var_os(FALLBACK_LOG)?;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()
}

/// Tells `rust-anything app replay` this build counts its fallbacks, even when it makes none.
pub fn report_fallbacks() {
    let _ = log();
}

/// The original server, started on a free port of its own.
#[derive(Clone)]
pub struct Original {
    base: String,
    client: reqwest::Client,
    child: Arc<Mutex<Option<Child>>>,
}

impl Original {
    pub async fn start() -> Self {
        // F7: sem Node, nada e iniciado e o `proxy` responde sozinho.
        if crate::sem_node::ligado() {
            assert!(
                std::env::var("RUST_ANYTHING_UNIT_TAREFAS_API").is_err(),
                "TAREFAS_SEM_NODE=1 nao aceita devolver rotas ao Node"
            );
            assert!(
                std::env::var_os("TAREFAS_ESTATICO").is_some_and(|v| !v.is_empty()),
                "TAREFAS_SEM_NODE=1 exige TAREFAS_ESTATICO"
            );
            return Original {
                base: String::new(),
                client: reqwest::Client::new(),
                child: Arc::new(Mutex::new(None)),
            };
        }
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .expect("a free port");
        let (program, rest) = RUN.split_first().expect("the original's command");
        let mut child = Command::new(resolve(program, port))
            .args(rest.iter().map(|w| resolve(w, port)))
            .args(std::env::args_os().skip(1))
            .current_dir(ROOT)
            .env("PORT", port.to_string())
            .env_remove(FALLBACK_LOG)
            .stdin(Stdio::null())
            .spawn()
            .expect("starting the original");
        prender_ao_job(&child);
        let deadline = Instant::now().checked_add(Duration::from_secs(120));
        let client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("an HTTP client");
        loop {
            // Each attempt gets only the budget that is left, so a connect that never answers
            // still honours `--ready-timeout`.
            let left = deadline.map_or(Duration::from_secs(5), |d| {
                d.saturating_duration_since(Instant::now())
                    .min(Duration::from_secs(5))
            });
            let up = if let Some(request) = READY {
                // A framework opens the port before its routes answer, so the configured request
                // has to succeed: an open port alone is not ready.
                let (method, path) = request.split_once(' ').unwrap_or(("GET", request));
                let method =
                    reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
                let url = format!("http://127.0.0.1:{port}{path}");
                left > Duration::ZERO
                    && tokio::time::timeout(left, client.request(method, url).send())
                        .await
                        .is_ok_and(|r| r.is_ok_and(|resp| resp.status().is_success()))
            } else {
                left > Duration::ZERO
                    && tokio::time::timeout(
                        left,
                        tokio::net::TcpStream::connect(("127.0.0.1", port)),
                    )
                    .await
                    .is_ok_and(|r| r.is_ok())
            };
            if up {
                break;
            }
            if let Ok(Some(status)) = child.try_wait() {
                panic!("the original exited ({status}) before listening on port {port}");
            }
            if !deadline.is_none_or(|d| Instant::now() < d) {
                // Dropping a `Child` neither kills nor reaps it, and `Original` is not built yet,
                // so the server has to be stopped here.
                let _ = child.kill();
                let _ = child.wait();
                panic!("the original did not listen on port {port}");
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Original {
            base: format!("http://127.0.0.1:{port}"),
            client,
            child: Arc::new(Mutex::new(Some(child))),
        }
    }

    pub fn stop(&self) {
        if let Ok(mut slot) = self.child.lock()
            && let Some(mut child) = slot.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// O cabeçalho `allow` da resposta do original, guardado como extensão.
///
/// Projeto Tarefas, F3: o `wire` gera `get(rota).fallback(proxy)`, e o
/// `MethodRouter` do axum põe `allow: GET,HEAD` na resposta do fallback. Num
/// POST/PATCH repassado ao Node, isso cria um cabeçalho que o Node não mandou.
#[derive(Clone)]
pub struct AllowDoOriginal(pub Option<header::HeaderValue>);

/// Camada externa (em `main.rs`): resposta que veio do original volta com o
/// `allow` exatamente como o original mandou.
pub async fn restaurar_allow(mut response: Response) -> Response {
    if let Some(AllowDoOriginal(allow)) = response.extensions_mut().remove::<AllowDoOriginal>() {
        match allow {
            Some(v) => {
                response.headers_mut().insert(header::ALLOW, v);
            }
            None => {
                response.headers_mut().remove(header::ALLOW);
            }
        }
    }
    response
}

/// Sends the request to the original and passes its answer through. Each call is one fallback.
pub async fn proxy(State(original): State<Original>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let target = parts
        .uri
        .path_and_query()
        .map_or("/", |p| p.as_str())
        .to_string();
    if let Some(mut file) = log() {
        let _ = writeln!(file, "{} {target}", parts.method);
    }
    if original.base.is_empty() {
        let (response, allow) = crate::sem_node::responder(&parts.method, parts.uri.path(), &parts.headers);
        let mut response = response;
        response.extensions_mut().insert(AllowDoOriginal(allow));
        return response;
    }
    let Ok(body) = axum::body::to_bytes(body, 64 * 1024 * 1024).await else {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "front door: request body too large or unreadable",
        )
            .into_response();
    };
    let mut request = original
        .client
        .request(parts.method, format!("{}{target}", original.base))
        .body(body);
    let conn_headers: Vec<String> = parts
        .headers
        .get_all(header::CONNECTION)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|s| s.split(','))
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    for (name, value) in &parts.headers {
        let lower = name.as_str().to_ascii_lowercase();
        let hop = matches!(
            lower.as_str(),
            "host"
                | "connection"
                | "keep-alive"
                | "proxy-connection"
                | "proxy-authenticate"
                | "proxy-authorization"
                | "te"
                | "trailer"
                | "transfer-encoding"
                | "upgrade"
                | "content-length"
        ) || conn_headers.iter().any(|h| h == &lower);
        if !hop {
            request = request.header(name, value);
        }
    }
    match request.send().await {
        Ok(answer) => {
            let answer_allow = answer.headers().get(header::ALLOW).cloned();
            let mut response = Response::builder().status(answer.status());
            for (name, value) in answer.headers() {
                if name != header::TRANSFER_ENCODING && name != header::CONNECTION {
                    response = response.header(name, value);
                }
            }
            let Ok(body) = answer.bytes().await else {
                return (
                    StatusCode::BAD_GATEWAY,
                    "front door: failed reading response from original",
                )
                    .into_response();
            };
            // O `allow` que o original mandou (ou nenhum): `restaurar_allow` repõe
            // este valor depois que o `MethodRouter` do axum acrescenta o dele.
            let allow = AllowDoOriginal(answer_allow);
            response
                .extension(allow)
                .body(Body::from(body))
                .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            format!("front door: the original did not answer: {e}"),
        )
            .into_response(),
    }
}

/// Ctrl-C or SIGTERM: stop taking requests and finish the open ones.
pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("a SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Projeto Rust (30/11/2026): põe o Node num Job Object com
/// `KILL_ON_JOB_CLOSE`. Se este processo morre à força (Stop-Process, queda),
/// o Windows fecha o handle do job e mata o Node junto; sem isso o Node fica
/// órfão na porta interna, com o banco aberto (visto no ensaio da troca da 3010).
/// O handle fica aberto de propósito até o fim do processo.
/// `SILENT_BREAKAWAY_OK`: só o Node entra no job. O que ele abre (janelas do
/// Claude) fica de fora; sem isso, parar o servidor fechava essas janelas
/// (02/12 às 09h59; reprodução em `rust/f7/job-teste.ps1`).
#[cfg(windows)]
fn prender_ao_job(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectExtendedLimitInformation, SetInformationJobObject,
    };
    // SAFETY: chamadas Win32 com ponteiros válidos; a estrutura vive na pilha
    // durante a chamada, e o handle do filho pertence ao `Child` ainda vivo.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            eprintln!("aviso: job object nao criado; o Node pode ficar orfao");
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK;
        let ok_info = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const info).cast(),
            u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()).unwrap_or(0),
        );
        let ok_assign = AssignProcessToJobObject(job, child.as_raw_handle().cast());
        if ok_info == 0 || ok_assign == 0 {
            eprintln!("aviso: Node fora do job object; ele pode ficar orfao");
        }
    }
}

#[cfg(not(windows))]
fn prender_ao_job(_child: &Child) {}

/// Projeto Tarefas, F3 fatia 5: caminho com `%` malformado (`%` sem dois
/// dígitos hex, ou bytes decodificados que não formam UTF-8) vai direto ao
/// original. O Next recusa esse caminho com a página HTML de 400 (o
/// `decodeURIComponent` dele falha); a cola do `wire` decodificaria com perda e
/// a rota em Rust responderia outra coisa (ex.: `/api/objetivos/%FF` daria 404).
pub fn caminho_malformado(path: &str) -> bool {
    let bytes = path.as_bytes();
    let mut decodificado = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        if b == b'%' {
            let hex = |at: usize| bytes.get(at).and_then(|c| char::from(*c).to_digit(16));
            let (Some(alto), Some(baixo)) = (hex(i + 1), hex(i + 2)) else {
                return true;
            };
            decodificado.push(u8::try_from(alto * 16 + baixo).unwrap_or(0));
            i += 3;
        } else {
            decodificado.push(b);
            i += 1;
        }
    }
    std::str::from_utf8(&decodificado).is_err()
}

/// Camada (em `main.rs`) que desvia ao original os caminhos de `caminho_malformado`.
pub async fn desviar_malformado(
    State(original): State<Original>,
    req: Request,
    next: axum::middleware::Next,
) -> Response {
    if caminho_malformado(req.uri().path()) {
        return proxy(State(original), req).await;
    }
    next.run(req).await
}
