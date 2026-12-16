//! Projeto Tarefas, F6: entrega a interface estatica (`next build` com `TAREFAS_EXPORT=1`).
//!
//! So vale com `TAREFAS_ESTATICO=<pasta do export>`. Sem a variavel, as paginas seguem no Node.
//! `/api` nunca passa por aqui.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

#[derive(Clone)]
pub struct Estatico(Option<Arc<PathBuf>>);

impl Estatico {
    /// Falha na partida se a variavel aponta para uma pasta sem o export.
    pub fn do_ambiente() -> Self {
        let pasta = std::env::var_os("TAREFAS_ESTATICO").filter(|v| !v.is_empty());
        Estatico(pasta.map(|p| {
            let p = PathBuf::from(p);
            assert!(p.join("index.html").is_file(), "TAREFAS_ESTATICO sem index.html");
            Arc::new(p)
        }))
    }
}

/// Nome que o Windows trata como dispositivo (`CON`, `nul.txt`, `com1.js`).
fn dispositivo(segmento: &str) -> bool {
    let base = segmento.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with(|c: char| c.is_ascii_digit()))
}

/// Arquivo do export para um caminho pedido. `None` = 404.
fn arquivo(caminho: &str) -> Option<String> {
    let relativo = caminho.strip_prefix('/')?;
    if relativo.is_empty() {
        return Some("index.html".into());
    }
    // Nada de decodificar `%`: os nomes do export nao precisam, fora o id do objetivo.
    if let Some(id) = relativo.strip_prefix("objetivos/")
        && !id.is_empty()
        && !id.contains('/')
        && !id.contains('.')
    {
        return Some("objetivos/_.html".into());
    }
    let seguro = relativo.split('/').all(|s| {
        // `[raizId]` aparece no nome de um chunk, e o navegador pode pedi-lo codificado.
        // Ponto ou espaco no fim: o Windows descarta e abre outro nome.
        !s.is_empty() && !s.ends_with(['.', ' ']) && !s.contains(['\\', ':']) && !dispositivo(s)
    });
    if !seguro {
        return None;
    }
    let relativo = relativo.replace("%5B", "[").replace("%5D", "]");
    if relativo.contains('%') {
        return None;
    }
    let ultimo = relativo.rsplit('/').next().unwrap_or_default();
    Some(if ultimo.contains('.') { relativo } else { format!("{relativo}.html") })
}

fn tipo(nome: &str) -> &'static str {
    match nome.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" => "application/javascript; charset=UTF-8",
        "css" => "text/css; charset=UTF-8",
        "txt" => "text/x-component",
        "json" | "map" => "application/json; charset=UTF-8",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn responder(pasta: &Path, caminho: &str) -> Response {
    let achado = arquivo(caminho).and_then(|nome| {
        std::fs::read(pasta.join(&nome)).ok().map(|bytes| (StatusCode::OK, nome, bytes))
    });
    let Some((status, nome, bytes)) = achado.or_else(|| {
        std::fs::read(pasta.join("404.html"))
            .ok()
            .map(|bytes| (StatusCode::NOT_FOUND, "404.html".to_owned(), bytes))
    }) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let cache = if status == StatusCode::OK && nome.starts_with("_next/static/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        status,
        [(header::CONTENT_TYPE, tipo(&nome)), (header::CACHE_CONTROL, cache)],
        Body::from(bytes),
    )
        .into_response()
}

pub async fn servir(State(estatico): State<Estatico>, req: Request, next: Next) -> Response {
    let caminho = req.uri().path();
    let leitura = matches!(*req.method(), Method::GET | Method::HEAD);
    match &estatico.0 {
        Some(pasta) if leitura && caminho != "/api" && !caminho.starts_with("/api/") => {
            let (pasta, caminho) = (pasta.clone(), caminho.to_owned());
            // Leitura de disco fora do fio assincrono.
            tokio::task::spawn_blocking(move || responder(&pasta, &caminho))
                .await
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => next.run(req).await,
    }
}

#[cfg(test)]
mod testes {
    use super::arquivo;

    #[test]
    fn mapa_de_caminhos() {
        assert_eq!(arquivo("/").as_deref(), Some("index.html"));
        assert_eq!(arquivo("/metricas").as_deref(), Some("metricas.html"));
        assert_eq!(arquivo("/metricas.txt").as_deref(), Some("metricas.txt"));
        assert_eq!(arquivo("/objetivos/abc").as_deref(), Some("objetivos/_.html"));
        assert_eq!(arquivo("/objetivos/_.txt").as_deref(), Some("objetivos/_.txt"));
        assert_eq!(
            arquivo("/_next/static/chunks/app/objetivos/%5BraizId%5D/page-1.js").as_deref(),
            Some("_next/static/chunks/app/objetivos/[raizId]/page-1.js")
        );
        for ruim in ["/../x", "/a/../b.js", "/a\\b", "/c:/x", "/%2e%2e/x", "/a//b", "/metricas/", "/con", "/x/NUL.txt", "/com1.js", "/metricas.html.", "/a./b"] {
            assert_eq!(arquivo(ruim), None, "{ruim}");
        }
    }
}
