//! Projeto Tarefas, F7: modo sem Node (`TAREFAS_SEM_NODE=1`).
//!
//! Responde o que antes caia no repasse: caminho desconhecido, metodo que a rota nao tem e
//! caminho com `%` malformado. Status e `allow` como medidos no Node em 05/12/2026. D5: o 404
//! sai em texto puro, nao na pagina HTML do Next.

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::response::Response;

pub fn ligado() -> bool {
    std::env::var("TAREFAS_SEM_NODE").is_ok_and(|v| v == "1")
}

/// As rotas de `rust-anything.json` (as mesmas do `wire`). `*` vale um segmento. O teste confere.
const ROTAS: &[(&str, &str)] = &[
    ("/api/abrir-claude", "POST"),
    ("/api/abrir-pasta", "POST"),
    ("/api/agora", "GET"),
    ("/api/agora/comecar", "POST"),
    ("/api/agora/parar", "POST"),
    ("/api/decidir", "GET POST"),
    ("/api/email-digest", "GET"),
    ("/api/email-digest/*", "PATCH"),
    ("/api/feed.ics", "GET"),
    ("/api/ficha/*", "GET"),
    ("/api/goals", "GET POST"),
    ("/api/goals/*", "PATCH"),
    ("/api/jobruns", "GET"),
    ("/api/lote-dia", "POST"),
    ("/api/metricas", "GET"),
    ("/api/objetivos/*", "GET"),
    ("/api/orquestrador", "GET"),
    ("/api/orquestrador/evento", "POST"),
    ("/api/orquestrador/itens", "POST"),
    ("/api/orquestrador/rodada", "POST"),
    ("/api/orquestrador/rodadas", "GET"),
    ("/api/orquestrador/acoes", "GET POST"),
    ("/api/orquestrador/acoes/*/lida", "POST"),
    ("/api/perfil-tdah", "GET PATCH"),
    ("/api/semana", "GET"),
    ("/api/sessoes", "GET"),
    ("/api/settings/ics", "GET PUT"),
    ("/api/settings/metas", "GET PATCH"),
    ("/api/suggestions", "GET"),
    ("/api/suggestions/*", "PATCH"),
    ("/api/tasks", "GET POST"),
    ("/api/tasks/*", "PATCH"),
    ("/api/tasks/*/eventos", "GET"),
    ("/api/worklog", "GET"),
    ("/api/foco/*", "PATCH"),
    ("/api/capturas", "GET POST"),
    ("/api/capturas/*", "PATCH"),
    ("/api/dia", "GET"),
    ("/api/dia/comecar", "POST"),
    ("/api/dia/fechar", "POST"),
    ("/api/pastas", "GET"),
    ("/api/pastas/tarefa/*", "GET"),
    ("/api/settings/dia", "GET PATCH"),
    ("/api/estimativas", "GET"),
    ("/api/email-digest/lote", "POST"),
    ("/api/config", "GET"),
];

fn metodos(caminho: &str) -> Option<&'static str> {
    ROTAS.iter().find_map(|(rota, m)| {
        let mut a = rota.split('/');
        let mut b = caminho.split('/');
        loop {
            match (a.next(), b.next()) {
                (None, None) => return Some(*m),
                (Some("*"), Some(s)) if !s.is_empty() => {}
                (Some(x), Some(y)) if x == y => {}
                _ => return None,
            }
        }
    })
}

fn allow(metodos: &str) -> String {
    let mut v: Vec<&str> = metodos.split(' ').chain(["OPTIONS"]).collect();
    if v.contains(&"GET") {
        v.push("HEAD");
    }
    v.sort_unstable();
    v.join(", ")
}

fn resposta(status: StatusCode, corpo: &'static str) -> Response {
    let mut r = Response::new(Body::from(corpo));
    *r.status_mut() = status;
    if !corpo.is_empty() {
        r.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/plain; charset=utf-8"));
    }
    r
}

/// Devolve a resposta e o `allow` dela (so no OPTIONS).
pub fn responder(metodo: &Method, caminho: &str, headers: &HeaderMap) -> (Response, Option<HeaderValue>) {
    // A trava de origem vem antes de tudo, como no `server.mjs`.
    if let Some(r) = tarefas_api::portao(metodo.as_str(), headers) {
        return (r, None);
    }
    match metodos(caminho) {
        Some(m) if metodo == Method::OPTIONS => {
            (resposta(StatusCode::NO_CONTENT, ""), HeaderValue::from_str(&allow(m)).ok())
        }
        Some(_) => (resposta(StatusCode::METHOD_NOT_ALLOWED, ""), None),
        None => (resposta(StatusCode::NOT_FOUND, "Pagina nao encontrada."), None),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tabela_igual_ao_roteador_gerado() {
        // `units[0].routes` do manifesto: a primeira lista `routes` do arquivo, um "METODO /rota" por item.
        let manifesto = include_str!("../rust-anything.json");
        let lista = manifesto.split("\"routes\": [").nth(1).and_then(|s| s.split(']').next()).unwrap();
        let mut gerado: Vec<String> = lista
            .split('"')
            .filter(|s| s.contains(" /api/"))
            .map(|s| s.split('/').map(|p| if p.starts_with('{') { "*" } else { p }).collect::<Vec<_>>().join("/"))
            .collect();
        let mut tabela: Vec<String> =
            ROTAS.iter().flat_map(|(r, ms)| ms.split(' ').map(move |m| format!("{m} {r}"))).collect();
        gerado.sort_unstable();
        tabela.sort_unstable();
        assert_eq!(tabela, gerado);
    }

    #[test]
    fn status_como_no_node() {
        let h = HeaderMap::new();
        let st = |m: Method, c: &str| responder(&m, c, &h).0.status().as_u16();
        assert_eq!(st(Method::DELETE, "/api/tasks/x"), 405);
        assert_eq!(st(Method::GET, "/api/abrir-claude"), 405);
        assert_eq!(st(Method::GET, "/api/nao-existe"), 404);
        assert_eq!(st(Method::GET, "/api/%FF"), 404);
        assert_eq!(st(Method::PUT, "/api/tasks"), 403);
        assert_eq!(st(Method::POST, "/nao-existe"), 403);
        assert_eq!(st(Method::OPTIONS, "/api/goals"), 204);
        assert_eq!(responder(&Method::OPTIONS, "/api/goals", &h).1.unwrap(), "GET, HEAD, OPTIONS, POST");
    }
}
