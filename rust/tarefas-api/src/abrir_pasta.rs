//! `app/api/abrir-pasta/route.ts`: `POST`, abre no Explorer a pasta (ou seleciona o arquivo) do
//! `sourcePath` da tarefa.
//!
//! Na ordem da rota: JSON (400 fixo, também para corpo `null`, que quebra a desestruturação),
//! `taskId` string não vazia (400), `findUnique` só do `sourcePath` (400 se a tarefa não existe),
//! `sourcePath` vazio ou só espaço pelo `trim` do JS (400), `win32.normalize`, `statSync` (400
//! "caminho não existe" com o caminho normalizado), guarda de origem (403) e
//! `execFile("explorer.exe", ["/n,<pasta>" | "/select,<arquivo>"])`, esperando o processo sair e
//! ignorando o erro, com 200 `{ ok: true }`.
//!
//! O cwd: o Node roda em `ROOT` (o `current_dir` de `rust/app/src/original.rs`), então caminho
//! relativo resolve lá, no `statSync` e no Explorer. Aqui também, seja qual for o cwd do servidor.

use std::path::PathBuf;
use std::sync::OnceLock;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::Value;
use tarefas_dados::SqlitePool;
use tarefas_dados::texto::js_trim;

use crate::caminho_win32::{self, Ambiente};
use crate::escrita::{erro400, ler_json, origem_autorizada};
use crate::{erro500_vazio, json};

/// O mesmo `ROOT` de `rust/app/src/original.rs`: o cwd do Node.
const ROOT: &str = match option_env!("RUST_ANYTHING_REPO") {
    Some(root) => root,
    None => concat!(env!("CARGO_MANIFEST_DIR"), "/../.."),
};

/// `ROOT` como o `process.cwd()` do Node o vê: o Windows passa o `lpCurrentDirectory` pelo
/// `GetFullPathNameW`, que é o que o `std::path::absolute` faz.
pub(crate) fn raiz() -> &'static PathBuf {
    static RAIZ: OnceLock<PathBuf> = OnceLock::new();
    RAIZ.get_or_init(|| std::path::absolute(ROOT).unwrap_or_else(|_| PathBuf::from(ROOT)))
}

#[derive(Serialize)]
struct Ok {
    ok: bool,
}

#[derive(Serialize)]
struct Erro<'a> {
    error: &'a str,
}

pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let origem_ok = origem_autorizada(req.headers());
    // `({ taskId } = await request.json())`: falha do JSON e corpo `null` caem no mesmo `catch`.
    let corpo = match ler_json(req).await {
        Some(Value::Null) | None => return erro400("corpo da requisição não é JSON válido"),
        Some(v) => v,
    };
    let task_id = match corpo.get("taskId") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => return erro400("taskId ausente"),
    };

    let linha = match tarefas_dados::tasks::source_path(pool, &task_id).await {
        Ok(l) => l,
        Err(e) => return erro500_vazio(&e.to_string()),
    };
    let Some(source_path) = linha else {
        return erro400(&format!("tarefa não encontrada: {task_id}"));
    };
    let source_path = source_path.unwrap_or_default();
    if js_trim(&source_path).is_empty() {
        return erro400(&format!("tarefa {task_id} não tem sourcePath registrado"));
    }

    let caminho = caminho_win32::normalize(&source_path);
    let amb = Ambiente { cwd: raiz().to_string_lossy().into_owned(), ..Ambiente::do_processo() };
    let Some(eh_diretorio) = caminho_win32::eh_diretorio_em(&caminho, &amb) else {
        return erro400(&format!("caminho não existe: {caminho}"));
    };

    if !origem_ok {
        return json(StatusCode::FORBIDDEN, &Erro { error: "origem não confiável" });
    }

    let arg = if eh_diretorio { format!("/n,{caminho}") } else { format!("/select,{caminho}") };
    let cwd = raiz().clone();
    // O Explorer devolve código de saída estranho mesmo abrindo: o erro é ignorado, como no TS.
    let _ = tokio::task::spawn_blocking(move || {
        std::process::Command::new("explorer.exe").arg(arg).current_dir(cwd).status()
    })
    .await;
    json(StatusCode::OK, &Ok { ok: true })
}
