//! `app/api/settings/ics/route.ts`: `GET` e `PUT`.
//!
//! `GET`: `{ url: linha?.url ?? null }` da linha 1 de `IcsCacheExterno`. A rota não tem `try`:
//! erro da consulta é o 500 do Next.
//!
//! `PUT`: `setIcsUrl(body.url)` dentro de `try` (qualquer `throw` vira 400 `{ error }`) e 200
//! `{ ok: true }`. `assertUrlEhSeguraParaFetch` de `lib/urlSafety.ts`, na ordem: `new URL`
//! (WHATWG; o valor passa por `String()`), protocolo `http:`/`https:`, `dns.lookup` do host com
//! todos os endereços e as faixas privadas/reservadas. Depois o upsert grava a URL CRUA (não a
//! normalizada) e zera o cache. Nenhum HTTP: só a consulta de nome do sistema (IP literal nem
//! isso).
//!
//! D5: `url` que não é texto mas vira uma URL válida por `String()` (array): o Prisma recusa o
//! tipo com uma mensagem que desenha o objeto `data`; só o status é igual.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use serde::Serialize;
use serde_json::Value;
use tarefas_dados::{SqlitePool, ics};

use crate::escrita::{erro400, js_string, ler_json_v8};
use crate::tasks_post::d5_prisma;
use crate::{erro_interno, json};

#[derive(Serialize)]
struct Corpo<'a> {
    url: Option<&'a str>,
}

#[derive(Serialize)]
struct Ok {
    ok: bool,
}

pub async fn get(pool: &SqlitePool) -> Response {
    match ics::buscar(pool).await {
        Result::Ok(linha) => json(StatusCode::OK, &Corpo { url: linha.as_ref().map(|l| l.url.as_str()) }),
        Err(e) => erro_interno(&e.to_string()),
    }
}

/// `FAIXAS_V4` de `urlSafety.ts` (não é a lista inteira da RFC 6890).
const FAIXAS_V4: [(Ipv4Addr, u32); 8] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(224, 0, 0, 0), 3),
];

fn privada_v4(ip: Ipv4Addr) -> bool {
    FAIXAS_V4.iter().any(|&(base, bits)| {
        let mascara = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
        (u32::from(ip) & mascara) == (u32::from(base) & mascara)
    })
}

/// `ehIpPrivadaOuReservadaV6`, sobre o texto do endereço como o Node o imprime.
fn privada_v6(texto: &str) -> bool {
    let normalizado = texto.to_lowercase();
    let normalizado = normalizado.split('%').next().unwrap_or("");
    // `(\d+\.\d+\.\d+\.\d+)$`: um IPv4 embutido no fim.
    if let Some(v4) = normalizado.rsplit(':').next().and_then(|f| f.parse::<Ipv4Addr>().ok())
        && privada_v4(v4)
    {
        return true;
    }
    if normalizado == "::1" || normalizado == "::" {
        return true;
    }
    let b = normalizado.as_bytes();
    (b.len() >= 3 && b[0] == b'f' && b[1] == b'e' && matches!(b[2], b'8' | b'9' | b'a' | b'b'))
        || (b.len() >= 2 && b[0] == b'f' && matches!(b[1], b'c' | b'd'))
}

/// O endereço como o Node o imprime (`inet_ntop6` do libuv): igual ao `Display` do Rust, menos
/// o IPv4-compatível (seis palavras zero e a 7ª não zero), que o libuv escreve com a cauda
/// decimal (`::127.0.0.1`) e o Rust em hexa (`::7f00:1`). O IPv4-mapeado (`::ffff:a.b.c.d`) os
/// dois escrevem igual.
fn texto_node(ip: IpAddr) -> String {
    if let IpAddr::V6(v6) = ip {
        let w = v6.segments();
        if w[..6].iter().all(|&x| x == 0) && w[6] != 0 {
            let [a, b, c, d] = v6.octets()[12..] else { unreachable!() };
            return format!("::{a}.{b}.{c}.{d}");
        }
    }
    ip.to_string()
}

fn privada(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => privada_v4(v4),
        IpAddr::V6(_) => privada_v6(&texto_node(ip)),
    }
}

