//! `app/api/feed.ics/route.ts` + `lib/icsFeed.ts`: o feed de saída com as tarefas que têm prazo.
//!
//! A rota lê `listTasks({})` (ordem `order`, `createdAt`), tira `deadline === null` e `done`, e
//! `gerarFeedIcs` ainda pula `deadline` vazio (`!t.deadline`). Resposta `text/calendar`, linhas
//! juntas por `\r\n` mais um `\r\n` final. Sem `try`: erro da consulta é o 500 do Next.

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, tasks};

use crate::{VARY_NEXT, erro_interno};

/// `escaparTextoICS`: barra invertida primeiro, depois `;`, `,` e `\n` (RFC 5545 §3.3.11).
fn escapar(texto: &str) -> String {
    let mut out = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

/// `formatarDataICS`: tira os `-`; com hora, `const [h, m] = hhmm.split(":")`, e `m` ausente
/// vira o texto `undefined` no template do JS.
fn data_ics(data: &str, hhmm: Option<&str>) -> String {
    let sem_traco = data.replace('-', "");
    match hhmm {
        None => sem_traco,
        Some(h) => {
            let mut partes = h.split(':');
            let hh = partes.next().unwrap_or_default();
            let mm = partes.next().unwrap_or("undefined");
            format!("{sem_traco}T{hh}{mm}00")
        }
    }
}

fn gerar(todas: &[Task]) -> String {
    let mut linhas: Vec<String> =
        ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//tarefas//feed-saida//PT", "CALSCALE:GREGORIAN"]
            .map(String::from)
            .into();
    for t in todas.iter().filter(|t| t.status != "done") {
        let Some(deadline) = t.deadline.as_deref().filter(|d| !d.is_empty()) else { continue };
        linhas.push("BEGIN:VEVENT".into());
        linhas.push(format!("UID:{}@tarefas.local", t.id));
        linhas.push(format!("SUMMARY:{}", escapar(&format!("[{}] {}", t.workspace, t.title))));
        match t.deadline_time.as_deref().filter(|h| !h.is_empty()) {
            Some(h) => linhas.push(format!("DTSTART:{}", data_ics(deadline, Some(h)))),
            None => linhas.push(format!("DTSTART;VALUE=DATE:{}", data_ics(deadline, None))),
        }
        linhas.push("END:VEVENT".into());
    }
    linhas.push("END:VCALENDAR".into());
    linhas.join("\r\n") + "\r\n"
}

pub async fn get(pool: &SqlitePool) -> Response {
    match tasks::listar_tasks(pool, None, None, None).await {
        Ok(todas) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/calendar; charset=utf-8")
            .header(header::VARY, VARY_NEXT)
            .body(Body::from(gerar(&todas)))
            .unwrap_or_else(|_| erro_interno("resposta inválida")),
        Err(e) => erro_interno(&e.to_string()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn data_e_escape() {
        assert_eq!(data_ics("2026-12-11", None), "20261211");
        assert_eq!(data_ics("2026-12-11", Some("09:30")), "20261211T093000");
        assert_eq!(data_ics("2026-12-11", Some("0930")), "20261211T0930undefined00");
        assert_eq!(escapar("a\\b;c,d\ne"), "a\\\\b\\;c\\,d\\ne");
    }
}
