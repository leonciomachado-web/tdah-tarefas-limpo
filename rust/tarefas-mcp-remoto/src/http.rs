//! Servidor HTTP do conector remoto: Streamable HTTP sem sessão, JSON-RPC escrito à mão.
//!
//! No `/mcp`, só `POST` faz trabalho, sempre atrás do `VerificadorToken` (o real está em `oauth.rs`).
//! `rotas_com_oauth` acrescenta as rotas do OAuth.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderValue, Method, Request, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::abrir::{self, Abrir};
use crate::ferramentas::{self, Contexto, NOME_SERVIDOR, VERSAO_SERVIDOR};
use crate::oauth::{self, OAuth};

const VERSOES: [&str; 5] = ["2024-10-07", "2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"];
const VERSAO_PADRAO: &str = "2025-11-25";
const LIMITE_CORPO: usize = 1024 * 1024;

pub type FuturoBool<'a> = Pin<Box<dyn Future<Output = bool> + Send + 'a>>;

pub trait VerificadorToken: Send + Sync {
    fn verificar<'a>(&'a self, token: &'a str) -> FuturoBool<'a>;
}

pub struct Estado {
    pub ctx: Contexto,
    pub hosts: Vec<String>,
    /// Base pública sem barra final, ex.: `https://tarefas.example.com`.
    pub url_publica: String,
    pub verificador: Arc<dyn VerificadorToken>,
}

pub fn rotas(estado: Arc<Estado>) -> Router {
    Router::new().fallback(tratar).with_state(estado)
}

pub(crate) fn json_resp(status: StatusCode, v: Value) -> Response {
    let mut r = (status, v.to_string()).into_response();
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    r
}

fn erro_rpc(status: StatusCode, codigo: i64, msg: &str) -> Response {
    json_resp(status, json!({"jsonrpc": "2.0", "error": {"code": codigo, "message": msg}, "id": null}))
}

fn host_ok(estado: &Estado, req: &Request<Body>) -> bool {
    let Some(h) = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()) else { return false };
    let h = h.to_lowercase();
    let nome = if h.starts_with('[') {
        h.find(']').map_or(h.as_str(), |i| &h[..=i])
    } else {
        h.split(':').next().unwrap_or("")
    };
    estado.hosts.iter().any(|p| p == nome)
}

fn nao_autorizado(estado: &Estado, token_presente: bool) -> Response {
    let meta = format!("resource_metadata=\"{}/.well-known/oauth-protected-resource/mcp\"", estado.url_publica);
    let (cab, corpo) = if token_presente {
        (
            format!("Bearer error=\"invalid_token\", error_description=\"Token invalido ou expirado.\", {meta}"),
            json!({"error": "invalid_token", "error_description": "Token inválido ou expirado."}),
        )
    } else {
        (
            format!("Bearer {meta}"),
            json!({"error": "invalid_token", "error_description": "Token ausente."}),
        )
    };
    let mut r = json_resp(StatusCode::UNAUTHORIZED, corpo);
    if let Ok(v) = HeaderValue::from_str(&cab) {
        r.headers_mut().insert(header::WWW_AUTHENTICATE, v);
    }
    r
}

fn token_do_cabecalho(req: &Request<Body>) -> Option<String> {
    let v = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let (esq, tok) = v.split_once(' ')?;
    (esq.eq_ignore_ascii_case("bearer") && !tok.trim().is_empty()).then(|| tok.trim().to_string())
}

type EstadoComOauth = (Arc<Estado>, Arc<OAuth>, Option<Arc<Abrir>>);

/// `abrir: None` = a página de abrir sessão não existe (404).
pub fn rotas_com_oauth(estado: Arc<Estado>, oauth: Arc<OAuth>, abrir: Option<Arc<Abrir>>) -> Router {
    Router::new().fallback(tratar_com_oauth).with_state((estado, oauth, abrir))
}

async fn tratar_com_oauth(
    State((estado, oauth, pagina)): State<EstadoComOauth>,
    mut req: Request<Body>,
) -> Response {
    // O Host vale para todas as rotas, antes de qualquer outra coisa.
    if !host_ok(&estado, &req) {
        return host_recusado();
    }
    if let Some(a) = &pagina {
        match abrir::despachar(a, req).await {
            Ok(r) => return r,
            Err(devolvido) => req = devolvido,
        }
    }
    match oauth::despachar(&oauth, req).await {
        Ok(r) => r,
        Err(req) => tratar_mcp(&estado, req).await,
    }
}

