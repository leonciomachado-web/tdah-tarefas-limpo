//! `lib/ntfy.ts`: envio (`enviarNtfy`) e leitura (`lerMensagensNtfy`). Propaga todo erro, como o TS:
//! é isso que deixa o job gravar `JobRun.status = "error"` em vez de um falso ok.
//!
//! As mensagens de erro copiam as do Node, porque entram no `detail` do JobRun:
//! - sem `NTFY_URL` (ou vazio): "NTFY_URL not configured; nothing can be sent";
//! - URL que o `fetch` nem aceita: "Failed to parse URL from <url>";
//! - falha de rede: "fetch failed";
//! - resposta fora de 200..=299: "ntfy responded <status>".
//!
//! Timeouts e cabeçalhos também seguem o `fetch` do Node (undici); ver `enviar`.

use std::time::Duration;

use serde_json::Value;
use tarefas_dados::texto::js_trim;

/// `TOPICO` do TS: `process.env.NTFY_TOPIC ?? "tarefas-digest"`. O `??` só troca
/// o ausente: `NTFY_TOPIC` vazio vale o texto vazio.
pub fn topico_padrao() -> String {
    std::env::var("NTFY_TOPIC").unwrap_or_else(|_| "tarefas-digest".to_string())
}

pub struct Notificacao<'a> {
    pub titulo: &'a str,
    pub mensagem: &'a str,
    pub prioridade: u8,
    /// `None` = `topico_padrao()`.
    pub topico: Option<&'a str>,
}

/// `JSON.stringify` de um texto válido: aspas, barra invertida e controles
/// (`\b \f \n \r \t`, o resto em `\u00xx` minúsculo); o resto passa cru.
fn json_texto(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\u{8}' => o.push_str("\\b"),
            '\u{c}' => o.push_str("\\f"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// O corpo, na ordem de chaves do TS: `{topic, title, message, priority}`.
pub fn corpo(n: &Notificacao) -> String {
    let topico = n.topico.map(str::to_string).unwrap_or_else(topico_padrao);
    format!(
        r#"{{"topic":{},"title":{},"message":{},"priority":{}}}"#,
        json_texto(&topico),
        json_texto(n.titulo),
        json_texto(n.mensagem),
        n.prioridade
    )
}

fn token() -> Option<String> {
    std::env::var("NTFY_TOKEN").ok().filter(|t| !t.is_empty())
}

/// Os timeouts do undici (o `fetch` do Node): 10 s para conectar e 300 s sem dados.
fn cliente() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(300))
        // O undici não manda `Referer` ao seguir um redirecionamento; o reqwest manda.
        .referer(false)
        .build()
        .map_err(|_| "fetch failed".to_string())
}

pub async fn enviar(n: &Notificacao<'_>) -> Result<(), String> {
    let url = std::env::var("NTFY_URL").ok().filter(|u| !u.is_empty());
    let Some(url) = url else {
        return Err("NTFY_URL not configured; nothing can be sent".to_string());
    };
    if reqwest::Url::parse(&url).is_err() {
        return Err(format!("Failed to parse URL from {url}"));
    }
    let status = publicar(&url, corpo(n)).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("ntfy responded {status}"));
    }
    Ok(())
}

