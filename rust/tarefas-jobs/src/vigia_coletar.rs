//! `tarefas-jobs vigia-coletar [saida.json]`: porte de `vigia-coletar-tarefas.mts`
//! (`_sistema\rotinas`), o coletor que o `vigia-prazos.cmd` roda antes do claude.
//! SÓ DE LEITURA nos dois bancos; grava `saida` (abertas) e `saida` com o sufixo
//! `-concluidas` (concluídas nos últimos 30 dias, banco de arquivo incluído).
//!
//! `DATABASE_URL` é obrigatório (o TS caía no `tarefas.db` do app).
//! `TAREFAS_ARQUIVO_DB` e `saida` têm os mesmos defaults do TS.
//!
//! D5: o corte do título em 130 unidades UTF-16 que parte um emoji perde a metade
//! solta (o TS gravava o escape `\udXXX`).

use std::path::Path;
use std::str::FromStr;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection, Row};
use tarefas_dados::tempo::Ms;
use tarefas_dados::texto::js_trim;

use crate::comum::dia_logico;

pub const NOME: &str = "vigia-coletar";
const VAR_ARQUIVO: &str = "TAREFAS_ARQUIVO_DB";
const ARQUIVO_PADRAO: &str = "E:/work/_sistema/arquivo-tarefas/arquivo-tarefas.db";
const SAIDA_PADRAO: &str = "E:/work/_sistema/rotinas/estado/tarefas-vigia.json";
/// Só os workspaces que podem ter prazo a vigiar.
const WORKSPACES: [&str; 4] = ["financas", "atelier", "comercial", "pessoal"];
const JANELA_MS: i64 = 30 * 86_400_000;
const CORTE_TITULO: usize = 130;

/// `s.replace(/\s+/g, " ").trim().slice(0, 130)`.
fn curto(s: &str) -> String {
    // Espaço do JS é o que o `trim` do JS tira.
    let junto = s.split(|c: char| js_trim(c.encode_utf8(&mut [0; 4])).is_empty())
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut u: Vec<u16> = junto.encode_utf16().take(CORTE_TITULO).collect();
    if u.last().is_some_and(|c| (0xD800..=0xDBFF).contains(c)) {
        u.pop();
    }
    String::from_utf16_lossy(&u)
}

async fn abrir(caminho: &str) -> Result<SqliteConnection, sqlx::Error> {
    SqliteConnectOptions::from_str(&format!("sqlite://{caminho}"))?
        .read_only(true)
        .busy_timeout(Duration::from_secs(5))
        .connect()
        .await
}

/// O formato de `gravar` no TS: um item por linha, para caber na leitura do vigia.
fn texto(gerado_em: &str, arquivo_lido: bool, chave: &str, itens: &[Value]) -> String {
    let linhas = itens.iter().map(|o| format!("  {o}")).collect::<Vec<_>>().join(",\n");
    format!(
        "{{\n \"geradoEm\": {},\n \"bancoDeArquivoLido\": {arquivo_lido},\n \"total\": {},\n \"{chave}\": [\n{linhas}\n ]\n}}\n",
        json!(gerado_em),
        itens.len(),
    )
}