fn host_recusado() -> Response {
    erro_rpc(StatusCode::FORBIDDEN, -32000, "Host não permitido.")
}

async fn tratar(State(estado): State<Arc<Estado>>, req: Request<Body>) -> Response {
    if !host_ok(&estado, &req) {
        return host_recusado();
    }
    tratar_mcp(&estado, req).await
}

async fn tratar_mcp(estado: &Estado, req: Request<Body>) -> Response {
    if req.uri().path() != "/mcp" {
        return json_resp(StatusCode::NOT_FOUND, json!({"erro": "Não encontrado."}));
    }
    // Token: antes de qualquer método.
    let token = token_do_cabecalho(&req);
    match &token {
        Some(t) if estado.verificador.verificar(t).await => {}
        _ => return nao_autorizado(estado, token.is_some()),
    }
    if req.method() != Method::POST {
        let mut r = erro_rpc(StatusCode::METHOD_NOT_ALLOWED, -32000, "Método não permitido.");
        r.headers_mut().insert(header::ALLOW, HeaderValue::from_static("POST"));
        return r;
    }
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), LIMITE_CORPO).await else {
        return erro_rpc(StatusCode::BAD_REQUEST, -32700, "Parse error");
    };
    let Ok(corpo) = serde_json::from_slice::<Value>(&bytes) else {
        return erro_rpc(StatusCode::BAD_REQUEST, -32700, "Parse error");
    };
    let lote = corpo.is_array();
    let mensagens = match corpo {
        Value::Array(v) => v,
        outro => vec![outro],
    };
    let mut respostas = vec![];
    for m in &mensagens {
        if let Some(r) = tratar_mensagem(&estado.ctx, m).await {
            respostas.push(r);
        }
    }
    if respostas.is_empty() {
        return StatusCode::ACCEPTED.into_response();
    }
    let saida = if lote { Value::Array(respostas) } else { respostas.remove(0) };
    json_resp(StatusCode::OK, saida)
}

fn resultado(id: &Value, r: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": r})
}
fn falha(id: &Value, codigo: i64, msg: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": codigo, "message": msg}})
}

/// `None` para notificação ou resposta (não têm retorno).
async fn tratar_mensagem(ctx: &Contexto, m: &Value) -> Option<Value> {
    let id = m.get("id").filter(|i| !i.is_null());
    let metodo = m.get("method").and_then(Value::as_str);
    let (Some(id), Some(metodo)) = (id, metodo) else {
        // Sem id: notificação ou resposta. Objeto sem método nem id: pedido inválido.
        if m.is_object() && (m.get("method").is_some() || m.get("result").is_some() || m.get("error").is_some()) {
            return None;
        }
        return Some(falha(&Value::Null, -32600, "Invalid Request"));
    };
    let params = m.get("params").cloned().unwrap_or(Value::Null);
    Some(match metodo {
        "initialize" => {
            let pedida = params.get("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let versao = if VERSOES.contains(&pedida) { pedida } else { VERSAO_PADRAO };
            resultado(
                id,
                json!({
                    "protocolVersion": versao,
                    "capabilities": {"tools": {"listChanged": true}},
                    "serverInfo": {"name": NOME_SERVIDOR, "version": VERSAO_SERVIDOR}
                }),
            )
        }
        "ping" => resultado(id, json!({})),
        "tools/list" => resultado(id, json!({"tools": ferramentas::lista_de_ferramentas()})),
        "tools/call" => {
            let Some(nome) = params.get("name").and_then(Value::as_str) else {
                return Some(falha(id, -32602, "Parâmetro name ausente."));
            };
            let conhecida = ferramentas::lista_de_ferramentas()
                .as_array()
                .is_some_and(|l| l.iter().any(|f| f.get("name").and_then(Value::as_str) == Some(nome)));
            if !conhecida {
                return Some(falha(id, -32602, &format!("Ferramenta {nome} não existe.")));
            }
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Some(falha(id, -32602, "Parâmetro arguments deve ser um objeto."));
            }
            match ferramentas::executar(ctx, nome, &args).await {
                Ok(t) => resultado(id, json!({"content": [{"type": "text", "text": t}]})),
                Err(t) => resultado(id, json!({"content": [{"type": "text", "text": t}], "isError": true})),
            }
        }
        _ => falha(id, -32601, "Method not found"),
    })
}
