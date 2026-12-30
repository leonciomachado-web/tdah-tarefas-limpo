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

use std::path::{Path, PathBuf};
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

/// A raiz gravada na compilação. Só vale fora da `.rust-frente` (testes e porta de teste): ver `raiz`.
/// O pacote não a leva.
const ROOT: Option<&str> = match (option_env!("TAREFAS_PACOTE"), option_env!("RUST_ANYTHING_REPO")) {
    (Some(_), _) => None,
    (None, Some(root)) => Some(root),
    (None, None) => Some(concat!(env!("CARGO_MANIFEST_DIR"), "/../..")),
};

/// `ROOT` como o `process.cwd()` do Node o vê: o Windows passa o `lpCurrentDirectory` pelo
/// `GetFullPathNameW`, que é o que o `std::path::absolute` faz.
///
/// O programa instalado usa a pasta onde está, não a da compilação: em 29/12/2026 um `server.exe`
/// compilado num worktree sem `RUST_ANYTHING_REPO` procurava lá o `.env`, e "Continuar no Claude" parou.
pub fn raiz() -> &'static PathBuf {
    static RAIZ: OnceLock<PathBuf> = OnceLock::new();
    RAIZ.get_or_init(|| {
        let r = raiz_de(std::env::var_os("TAREFAS_RAIZ"), std::env::current_exe().ok().as_deref(), ROOT);
        std::path::absolute(&r).unwrap_or(r)
    })
}

/// `TAREFAS_RAIZ`; senão a pasta do programa instalado; senão a da compilação, se ainda existe; senão a
/// pasta do próprio programa.
fn raiz_de(var: Option<std::ffi::OsString>, exe: Option<&Path>, compilacao: Option<&str>) -> PathBuf {
    if let Some(v) = var.filter(|v| !v.is_empty()) {
        return PathBuf::from(v);
    }
    if let Some(r) = exe.and_then(raiz_instalada) {
        return r;
    }
    if let Some(c) = compilacao.filter(|c| Path::new(c).is_dir()) {
        return PathBuf::from(c);
    }
    exe.and_then(Path::parent).map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

/// `<app>\.rust-frente\server.exe` → `<app>`; em outro lugar, `None`.
fn raiz_instalada(exe: &Path) -> Option<PathBuf> {
    let frente = exe.parent()?;
    let instalado = frente.file_name()?.eq_ignore_ascii_case(".rust-frente");
    instalado.then(|| frente.parent().map(Path::to_path_buf)).flatten()
}

#[cfg(test)]
mod testes_raiz {
    use super::*;

    #[test]
    fn instalado_usa_a_pasta_onde_esta() {
        let r = |p: &str| raiz_instalada(Path::new(p));
        assert_eq!(r(r"E:\app\.rust-frente\server.exe"), Some(PathBuf::from(r"E:\app")));
        assert_eq!(r(r"E:\app\rust\target\release\server.exe"), None, "fora da .rust-frente vale a compilação");
        assert_eq!(r("server.exe"), None);
    }

    #[test]
    fn variavel_instalado_compilacao_e_pasta_do_programa_nessa_ordem() {
        let exe = Path::new(r"E:\app\.rust-frente\server.exe");
        let solto = Path::new(r"D:\pacote\server.exe");
        let aqui = env!("CARGO_MANIFEST_DIR");
        assert_eq!(raiz_de(Some(r"D:\dados".into()), Some(exe), Some(aqui)), PathBuf::from(r"D:\dados"));
        assert_eq!(raiz_de(Some("".into()), Some(exe), Some(aqui)), PathBuf::from(r"E:\app"));
        assert_eq!(raiz_de(None, Some(solto), Some(aqui)), PathBuf::from(aqui));
        assert_eq!(raiz_de(None, Some(solto), Some(r"Z:\nao\existe")), PathBuf::from(r"D:\pacote"));
        assert_eq!(raiz_de(None, Some(solto), None), PathBuf::from(r"D:\pacote"));
    }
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