/// `dns.lookup(hostname, { all: true, family: 0 })`: IP literal volta ele mesmo; nome vai ao
/// `getaddrinfo` do sistema, na ordem que ele devolve.
async fn resolver(url: &url::Url) -> Result<Vec<IpAddr>, ()> {
    match url.host() {
        Some(url::Host::Ipv4(v4)) => Result::Ok(vec![IpAddr::V4(v4)]),
        Some(url::Host::Ipv6(v6)) => Result::Ok(vec![IpAddr::V6(v6)]),
        Some(url::Host::Domain(nome)) => match tokio::net::lookup_host((nome, 0)).await {
            Result::Ok(enderecos) => Result::Ok(enderecos.map(|s| s.ip()).collect()),
            Err(_) => Err(()),
        },
        None => Err(()),
    }
}

/// `assertUrlEhSeguraParaFetch(urlTexto)`: a mensagem do `UrlInseguraError`, se houver.
async fn url_insegura(texto: &str) -> Option<String> {
    let Result::Ok(url) = url::Url::parse(texto) else {
        return Some("URL inválida".into());
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Some(format!("protocolo não permitido: {}:", url.scheme()));
    }
    let hostname = url.host_str().unwrap_or("");
    let Result::Ok(enderecos) = resolver(&url).await else {
        return Some(format!("não foi possível resolver o host: {hostname}"));
    };
    if enderecos.is_empty() {
        return Some(format!("host sem endereço resolvido: {hostname}"));
    }
    enderecos
        .into_iter()
        .find(|&ip| privada(ip))
        .map(|ip| format!("host resolve para endereço privado/reservado ({}) — não permitido", texto_node(ip)))
}

/// `TIMEOUT_MS` e `RESPOSTA_MAX_BYTES` do `icsCache.ts`.
const TEMPO_MAX: Duration = Duration::from_secs(10);
const RESPOSTA_MAX_BYTES: usize = 5 * 1024 * 1024;

const REDIRECIONAMENTOS_MAX: usize = 5;
const DESTINO_PROIBIDO: &str = "destino privado/reservado ou não permitido";

/// Filtro da busca, mais rígido que o do `PUT` (que copia o TS). IPv4 embutido em IPv6 vale como
/// IPv4; do resto do IPv6 só passa o unicast global (`2000::/3`), fora a faixa de documentação.
fn proibida_na_busca(ip: IpAddr) -> bool {
    let embutido = |a: u16, b: u16| IpAddr::V4(Ipv4Addr::from((u32::from(a) << 16) | u32::from(b)));
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            privada_v4(v4)
                || matches!((a, b, c), (192, 0, 0) | (192, 0, 2) | (198, 18 | 19, _) | (198, 51, 100) | (203, 0, 113))
        }
        IpAddr::V6(v6) => {
            let s = v6.segments();
            if let Some(v4) = v6.to_ipv4_mapped() {
                proibida_na_busca(IpAddr::V4(v4))
            } else if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
                proibida_na_busca(embutido(s[6], s[7]))
            } else if s[0] == 0x2002 {
                proibida_na_busca(embutido(s[1], s[2]))
            } else {
                s[0] & 0xe000 != 0x2000 || (s[0] == 0x2001 && s[1] == 0x0db8)
            }
        }
    }
}

/// DNS do cliente de busca: o endereço conferido é o mesmo em que se conecta.
struct DnsPublico;

impl Resolve for DnsPublico {
    fn resolve(&self, nome: Name) -> Resolving {
        Box::pin(async move {
            let enderecos: Vec<_> = tokio::net::lookup_host((nome.as_str(), 0)).await?.collect();
            if enderecos.iter().any(|e| proibida_na_busca(e.ip())) {
                return Err(DESTINO_PROIBIDO.into());
            }
            Result::Ok(Box::new(enderecos.into_iter()) as Addrs)
        })
    }
}

/// Destino de redirecionamento que o DNS não vê: outro protocolo ou IP escrito na URL.
fn salto_proibido(url: &url::Url) -> bool {
    !matches!(url.scheme(), "http" | "https")
        || match url.host() {
            Some(url::Host::Ipv4(v4)) => proibida_na_busca(IpAddr::V4(v4)),
            Some(url::Host::Ipv6(v6)) => proibida_na_busca(IpAddr::V6(v6)),
            Some(url::Host::Domain(_)) => false,
            None => true,
        }
}

/// Sem proxy: com ele, quem resolveria o nome seria o proxy.
fn cliente_de_busca() -> reqwest::Result<reqwest::Client> {
    let saltos = Policy::custom(|t| {
        if t.previous().len() > REDIRECIONAMENTOS_MAX || salto_proibido(t.url()) {
            t.error(DESTINO_PROIBIDO)
        } else {
            t.follow()
        }
    });
    reqwest::Client::builder().timeout(TEMPO_MAX).no_proxy().redirect(saltos).dns_resolver(Arc::new(DnsPublico)).build()
}

