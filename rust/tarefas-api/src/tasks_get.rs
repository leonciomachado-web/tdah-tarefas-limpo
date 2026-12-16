//! `app/api/tasks/route.ts`, o `GET`. `view=agenda` fica em `agenda.rs` (com o ICS que
//! precisa de rede desviado ao Node).
//!
//! - `view=hoje`: `listTasks({})` sem `done`, filtrada por `belongsInHoje` (dia civil de São Paulo).
//! - `view=concluidas`: `listTasks({ status: "done" })` reordenada por `completedAt` decrescente
//!   (nulo vale 0; o `sort` do JS é estável, o `sort_by` também).
//! - `view=busca`: `searchTasks(q ?? "")`.
//! - sem `view` (ou outra): `listTasks` com `workspace`, `status` e `dueBefore`, testados por
//!   verdade (`?status=` não filtra); valor fora da lista lança e vira 400 `{ error }`.
//!
//! O `catch` da rota devolve 400 com a mensagem da exceção. Erro de banco cai aí também (a mensagem
//! do Prisma não tem como sair igual; caso que a régua não cobre).

use axum::http::StatusCode;
use axum::response::Response;
use chrono::Utc;
use serde::Serialize;
use tarefas_dados::modelos::Task;
use tarefas_dados::{SqlitePool, tasks};
use unicode_normalization::UnicodeNormalization;

use crate::json;

const WORKSPACES: [&str; 6] = ["financas", "atelier", "musica", "produtos", "comercial", "pessoal"];
const STATUSES: [&str; 4] = ["todo", "doing", "waiting", "done"];

#[derive(Serialize)]
struct Corpo {
    tasks: Vec<Task>,
}

#[derive(Serialize)]
pub(crate) struct CorpoErro {
    pub(crate) error: String,
}

/// `searchParams.get(nome)`: o primeiro valor, com `+` como espaço e `%XX` decodificado.
pub(crate) fn param(query: Option<&str>, nome: &str) -> Option<String> {
    form_urlencoded::parse(query?.as_bytes()).find(|(k, _)| k == nome).map(|(_, v)| v.into_owned())
}

/// `todayCivilDate()`: `Intl.DateTimeFormat("en-CA", { timeZone: "America/Sao_Paulo" })`.
pub(crate) fn hoje_sp() -> String {
    Utc::now().with_timezone(&chrono_tz::America::Sao_Paulo).format("%Y-%m-%d").to_string()
}

/// `belongsInHoje`: com `plannedFor` (verdade), `plannedFor <= today` (vencida ou de hoje);
/// sem, só `doing`. Comparação de strings do JS = por unidade UTF-16; datas são ASCII.
fn pertence_a_hoje(t: &Task, hoje: &str) -> bool {
    match t.planned_for.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => p <= hoje,
        None => t.status == "doing",
    }
}

pub(crate) use tarefas_dados::texto::js_trim;

/// `normalizar`: NFD, tira U+0300..U+036F, `toLowerCase`.
fn normalizar(s: &str) -> String {
    s.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect::<String>().to_lowercase()
}

fn buscar(todas: Vec<Task>, q: &str) -> Vec<Task> {
    let alvo = normalizar(js_trim(q));
    if alvo.is_empty() {
        return Vec::new();
    }
    todas
        .into_iter()
        .filter(|t| {
            normalizar(&t.title).contains(&alvo)
                || t.description.as_deref().is_some_and(|d| normalizar(d).contains(&alvo))
        })
        .collect()
}

fn erro_400(msg: String) -> Response {
    json(StatusCode::BAD_REQUEST, &CorpoErro { error: msg })
}

pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let view = param(query, "view");
    let r = match view.as_deref() {
        Some("agenda") => return crate::agenda::get(pool, query).await,
        Some("hoje") => {
            let hoje = hoje_sp();
            tasks::listar_tasks(pool, None, None, None)
                .await
                .map(|v| v.into_iter().filter(|t| t.status != "done" && pertence_a_hoje(t, &hoje)).collect())
        }
        Some("concluidas") => tasks::listar_tasks(pool, None, Some("done"), None).await.map(|mut v| {
            v.sort_by_key(|t| std::cmp::Reverse(t.completed_at.map_or(0, |m| m.0)));
            v
        }),
        Some("busca") => {
            let q = param(query, "q").unwrap_or_default();
            if normalizar(js_trim(&q)).is_empty() {
                Ok(Vec::new())
            } else {
                tasks::todas_por_atualizacao(pool).await.map(|v| buscar(v, &q))
            }
        }
        _ => {
            let ws = param(query, "workspace").filter(|s| !s.is_empty());
            let st = param(query, "status").filter(|s| !s.is_empty());
            let due = param(query, "dueBefore").filter(|s| !s.is_empty());
            if let Some(w) = ws.as_deref().filter(|w| !WORKSPACES.contains(w)) {
                return erro_400(format!("workspace inválido: \"{w}\". Use um de: {}", WORKSPACES.join(", ")));
            }
            if let Some(s) = st.as_deref().filter(|s| !STATUSES.contains(s)) {
                return erro_400(format!("status inválido: \"{s}\". Use um de: {}", STATUSES.join(", ")));
            }
            tasks::listar_tasks(pool, ws.as_deref(), st.as_deref(), due.as_deref()).await
        }
    };
    match r {
        Ok(tasks) => json(StatusCode::OK, &Corpo { tasks }),
        Err(e) => erro_400(e.to_string()),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza_e_apara() {
        assert_eq!(normalizar("Ação ÉPICA"), "acao epica");
        assert_eq!(js_trim("\u{FEFF} a \u{3000}"), "a");
        assert_eq!(js_trim("\u{85}a"), "\u{85}a");
    }
}