/// O `fetch` de um POST JSON no ntfy, com o `NTFY_TOKEN` se houver. Devolve o
/// status; quem chama decide o que é erro e com que texto.
pub async fn publicar(url: &str, corpo: String) -> Result<u16, String> {
    if reqwest::Url::parse(url).is_err() {
        return Err(format!("Failed to parse URL from {url}"));
    }
    // Os cabeçalhos que o undici põe sozinho: o servidor (ou um proxy na frente dele)
    // vê o mesmo pedido que via com o TS. Falta só `connection: keep-alive`, o
    // padrão do HTTP/1.1.
    let mut req = cliente()?
        .post(url)
        .header("Content-Type", "application/json")
        .header("accept-language", "*")
        .header("sec-fetch-mode", "cors")
        .header("user-agent", "node")
        .header("accept-encoding", "gzip, deflate")
        .body(corpo);
    if let Some(t) = token() {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resposta = req.send().await.map_err(|_| "fetch failed".to_string())?;
    Ok(resposta.status().as_u16())
}

/// O `fetch` de um GET no ntfy. Devolve o status e o corpo já descomprimido.
pub async fn obter(alvo: &str) -> Result<(u16, Vec<u8>), String> {
    if reqwest::Url::parse(alvo).is_err() {
        return Err(format!("Failed to parse URL from {alvo}"));
    }
    let mut req = cliente()?
        .get(alvo)
        .header("accept", "*/*")
        .header("accept-language", "*")
        .header("sec-fetch-mode", "cors")
        .header("user-agent", "node")
        .header("accept-encoding", "gzip, deflate");
    if let Some(t) = token() {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let resposta = req.send().await.map_err(|_| "fetch failed".to_string())?;
    let status = resposta.status().as_u16();
    // Corpo de erro não interessa a ninguém; o status basta.
    if !(200..=299).contains(&status) {
        return Ok((status, Vec::new()));
    }
    // "terminated" é o que o undici diz quando o corpo é cortado no meio.
    let bytes = resposta.bytes().await.map_err(|_| "terminated".to_string())?;
    Ok((status, bytes.to_vec()))
}

/// `topicoAlerta()`: o tópico privado do prazo fatal, nunca o `NTFY_TOPIC`.
pub fn topico_alerta() -> String {
    let valor = std::env::var("NTFY_TOPICO_PRAZO").unwrap_or_default();
    let t = js_trim(&valor);
    if nome_de_topico(t) { t.to_string() } else { TOPICO_ALERTA_PADRAO.to_string() }
}

pub const TOPICO_ALERTA_PADRAO: &str = "tarefas-prazo-fatal";

/// `^[A-Za-z0-9_-]{1,64}$`.
pub fn nome_de_topico(t: &str) -> bool {
    (1..=64).contains(&t.len()) && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// `lerMensagensNtfy`: o `message` de cada evento "message" do tópico desde o
/// instante dado, na ordem do servidor. `Value::Null` = sem `message`.
///
/// O que o `fetch` do Node faz sozinho e aqui é explícito: descomprime (features
/// `gzip`/`deflate` do reqwest), e `text()` tira o BOM e troca UTF-8 inválido por
/// U+FFFD.
pub async fn ler(desde_segundos: i64) -> Result<Vec<Value>, String> {
    Ok(eventos(desde_segundos).await?.into_iter().map(|l| l.get("message").cloned().unwrap_or(Value::Null)).collect())
}

/// Uma mensagem do tópico, para a caixa do celular.
#[derive(Debug, Default, PartialEq)]
pub struct Mensagem {
    pub id: String,
    /// Segundos desde 1970.
    pub hora: i64,
    pub titulo: String,
    pub texto: String,
}

/// Como [`ler`], com id, hora e título.
pub async fn ler_completas(desde_segundos: i64) -> Result<Vec<Mensagem>, String> {
    let campo = |l: &Value, k: &str| l.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(eventos(desde_segundos)
        .await?
        .iter()
        .map(|l| Mensagem {
            id: campo(l, "id"),
            hora: l.get("time").and_then(Value::as_i64).unwrap_or_default(),
            titulo: campo(l, "title"),
            texto: campo(l, "message"),
        })
        .collect())
}

/// Os eventos "message" do tópico, inteiros.
async fn eventos(desde_segundos: i64) -> Result<Vec<Value>, String> {
    let url = std::env::var("NTFY_URL").ok().filter(|u| !u.is_empty());
    let Some(url) = url else {
        return Err("NTFY_URL not configured; nothing can be read".to_string());
    };
    let alvo = format!("{}/{}/json?poll=1&since={desde_segundos}", url.trim_end_matches('/'), topico_padrao());
    let (status, bytes) = obter(&alvo).await?;
    if !(200..=299).contains(&status) {
        return Err(format!("ntfy responded {status}"));
    }
    interpretar_corpo(&bytes)
}

/// Todas as linhas são interpretadas antes do filtro, como no TS: uma linha
/// quebrada em qualquer posição derruba a leitura.
fn interpretar_corpo(bytes: &[u8]) -> Result<Vec<Value>, String> {
    let sem_bom = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let texto = String::from_utf8_lossy(sem_bom);
    let linhas: Vec<Value> = texto
        .split('\n')
        .filter(|l| !js_trim(l).is_empty())
        .map(|l| serde_json::from_str(l).map_err(|_| "linha do ntfy que não é JSON".to_string()))
        .collect::<Result<_, _>>()?;
    let mut mensagens = Vec::new();
    for l in linhas {
        // `msg.event` de `null` lança no JS; número, texto e lista são só filtrados.
        if l.is_null() {
            return Err("linha do ntfy que é null".to_string());
        }
        if l.get("event").and_then(Value::as_str) == Some("message") {
            mensagens.push(l);
        }
    }
    Ok(mensagens)
}