/// A busca do `refetchIcsCache`: confere o endereço, baixa com teto de tamanho e de tempo. D5: o
/// TS segue redirecionamento sem conferir o destino; aqui cada salto e cada conexão são conferidos.
pub(crate) async fn baixar(url: &str) -> Result<String, String> {
    if let Some(msg) = url_insegura(url).await {
        return Err(msg);
    }
    if url::Url::parse(url).map_or(true, |u| salto_proibido(&u)) {
        return Err(DESTINO_PROIBIDO.into());
    }
    let cliente = cliente_de_busca().map_err(|e| e.to_string())?;
    // `without_url`: o endereço de um calendário privado leva um segredo.
    let sem_url = |e: reqwest::Error| e.without_url().to_string();
    let mut resposta = cliente.get(url).send().await.map_err(sem_url)?;
    if !resposta.status().is_success() {
        return Err(format!("o calendário respondeu {}", resposta.status().as_u16()));
    }
    let excede = || format!("resposta excede o limite de {RESPOSTA_MAX_BYTES} bytes");
    if resposta.content_length().is_some_and(|n| n > RESPOSTA_MAX_BYTES as u64) {
        return Err(excede());
    }
    let mut corpo = Vec::new();
    while let Some(pedaco) = resposta.chunk().await.map_err(sem_url)? {
        if corpo.len() + pedaco.len() > RESPOSTA_MAX_BYTES {
            return Err(excede());
        }
        corpo.extend_from_slice(&pedaco);
    }
    Ok(String::from_utf8_lossy(&corpo).into_owned())
}

pub async fn put(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Result::Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    let valor = match &corpo {
        Value::Null => return erro400("Cannot read properties of null (reading 'url')"),
        Value::Object(m) => m.get("url"),
        _ => None,
    };
    // `new URL(undefined)` falha; os outros valores passam por `String()`.
    let Some(valor) = valor else { return erro400("URL inválida") };
    if let Some(msg) = url_insegura(&js_string(valor)).await {
        return erro400(&msg);
    }
    let Value::String(url) = valor else {
        return d5_prisma("icsCacheExterno.upsert", "url");
    };
    match ics::definir_url(pool, url).await {
        Result::Ok(()) => json(StatusCode::OK, &Ok { ok: true }),
        Err(e) => erro400(&e.to_string()),
    }
}

#[cfg(test)]
mod testes {
    use std::io::{Read, Write};

    use super::*;

    /// Servidor local que responde um redirecionamento por conexão.
    fn redireciona(destino: &'static str) -> u16 {
        let servidor = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = servidor.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for conexao in servidor.incoming() {
                let mut c = conexao.unwrap();
                let _ = c.read(&mut [0; 1024]);
                let _ = write!(c, "HTTP/1.1 302 Found\r\nLocation: {destino}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        porta
    }

    #[test]
    fn filtro_da_busca() {
        let proibido = |t: &str| proibida_na_busca(t.parse().unwrap());
        for ip in ["127.0.0.1", "198.18.0.1", "::1", "::127.0.0.1", "::ffff:10.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::", "ff02::1", "fec0::1", "fd00::1", "2001:db8::1"] {
            assert!(proibido(ip), "{ip}");
        }
        for ip in ["8.8.8.8", "2800:3f0::1", "64:ff9b::808:808"] {
            assert!(!proibido(ip), "{ip}");
        }
    }

    #[tokio::test]
    async fn busca_recusa_destino_interno() {
        let cliente = cliente_de_busca().unwrap();
        for destino in ["http://127.0.0.1:9/", "http://[::1]:9/", "http://169.254.169.254/"] {
            let porta = redireciona(destino);
            let erro = cliente.get(format!("http://127.0.0.1:{porta}/")).send().await.unwrap_err();
            assert!(erro.is_redirect(), "{destino}: {erro:?}");
        }
        // Nome que resolve para endereço interno: recusado na conexão, com o servidor de pé.
        let porta = redireciona("http://example.com/");
        let erro = cliente.get(format!("http://localhost:{porta}/")).send().await.unwrap_err();
        assert!(format!("{erro:?}").contains(DESTINO_PROIBIDO), "{erro:?}");
    }
}
