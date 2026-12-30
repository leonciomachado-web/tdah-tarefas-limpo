//! Peças comuns às rotas de escrita: o corpo lido como o `request.json()` do Next, o guarda de
//! origem de `lib/originGuard.ts` e o nome de tipo que o zod v3 põe nas mensagens.

use std::sync::OnceLock;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use serde_json::Value;

const LIMITE_CORPO: usize = 64 * 1024 * 1024;

/// `await request.json()`: decodifica UTF-8 (tira o BOM, troca sequência inválida por U+FFFD) e
/// faz `JSON.parse`. `None` = o `catch` da rota. Limite conhecido (D5): o `JSON.parse` aceita
/// surrogate solto (`"\ud800"`) e o `serde_json` recusa.
pub async fn ler_json(req: Request) -> Option<Value> {
    let bytes = to_bytes(req.into_body(), LIMITE_CORPO).await.ok()?;
    let texto = String::from_utf8_lossy(&bytes);
    let texto = texto.strip_prefix('\u{FEFF}').unwrap_or(&texto);
    serde_json::from_str(texto).ok()
}

/// `await request.json()` numa rota sem `try` próprio para o JSON: o `catch` devolve a
/// mensagem do `JSON.parse` do V8 (`json_v8`). O que o V8 aceita e o `serde_json` recusa
/// (surrogate solto, número além do `f64`, aninhamento acima de 128) sai com a mensagem do
/// `serde_json` (D5).
pub async fn ler_json_v8(req: Request) -> Result<Value, String> {
    let bytes = to_bytes(req.into_body(), LIMITE_CORPO).await.map_err(|e| e.to_string())?;
    let texto = String::from_utf8_lossy(&bytes);
    let texto = texto.strip_prefix('\u{FEFF}').unwrap_or(&texto);
    if let Some(msg) = crate::json_v8::erro_json_v8(texto) {
        return Err(msg);
    }
    serde_json::from_str(texto).map_err(|e| e.to_string())
}

/// `getParsedType` do zod v3, para "Expected object, received X".
pub fn tipo_zod(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

/// `Number(x)` do JS para o texto de uma porta: vazio ou só espaço é 0; inteiro decimal comum
/// sai como está; o resto (hex, expoente, lixo) cai em NaN, que nunca é igual a uma porta.
fn numero_js(texto: &str) -> f64 {
    let t = texto.trim();
    if t.is_empty() {
        return 0.0;
    }
    t.parse::<f64>().ok().filter(|_| t.bytes().all(|b| b.is_ascii_digit() || b == b'.' || b == b'-' || b == b'+')).unwrap_or(f64::NAN)
}

/// `PORTA_SERVIDOR`: `Number(TAREFAS_PORTA_PUBLICA ?? (argv "-p" ?? PORT ?? 3010))`. O `server.exe`
/// não recebe `-p`; a porta pública é a dele (`PORT`), e o `iniciar.bat` põe as duas iguais.
fn porta_servidor() -> f64 {
    static PORTA: OnceLock<f64> = OnceLock::new();
    *PORTA.get_or_init(|| {
        let real = std::env::var("PORT").unwrap_or_else(|_| "3010".into());
        numero_js(&std::env::var("TAREFAS_PORTA_PUBLICA").unwrap_or(real))
    })
}

/// `origemValidaParaPorta`: `origin` (se verdade e diferente de `"null"`) ou `referer`; URL
/// WHATWG, `http:`, host `localhost`/`127.0.0.1`/`[::1]`, porta (80 se ausente) igual à do servidor.
fn origem_valida(origin: Option<&str>, referer: Option<&str>) -> bool {
    let bruto = match origin {
        Some(o) if !o.is_empty() && o != "null" => Some(o),
        _ => referer,
    };
    let Some(bruto) = bruto.filter(|b| !b.is_empty()) else { return false };
    let Ok(url) = url::Url::parse(bruto) else { return false };
    if url.scheme() != "http" {
        return false;
    }
    if !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
        return false;
    }
    f64::from(url.port().unwrap_or(80)) == porta_servidor()
}

