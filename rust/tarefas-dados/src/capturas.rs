//! `Captura`: a caixa de entrada. Anotação solta, sem prazo nem resumo. Só existe em Rust.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::cuid;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

pub const ESTADOS: [&str; 5] = ["aberta", "claude", "proposta", "tarefa", "descartada"];
pub const ORIGENS: [&str; 6] = ["tela", "foco", "celular", "voz", "claude", "email"];

/// O texto pode ter sido escrito por outra pessoa: a tarefa que nascer dele abre no Claude com cautela.
pub fn de_fora(origem: &str) -> bool {
    !matches!(origem, "tela" | "foco" | "voz")
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Captura {
    pub id: String,
    pub texto: String,
    pub origem: String,
    pub estado: String,
    pub task_id: Option<String>,
    pub sugestao_id: Option<String>,
    pub chave_externa: Option<String>,
    pub criada_em: Ms,
    pub resolvida_em: Option<Ms>,
}

/// `None` = a `chave_externa` já existia (mensagem do celular lida de novo).
pub async fn criar(pool: &SqlitePool, texto: &str, origem: &str, chave_externa: Option<&str>, agora: Ms) -> Resultado<Option<Captura>> {
    sqlx::query_as::<_, Captura>(
        r#"INSERT INTO "Captura" ("id", "texto", "origem", "chaveExterna", "criadaEm") VALUES (?, ?, ?, ?, ?)
           ON CONFLICT ("chaveExterna") DO NOTHING RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(texto)
    .bind(origem)
    .bind(chave_externa)
    .bind(agora)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)
}

pub async fn buscar(pool: &SqlitePool, id: &str) -> Resultado<Option<Captura>> {
    sqlx::query_as::<_, Captura>(r#"SELECT * FROM "Captura" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// As que ainda pedem alguma coisa (`aberta` e `claude`), da mais velha à mais nova.
pub async fn pendentes(pool: &SqlitePool) -> Resultado<Vec<Captura>> {
    sqlx::query_as::<_, Captura>(r#"SELECT * FROM "Captura" WHERE "estado" IN ('aberta', 'claude') ORDER BY "criadaEm", "id""#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// Muda o estado. `resolvidaEm` acompanha: vazio enquanto pendente.
pub async fn mudar(pool: &SqlitePool, id: &str, estado: &str, task_id: Option<&str>, agora: Ms) -> Resultado<Captura> {
    let resolvida = (!matches!(estado, "aberta" | "claude")).then_some(agora);
    sqlx::query_as::<_, Captura>(
        r#"UPDATE "Captura" SET "estado" = ?, "taskId" = ?, "resolvidaEm" = ? WHERE "id" = ? RETURNING *"#,
    )
    .bind(estado)
    .bind(task_id)
    .bind(resolvida)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?
    .ok_or_else(|| Erro::NaoEncontrado(format!("Captura {id}")))
}

/// A anotação virou a proposta `sugestao_id`: sai da caixa e acompanha a decisão ([`decidida`]).
pub async fn propor(pool: &SqlitePool, id: &str, sugestao_id: &str, agora: Ms) -> Resultado<Captura> {
    sqlx::query_as::<_, Captura>(
        r#"UPDATE "Captura" SET "estado" = 'proposta', "sugestaoId" = ?, "resolvidaEm" = ? WHERE "id" = ? RETURNING *"#,
    )
    .bind(sugestao_id)
    .bind(agora)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?
    .ok_or_else(|| Erro::NaoEncontrado(format!("Captura {id}")))
}

pub async fn da_sugestao(pool: &SqlitePool, sugestao_id: &str) -> Resultado<Option<Captura>> {
    sqlx::query_as::<_, Captura>(r#"SELECT * FROM "Captura" WHERE "sugestaoId" = ? LIMIT 1"#)
        .bind(sugestao_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// A proposta foi aceita (`Some(tarefa)`) ou recusada: recusada, a anotação volta para a caixa.
pub async fn decidida(pool: &SqlitePool, sugestao_id: &str, task_id: Option<&str>, agora: Ms) -> Resultado<()> {
    sqlx::query(
        r#"UPDATE "Captura" SET "estado" = ?, "taskId" = ?, "resolvidaEm" = ? WHERE "sugestaoId" = ? AND "estado" = 'proposta'"#,
    )
    .bind(if task_id.is_some() { "tarefa" } else { "aberta" })
    .bind(task_id)
    .bind(task_id.map(|_| agora))
    .bind(sugestao_id)
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(())
}

/// `(texto, área da tarefa)` das que já viraram tarefa, da mais recente à mais velha: serve para
/// sugerir a área de uma anotação parecida.
pub async fn areas_usadas(pool: &SqlitePool) -> Resultado<Vec<(String, String)>> {
    sqlx::query_as::<_, (String, String)>(
        r#"SELECT c."texto", t."workspace" FROM "Captura" c JOIN "Task" t ON t."id" = c."taskId"
           WHERE c."estado" = 'tarefa' ORDER BY c."resolvidaEm" DESC LIMIT 300"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// A anotação mais recente de uma origem (ponto de leitura da caixa do celular).
pub async fn ultima_hora(pool: &SqlitePool, origem: &str) -> Resultado<Option<Ms>> {
    sqlx::query_scalar::<_, Option<Ms>>(r#"SELECT MAX("criadaEm") FROM "Captura" WHERE "origem" = ?"#)
        .bind(origem)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}
