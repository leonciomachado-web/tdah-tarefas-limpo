//! Projeto Tarefas, F6: entrega a interface estatica (`next build` com `TAREFAS_EXPORT=1`).
//!
//! So vale com `TAREFAS_ESTATICO=<pasta do export>`. Sem a variavel, as paginas seguem no Node.
//! `/api` nunca passa por aqui.
//!
//! A tela Agora (`rust/tarefas-tela`, feita em Rust) tem pasta propria, fora do export do Next:
//! `tela-agora`, ao lado do `server.exe`, ou `TAREFAS_TELA_AGORA=<pasta>` nos testes. Sem a pasta,
//! `/agora` da 404 e o resto nao muda.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

#[derive(Clone)]
pub struct Estatico {
    site: Option<Arc<PathBuf>>,
    agora: Option<Arc<PathBuf>>,
}

/// A pasta da tela Agora, se existir.
fn pasta_agora() -> Option<PathBuf> {
    let pasta = match std::env::var_os("TAREFAS_TELA_AGORA").filter(|v| !v.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => std::env::current_exe().ok()?.parent()?.join("tela-agora"),
    };
    pasta.join(PAGINA_AGORA).is_file().then_some(pasta)
}

impl Estatico {
    /// Falha na partida se a variavel aponta para uma pasta sem o export.
    pub fn do_ambiente() -> Self {
        let pasta = std::env::var_os("TAREFAS_ESTATICO").filter(|v| !v.is_empty());
        let site = pasta.map(|p| {
            let p = PathBuf::from(p);
            assert!(p.join("index.html").is_file(), "TAREFAS_ESTATICO sem index.html");
            Arc::new(p)
        });
        Estatico { site, agora: pasta_agora().map(Arc::new) }
    }
}

const PAGINA_AGORA: &str = "agora.html";
/// Enderecos ja atendidos pela versao em Rust, um por linha; `*` no fim vale um segmento. Lida a cada
/// pagina: devolver uma tela ao React e apagar a linha dela, sem recompilar nem reiniciar.
const LISTA: &str = "telas.txt";
/// A agenda em React, mesmo depois que `/` passar para a tela em Rust.
const AGENDA_ANTIGA: &str = "/agenda-antiga";

fn na_lista(lista: &str, caminho: &str) -> bool {
    lista.lines().map(str::trim).filter(|l| l.starts_with('/')).any(|l| match l.strip_suffix('*') {
        Some(prefixo) => caminho.strip_prefix(prefixo).is_some_and(|r| !r.is_empty() && !r.contains(['/', '.'])),
        None => l == caminho,
    })
}

/// Arquivo da tela Agora para um caminho pedido. `None` = o caminho nao e dela, ou e invalido.
fn arquivo_agora(caminho: &str) -> Option<String> {
    if !caminho.starts_with("/agora/") {
        return (caminho == "/agora").then(|| PAGINA_AGORA.into());
    }
    let resto = caminho.strip_prefix("/agora")?;
    // Mesma triagem das outras paginas; aqui todo arquivo tem extensao.
    arquivo(resto).filter(|_| resto.rsplit('/').next().is_some_and(|n| n.contains('.')))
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
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn responder(pasta: &Path, nome: Option<String>) -> Response {
    let achado = nome.and_then(|nome| {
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
    let da_agora = caminho == "/agora" || caminho.starts_with("/agora/");
    let pasta = if da_agora { estatico.agora.as_ref().or(estatico.site.as_ref()) } else { estatico.site.as_ref() };
    match pasta {
        Some(pasta) if leitura && caminho != "/api" && !caminho.starts_with("/api/") => {
            let nome = if da_agora && estatico.agora.is_some() { arquivo_agora(caminho) } else { arquivo(caminho) };
            let nome = if caminho == AGENDA_ANTIGA { Some("index.html".into()) } else { nome };
            let (pasta, agora, caminho) = (pasta.clone(), estatico.agora.clone(), caminho.to_owned());
            // Leitura de disco fora do fio assincrono.
            tokio::task::spawn_blocking(move || {
                // So paginas passam pela lista; arquivo tem extensao.
                let em_rust = agora.filter(|p| {
                    !caminho.contains('.') && std::fs::read_to_string(p.join(LISTA)).is_ok_and(|l| na_lista(&l, &caminho))
                });
                match em_rust {
                    Some(p) => responder(&p, Some(PAGINA_AGORA.into())),
                    None => responder(&pasta, nome),
                }
            })
                .await
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        _ => next.run(req).await,
    }
}

#[cfg(test)]
mod testes {
    use super::{arquivo, arquivo_agora, na_lista, tipo};

    #[test]
    fn lista_de_telas() {
        let l = "# comentario\r\n/\r\n/historico\r\n/objetivos/*\r\n";
        for sim in ["/", "/historico", "/objetivos/abc"] {
            assert!(na_lista(l, sim), "{sim}");
        }
        for nao in ["/metricas", "/objetivos", "/objetivos/", "/objetivos/a/b", "/objetivos/a.txt", "/historico/x", "# comentario"] {
            assert!(!na_lista(l, nao), "{nao}");
        }
    }

    #[test]
    fn caminhos_da_tela_agora() {
        assert_eq!(arquivo_agora("/agora").as_deref(), Some("agora.html"));
        assert_eq!(arquivo_agora("/agora/agora.css").as_deref(), Some("agora.css"));
        assert_eq!(arquivo_agora("/agora/pkg/agora.wasm").as_deref(), Some("pkg/agora.wasm"));
        assert_eq!(tipo("pkg/agora.wasm"), "application/wasm");
        for ruim in ["/", "/agorax", "/agora/", "/agora/pkg", "/agora/../x.js", "/agora/%2e%2e/x.js", "/agora/con", "/agora/nul.txt", "/agora/c:/x.js", "/agora/a\\b.js"] {
            assert_eq!(arquivo_agora(ruim), None, "{ruim}");
        }
    }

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