/// `origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))`.
/// O `Headers.get` do fetch junta valores repetidos com `", "`.
pub fn origem_autorizada(headers: &HeaderMap) -> bool {
    let pegar = |nome: &str| {
        let vals: Vec<String> =
            headers.get_all(nome).iter().map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).collect();
        (!vals.is_empty()).then(|| vals.join(", "))
    };
    origem_valida(pegar("origin").as_deref(), pegar("referer").as_deref())
}

/// O portão do `server.mjs`, antes do Next: POST, PUT e PATCH sem `origemPermitida(req.headers,
/// portaPublica)` saem 403 em texto puro. Os cabeçalhos crus do Node juntam `origin` repetido com
/// `", "` e ficam com o primeiro `referer` (está na lista de duplicados descartados).
pub fn portao(metodo: &str, headers: &HeaderMap) -> Option<Response> {
    if !host_local(headers) {
        return Some(recusa("Endereço não reconhecido."));
    }
    if !matches!(metodo, "POST" | "PUT" | "PATCH") {
        return None;
    }
    let origin: Vec<String> =
        headers.get_all("origin").iter().map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).collect();
    let origin = (!origin.is_empty()).then(|| origin.join(", "));
    let referer = headers.get("referer").map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned());
    if origem_valida(origin.as_deref(), referer.as_deref()) {
        return None;
    }
    Some(recusa("Origem não confiável."))
}

fn recusa(texto: &'static str) -> Response {
    let mut r = Response::new(Body::from(texto));
    *r.status_mut() = StatusCode::FORBIDDEN;
    r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    r
}

/// Um site que aponta o próprio nome para 127.0.0.1 leria as respostas como se fossem dele: só vale o endereço
/// deste computador. Sem `Host` (programa antigo) passa: navegador sempre manda.
fn host_local(headers: &HeaderMap) -> bool {
    let Some(h) = headers.get(header::HOST) else { return true };
    let Ok(h) = h.to_str() else { return false };
    let nome = h.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(h, |(n, _)| n);
    ["localhost", "127.0.0.1", "[::1]"].iter().any(|n| nome.eq_ignore_ascii_case(n))
}

#[derive(serde::Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

/// O `catch` comum das rotas: 400 `{ error: message }`.
pub fn erro400(msg: &str) -> Response {
    crate::json(StatusCode::BAD_REQUEST, &CorpoErro { error: msg })
}

/// `String(v)` do JS para um valor vindo do `JSON.parse`: array junta os itens com `,` (null
/// vira vazio, array dentro achata), objeto é `[object Object]`, número no formato do JS.
pub fn js_string(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => crate::json_js::numero(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_string(x) })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_o_endereco_deste_computador() {
        let com = |h: &str| {
            let mut m = HeaderMap::new();
            m.insert(header::HOST, h.parse().unwrap());
            m
        };
        for bom in ["localhost:3010", "127.0.0.1:3010", "[::1]:3010", "LOCALHOST", "[::1]"] {
            assert!(portao("GET", &com(bom)).is_none(), "{bom}");
        }
        for ruim in ["exemplo.com:3010", "localhost.exemplo.com", "127.0.0.1.nip.io:3010", "localhost:3010.exemplo.com", ""] {
            assert!(portao("GET", &com(ruim)).is_some(), "{ruim}");
        }
        assert!(portao("GET", &HeaderMap::new()).is_none());
    }

    #[test]
    fn origem() {
        let p = porta_servidor();
        let o = format!("http://127.0.0.1:{p}");
        assert!(origem_valida(Some(&o), None));
        assert!(origem_valida(Some("null"), Some(&format!("http://localhost:{p}/x"))));
        assert!(origem_valida(Some(&format!("http://[::1]:{p}")), None));
        assert!(!origem_valida(Some(&format!("https://127.0.0.1:{p}")), None));
        assert!(!origem_valida(Some(&format!("http://exemplo.test:{p}")), None));
        assert!(!origem_valida(None, None));
    }

    #[test]
    fn string_js() {
        let v: Value = serde_json::from_str(r#"["a",null,1.5,[2,3]]"#).unwrap();
        assert_eq!(js_string(&v), "a,,1.5,2,3");
        assert_eq!(js_string(&serde_json::json!({"a":1})), "[object Object]");
        assert_eq!(js_string(&serde_json::json!(1e21)), "1e+21");
        assert_eq!(js_string(&serde_json::json!(0.1)), "0.1");
    }
}
