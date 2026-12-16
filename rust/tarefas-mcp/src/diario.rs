//! `mark_session_dirty` e `log_work` (`mcp-server/index.ts` e `lib/worklog.ts`).

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Map, Value};
use tarefas_dados::SqlitePool;
use tarefas_dados::worklog::{self, WorkLogNovo};
use tarefas_transcripts::sistema::resolve_workspace_from_cwd;

/// Um processo por sessão: a marca vale enquanto o processo vive.
static SESSAO_SUJA: AtomicBool = AtomicBool::new(false);

pub fn marcar_suja() -> Result<String, String> {
    SESSAO_SUJA.store(true, Ordering::Relaxed);
    Ok("ok".into())
}

/// Sempre "ok", também quando o banco falha: o hook Stop não pode interromper o
/// turno. A marca só cai se gravou.
pub async fn log_work(pool: &SqlitePool, args: &Map<String, Value>) -> Result<String, String> {
    if SESSAO_SUJA.load(Ordering::Relaxed) {
        match gravar(pool, args).await {
            Ok(true) => SESSAO_SUJA.store(false, Ordering::Relaxed),
            Ok(false) => {}
            // stderr: o stdout é só JSON-RPC.
            Err(e) => eprintln!("log_work: {e}"),
        }
    }
    Ok("ok".into())
}

async fn gravar(pool: &SqlitePool, args: &Map<String, Value>) -> Result<bool, String> {
    // O zod do TS converte: só `true` e `"true"` valem.
    if matches!(args.get("stopHookActive"), Some(v) if *v == Value::Bool(true) || v == "true") {
        return Ok(false);
    }
    let texto = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default();
    let prompt_id = args.get("promptId").and_then(Value::as_str);
    if let Some(p) = prompt_id.filter(|p| !p.is_empty())
        && worklog::buscar_por_prompt(pool, p).await.map_err(|e| e.to_string())?.is_some() {
            return Ok(false);
        }
    // O workspace sai do `cwd` cru.
    let cwd: Vec<u16> = texto("cwd").encode_utf16().collect();
    let raiz = std::env::var("TAREFAS_WORKSPACE_ROOT").ok();
    let novo = WorkLogNovo {
        session_id: texto("sessionId").to_string(),
        prompt_id: prompt_id.map(str::to_string),
        cwd: tarefas_api::linha_limpa(texto("cwd")),
        workspace: resolve_workspace_from_cwd(&cwd, raiz.as_deref()).map(str::to_string),
        summary: Some(cortar(&tarefas_api::texto_limpo(texto("summary")), 2000)),
        source: None,
    };
    worklog::criar(pool, novo).await.map_err(|e| e.to_string())?;
    Ok(true)
}

/// Até `max` unidades UTF-16, sem partir um par substituto (D5: o TS parte o
/// emoji e não grava o turno).
fn cortar(texto: &str, max: usize) -> String {
    let mut unidades = 0;
    texto
        .chars()
        .take_while(|c| {
            unidades += c.len_utf16();
            unidades <= max
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::cortar;

    #[test]
    fn corte_nao_parte_emoji() {
        assert_eq!(cortar("ab😀c", 3), "ab");
        assert_eq!(cortar("ab😀c", 4), "ab😀");
        assert_eq!(cortar("abc", 2000), "abc");
    }
}
