//! `SessaoClaude`: `lib/sessaoClaude.ts`, `lib/sessoes.ts`,
//! `jobSessoesVarredura.ts` e `arquivoTarefas.ts`. As funções "best-effort"
//! de `lib/` engolem o erro; aqui ele volta, e quem chama decide (F3).

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::cuid;
use crate::modelos::SessaoClaude;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SessaoNova {
    pub claude_session_id: String,
    pub task_id: Option<String>,
    pub titulo_janela: String,
    pub cwd: String,
    pub spawn_pid: Option<i64>,
    pub boot_at: Option<Ms>,
}

pub async fn criar(pool: &SqlitePool, s: SessaoNova) -> Resultado<SessaoClaude> {
    sqlx::query_as::<_, SessaoClaude>(
        r#"INSERT INTO "SessaoClaude" ("id", "claudeSessionId", "taskId", "tituloJanela", "cwd", "spawnedAt", "spawnPid", "bootAt")
           VALUES (?, ?, ?, ?, ?, ?, ?, ?) RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(s.claude_session_id)
    .bind(s.task_id)
    .bind(s.titulo_janela)
    .bind(s.cwd)
    .bind(Ms::agora())
    .bind(s.spawn_pid)
    .bind(s.boot_at)
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}

fn nao_achou(claude_session_id: &str) -> Erro {
    Erro::NaoEncontrado(format!("SessaoClaude {claude_session_id}"))
}

/// `encerrarSessao`: `update` por `claudeSessionId` (sem linha = P2025).
pub async fn encerrar(pool: &SqlitePool, claude_session_id: &str, quando: Ms) -> Resultado<SessaoClaude> {
    sqlx::query_as::<_, SessaoClaude>(r#"UPDATE "SessaoClaude" SET "encerradaEm" = ? WHERE "claudeSessionId" = ? RETURNING *"#)
        .bind(quando)
        .bind(claude_session_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| nao_achou(claude_session_id))
}

/// `registrarSpawnPidBestEffort`: só as duas colunas.
pub async fn gravar_pid(pool: &SqlitePool, claude_session_id: &str, spawn_pid: i64, boot_at: Ms) -> Resultado<SessaoClaude> {
    sqlx::query_as::<_, SessaoClaude>(
        r#"UPDATE "SessaoClaude" SET "spawnPid" = ?, "bootAt" = ? WHERE "claudeSessionId" = ? RETURNING *"#,
    )
    .bind(spawn_pid)
    .bind(boot_at)
    .bind(claude_session_id)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?
    .ok_or_else(|| nao_achou(claude_session_id))
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct SessaoAberta {
    pub claude_session_id: String,
    pub titulo_janela: String,
    pub spawned_at: Ms,
}

/// `buscarSessoesAbertasParaFoco`: abertas da task, da mais nova à mais velha.
pub async fn abertas_da_task(pool: &SqlitePool, task_id: &str) -> Resultado<Vec<SessaoAberta>> {
    sqlx::query_as::<_, SessaoAberta>(
        r#"SELECT "claudeSessionId", "tituloJanela", "spawnedAt" FROM "SessaoClaude"
           WHERE ("taskId" = ? AND "encerradaEm" IS NULL) ORDER BY "spawnedAt" DESC"#,
    )
    .bind(task_id)
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// `listarSessoes`: todas, da mais nova à mais velha.
pub async fn listar(pool: &SqlitePool) -> Resultado<Vec<SessaoClaude>> {
    sqlx::query_as::<_, SessaoClaude>(r#"SELECT * FROM "SessaoClaude" ORDER BY "spawnedAt" DESC"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

pub async fn buscar_por_claude_id(pool: &SqlitePool, claude_session_id: &str) -> Resultado<Option<SessaoClaude>> {
    sqlx::query_as::<_, SessaoClaude>(r#"SELECT * FROM "SessaoClaude" WHERE "claudeSessionId" = ?"#)
        .bind(claude_session_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

#[derive(Debug, Serialize, FromRow)]
pub struct SoId {
    pub id: String,
}

/// `arquivoTarefas`: ids das sessões da task (sem `orderBy`).
pub async fn ids_da_task(pool: &SqlitePool, task_id: &str) -> Resultado<Vec<SoId>> {
    sqlx::query_as::<_, SoId>(r#"SELECT "id" FROM "SessaoClaude" WHERE "taskId" = ?"#)
        .bind(task_id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// Tarefas cujo texto pode ter vindo de fora (sugestão aceita, inclusive de e-mail, e as filhas dela):
/// a mesma regra do `veio_de_sugestao` do "Abrir no Claude", para todas de uma vez.
pub async fn nascidas_de_sugestao(pool: &SqlitePool) -> Resultado<std::collections::HashSet<String>> {
    use std::collections::{HashMap, HashSet};
    let ids = async |sql: &str| {
        sqlx::query_scalar::<_, String>(sql).fetch_all(pool).await.map(HashSet::<String>::from_iter).map_err(Erro::de_sqlx)
    };
    let nasceram = ids(
        r#"SELECT "taskId" FROM "TaskEvento" WHERE "campo" = 'criada' AND "origem" = 'sugestao'
           UNION SELECT "taskId" FROM "Suggestion" WHERE "kind" = 'newTask' AND "taskId" IS NOT NULL"#,
    )
    .await?;
    let divididas = ids(r#"SELECT "taskId" FROM "Suggestion" WHERE "kind" = 'breakdown' AND "taskId" IS NOT NULL"#).await?;
    let maes: HashMap<String, Option<String>> = sqlx::query_as::<_, (String, Option<String>)>(r#"SELECT "id", "parentId" FROM "Task""#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .into_iter()
        .collect();
    Ok(maes
        .keys()
        .filter(|id| {
            let mut atual = id.as_str();
            for nivel in 0..20 {
                if nasceram.contains(atual) || (nivel > 0 && divididas.contains(atual)) {
                    return true;
                }
                match maes.get(atual).and_then(|m| m.as_deref()) {
                    Some(mae) => atual = mae,
                    None => return false,
                }
            }
            true
        })
        .cloned()
        .collect())
}