/// Lê os dois bancos e só então grava os dois arquivos: erro de leitura não deixa
/// saída pela metade. Devolve a linha de resultado.
pub async fn rodar(url: &str, arquivo: &str, saida: &str, agora: Ms) -> Result<String, String> {
    let erro = |e: sqlx::Error| e.to_string();
    let corte = agora.0 - JANELA_MS;
    let caminho = url.strip_prefix("file:").unwrap_or(url);
    let mut banco = abrir(caminho).await.map_err(|e| format!("não abriu o banco: {e}"))?;

    // O WHERE e o ORDER BY são os do Prisma: o desempate segue o plano do SQLite.
    let mut abertas = Vec::new();
    let linhas = sqlx::query(
        r#"SELECT "id", "status", "title", "sourcePath", "deadline", "deadlineTime", "plannedFor" FROM "Task"
           WHERE "workspace" IN (?, ?, ?, ?) AND "status" IN ('todo', 'doing', 'waiting') ORDER BY "deadline" ASC"#,
    )
    .bind(WORKSPACES[0])
    .bind(WORKSPACES[1])
    .bind(WORKSPACES[2])
    .bind(WORKSPACES[3])
    .fetch_all(&mut banco)
    .await
    .map_err(erro)?;
    for l in &linhas {
        let opc = |c: &str| l.try_get::<Option<String>, _>(c).map_err(erro);
        let st: String = l.try_get("status").map_err(erro)?;
        let titulo: String = l.try_get("title").map_err(erro)?;
        let id: String = l.try_get("id").map_err(erro)?;
        // A ordem das chaves é a do TS (`preserve_order` no Cargo.toml).
        abertas.push(json!({
            "id": id, "st": st, "titulo": curto(&titulo), "src": opc("sourcePath")?,
            "dl": opc("deadline")?, "dlH": opc("deadlineTime")?, "pf": opc("plannedFor")?,
        }));
    }

    let mut concluidas = Vec::new();
    let linhas = sqlx::query(
        r#"SELECT "id", "title", "sourcePath", "deadline", "completedAt" FROM "Task"
           WHERE "workspace" IN (?, ?, ?, ?) AND "status" = 'done' AND "completedAt" >= ? ORDER BY "completedAt" DESC"#,
    )
    .bind(WORKSPACES[0])
    .bind(WORKSPACES[1])
    .bind(WORKSPACES[2])
    .bind(WORKSPACES[3])
    .bind(corte)
    .fetch_all(&mut banco)
    .await
    .map_err(erro)?;
    for l in &linhas {
        let id: String = l.try_get("id").map_err(erro)?;
        let titulo: String = l.try_get("title").map_err(erro)?;
        let src: Option<String> = l.try_get("sourcePath").map_err(erro)?;
        let dl: Option<String> = l.try_get("deadline").map_err(erro)?;
        let feita: i64 = l.try_get_unchecked("completedAt").map_err(erro)?;
        concluidas.push(json!({
            "id": id, "titulo": curto(&titulo), "src": src, "dl": dl, "concluidaEm": dia_logico(Ms(feita)),
        }));
    }
    banco.close().await.map_err(erro)?;

    let arquivo_lido = Path::new(arquivo).exists();
    if arquivo_lido {
        let mut db = abrir(arquivo).await.map_err(|e| format!("não abriu o banco de arquivo: {e}"))?;
        let linhas = sqlx::query("SELECT id, title, workspace, completedAt, payload FROM TaskArquivada WHERE completedAt >= ?")
            .bind(corte)
            .fetch_all(&mut db)
            .await
            .map_err(erro)?;
        for l in &linhas {
            let workspace: String = l.try_get("workspace").map_err(erro)?;
            if !WORKSPACES.contains(&workspace.as_str()) {
                continue;
            }
            let id: String = l.try_get("id").map_err(erro)?;
            let titulo: String = l.try_get("title").map_err(erro)?;
            let feita: i64 = l.try_get("completedAt").map_err(erro)?;
            let payload: String = l.try_get("payload").map_err(erro)?;
            let p: Value = serde_json::from_str(&payload).map_err(|e| format!("payload da tarefa {id}: {e}"))?;
            // `p.task ?? p.tarefa ?? p`
            let t = ["task", "tarefa"].iter().find_map(|k| p.get(k).filter(|v| !v.is_null())).unwrap_or(&p);
            concluidas.push(json!({
                "id": id, "titulo": curto(&titulo), "src": t.get("sourcePath"),
                "dl": t.get("deadline"), "concluidaEm": dia_logico(Ms(feita)),
            }));
        }
        db.close().await.map_err(erro)?;
    }

    let saida_feitas = match saida.strip_suffix(".json") {
        Some(base) => format!("{base}-concluidas.json"),
        None => saida.to_string(),
    };
    let hoje = dia_logico(agora);
    if let Some(pasta) = Path::new(saida).parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(pasta).map_err(|e| format!("não criou a pasta da saída: {e}"))?;
    }
    for (arq, chave, itens) in [(saida, "abertas", &abertas), (saida_feitas.as_str(), "concluidas30d", &concluidas)] {
        std::fs::write(arq, texto(&hoje, arquivo_lido, chave, itens)).map_err(|e| format!("não gravou {arq}: {e}"))?;
    }
    Ok(format!("abertas={} concluidas30d={} arquivoLido={arquivo_lido}", abertas.len(), concluidas.len()))
}

/// Com o ambiente e o relógio reais. Código 0 ok, 1 erro.
pub async fn executar(saida: Option<&str>) -> i32 {
    let rodada = async {
        let url = std::env::var("DATABASE_URL")
            .ok()
            .filter(|u| !u.is_empty())
            .ok_or_else(|| "DATABASE_URL não definido".to_string())?;
        // `??` do TS: só a variável ausente cai no default.
        let arquivo = std::env::var(VAR_ARQUIVO).unwrap_or_else(|_| ARQUIVO_PADRAO.to_string());
        rodar(&url, &arquivo, saida.unwrap_or(SAIDA_PADRAO), Ms::agora()).await
    };
    match rodada.await {
        Ok(linha) => {
            println!("{linha}");
            0
        }
        Err(msg) => {
            eprintln!("{NOME}: {msg}");
            1
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn titulo_curto_como_no_js() {
        assert_eq!(curto("\u{FEFF} a\u{A0}\t\r\nb\u{2028}c  "), "a b c");
        // U+0085 não é espaço no JS.
        assert_eq!(curto("a\u{85}b"), "a\u{85}b");
        assert_eq!(curto(&"é".repeat(200)), "é".repeat(130));
        // D5: o emoji partido no corte sai inteiro.
        assert_eq!(curto(&format!("{}\u{1F600}", "a".repeat(129))), "a".repeat(129));
        assert_eq!(curto(&format!("{}\u{1F600}b", "a".repeat(128))), format!("{}\u{1F600}", "a".repeat(128)));
    }

    #[test]
    fn moldura_igual_a_do_ts() {
        assert_eq!(
            texto("2026-12-14", false, "abertas", &[]),
            "{\n \"geradoEm\": \"2026-12-14\",\n \"bancoDeArquivoLido\": false,\n \"total\": 0,\n \"abertas\": [\n\n ]\n}\n"
        );
        let itens = [json!({ "z": 1, "a": null }), json!({ "z": 2 })];
        assert!(texto("d", true, "k", &itens).ends_with("\"k\": [\n  {\"z\":1,\"a\":null},\n  {\"z\":2}\n ]\n}\n"));
    }
}
