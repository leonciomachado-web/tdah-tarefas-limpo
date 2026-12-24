//! Quadro do orquestrador (Fatia 1, espelho só de leitura): `OrqRodada`, `OrqItem`, `OrqEvento`
//! e `OrqAcao`. Não existe contraparte no TS: a rota e o emissor (`scripts/orquestrador/quadro.py`)
//! nasceram no Rust.
//!
//! Regras desta camada (a validação de texto, coluna e tamanho fica na rota, como no resto do app):
//! - escrita só em transação e sempre com as datas em ms explícitas;
//! - campo ausente na entrada não apaga o valor antigo; texto vazio (`""`) apaga;
//! - toda mudança de `coluna` grava um `OrqEvento` e zera `colunaDesde` (o "tempo na coluna");
//! - as leituras (`rodada_*`, `itens_com_tarefa`, `eventos_recentes`, `acoes_pendentes`) só fazem
//!   SELECT: o GET da rota nunca escreve.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, Row, SqlitePool};

use crate::cuid;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Rodada {
    pub id: String,
    pub session_id: String,
    pub dia: String,
    pub versao_prompt: Option<String>,
    pub fase: String,
    pub onda_atual: i64,
    pub relatorio_path: Option<String>,
    pub iniciada_em: Ms,
    pub atualizada_em: Ms,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub rodada_id: String,
    pub task_id: Option<String>,
    pub chave: String,
    pub titulo: String,
    pub grupo: String,
    pub coluna: String,
    pub onda: Option<i64>,
    pub agente: Option<String>,
    pub agente_id: Option<String>,
    pub modelo: Option<String>,
    pub passo: Option<String>,
    pub arquivo: Option<String>,
    pub acao: Option<String>,
    pub decisao: Option<String>,
    pub hora_marcada: Option<String>,
    pub coluna_desde: Ms,
    pub atualizado_em: Ms,
}

/// O item mais os campos da `Task` ligada (junção à esquerda): `status`, `deadline`, `plannedFor`,
/// `workspace` e `sourcePath`. Sem tarefa ligada, os cinco vão `null`.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct ItemComTarefa {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub item: Item,
    #[sqlx(rename = "status")]
    #[serde(rename = "status")]
    pub tarefa_status: Option<String>,
    pub deadline: Option<String>,
    pub planned_for: Option<String>,
    pub workspace: Option<String>,
    pub source_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Evento {
    pub id: String,
    pub rodada_id: String,
    pub item_id: Option<String>,
    pub tipo: String,
    pub texto: String,
    pub criado_em: Ms,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow, PartialEq)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Acao {
    pub id: String,
    pub rodada_id: String,
    pub item_id: Option<String>,
    pub tipo: String,
    pub texto: Option<String>,
    pub criada_em: Ms,
    pub lida_em: Option<Ms>,
    pub resultado: Option<String>,
}

/// Entrada de `POST /api/orquestrador/rodada`. `None` = não muda.
#[derive(Debug, Default, Clone)]
pub struct RodadaEntrada {
    pub session_id: String,
    pub dia: String,
    pub versao_prompt: Option<String>,
    pub fase: Option<String>,
    pub onda_atual: Option<i64>,
    pub relatorio_path: Option<String>,
}

/// Entrada de um item de `POST /api/orquestrador/itens`. `None` = não muda; `Some("")` apaga o
/// campo de texto opcional.
#[derive(Debug, Default, Clone)]
pub struct ItemEntrada {
    pub chave: String,
    pub task_id: Option<String>,
    pub titulo: Option<String>,
    pub grupo: Option<String>,
    pub coluna: Option<String>,
    pub onda: Option<i64>,
    pub agente: Option<String>,
    pub agente_id: Option<String>,
    pub modelo: Option<String>,
    pub passo: Option<String>,
    pub arquivo: Option<String>,
    pub acao: Option<String>,
    pub decisao: Option<String>,
    pub hora_marcada: Option<String>,
}

fn banco<T>(r: Result<T, sqlx::Error>) -> Resultado<T> {
    r.map_err(Erro::de_sqlx)
}

/// Grava um evento na transação. Uma linha só; a rota já limpou o texto.
async fn gravar_evento(
    tx: &mut sqlx::SqliteConnection,
    rodada_id: &str,
    item_id: Option<&str>,
    tipo: &str,
    texto: &str,
    agora: Ms,
) -> Resultado<()> {
    banco(
        sqlx::query(
            r#"INSERT INTO "OrqEvento" ("id", "rodadaId", "itemId", "tipo", "texto", "criadoEm") VALUES (?, ?, ?, ?, ?, ?)"#,
        )
        .bind(cuid::novo())
        .bind(rodada_id)
        .bind(item_id)
        .bind(tipo)
        .bind(texto)
        .bind(agora)
        .execute(tx)
        .await,
    )?;
    Ok(())
}

async fn tocar_rodada(tx: &mut sqlx::SqliteConnection, rodada_id: &str, agora: Ms) -> Resultado<()> {
    banco(
        sqlx::query(r#"UPDATE "OrqRodada" SET "atualizadaEm" = ? WHERE "id" = ?"#)
            .bind(agora)
            .bind(rodada_id)
            .execute(tx)
            .await,
    )?;
    Ok(())
}

pub async fn rodada_por_id(pool: &SqlitePool, id: &str) -> Resultado<Option<Rodada>> {
    banco(
        sqlx::query_as::<_, Rodada>(r#"SELECT * FROM "OrqRodada" WHERE "id" = ?"#)
            .bind(id)
            .fetch_optional(pool)
            .await,
    )
}

/// A rodada mais recente que não está fechada; sem nenhuma aberta, a última de todas.
pub async fn rodada_mais_recente(pool: &SqlitePool) -> Resultado<Option<Rodada>> {
    let aberta = banco(
        sqlx::query_as::<_, Rodada>(
            r#"SELECT * FROM "OrqRodada" WHERE "fase" <> 'fechada' ORDER BY "atualizadaEm" DESC, rowid DESC LIMIT 1"#,
        )
        .fetch_optional(pool)
        .await,
    )?;
    if aberta.is_some() {
        return Ok(aberta);
    }
    banco(
        sqlx::query_as::<_, Rodada>(r#"SELECT * FROM "OrqRodada" ORDER BY "atualizadaEm" DESC, rowid DESC LIMIT 1"#)
            .fetch_optional(pool)
            .await,
    )
}

pub async fn rodadas_recentes(pool: &SqlitePool, limite: i64) -> Resultado<Vec<Rodada>> {
    banco(
        sqlx::query_as::<_, Rodada>(r#"SELECT * FROM "OrqRodada" ORDER BY "atualizadaEm" DESC, rowid DESC LIMIT ?"#)
            .bind(limite)
            .fetch_all(pool)
            .await,
    )
}

/// Cria a rodada ou atualiza a que tem o mesmo (`sessionId`, `dia`). Mudar a `fase` gera um evento.
pub async fn upsert_rodada(pool: &SqlitePool, e: RodadaEntrada) -> Resultado<Rodada> {
    let agora = Ms::agora();
    let mut tx = banco(pool.begin().await)?;
    let existente = banco(
        sqlx::query_as::<_, Rodada>(r#"SELECT * FROM "OrqRodada" WHERE "sessionId" = ? AND "dia" = ?"#)
            .bind(&e.session_id)
            .bind(&e.dia)
            .fetch_optional(&mut *tx)
            .await,
    )?;
    let id = match existente {
        None => {
            let id = cuid::novo();
            let fase = e.fase.clone().unwrap_or_else(|| "triagem".to_string());
            banco(
                sqlx::query(
                    r#"INSERT INTO "OrqRodada" ("id", "sessionId", "dia", "versaoPrompt", "fase", "ondaAtual", "relatorioPath", "iniciadaEm", "atualizadaEm")
                       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
                )
                .bind(&id)
                .bind(&e.session_id)
                .bind(&e.dia)
                .bind(e.versao_prompt.as_deref().filter(|s| !s.is_empty()))
                .bind(&fase)
                .bind(e.onda_atual.unwrap_or(0))
                .bind(e.relatorio_path.as_deref().filter(|s| !s.is_empty()))
                .bind(agora)
                .bind(agora)
                .execute(&mut *tx)
                .await,
            )?;
            gravar_evento(&mut tx, &id, None, "fase", &format!("rodada aberta em {fase}"), agora).await?;
            id
        }
        Some(r) => {
            banco(
                sqlx::query(
                    r#"UPDATE "OrqRodada" SET
                         "versaoPrompt" = CASE WHEN ?1 IS NULL THEN "versaoPrompt" ELSE NULLIF(?1, '') END,
                         "fase" = COALESCE(?2, "fase"),
                         "ondaAtual" = COALESCE(?3, "ondaAtual"),
                         "relatorioPath" = CASE WHEN ?4 IS NULL THEN "relatorioPath" ELSE NULLIF(?4, '') END,
                         "atualizadaEm" = ?5
                       WHERE "id" = ?6"#,
                )
                .bind(e.versao_prompt.as_deref())
                .bind(e.fase.as_deref())
                .bind(e.onda_atual)
                .bind(e.relatorio_path.as_deref())
                .bind(agora)
                .bind(&r.id)
                .execute(&mut *tx)
                .await,
            )?;
            if let Some(nova) = e.fase.as_deref().filter(|f| *f != r.fase) {
                gravar_evento(&mut tx, &r.id, None, "fase", &format!("fase: {} para {nova}", r.fase), agora).await?;
            }
            if let Some(onda) = e.onda_atual.filter(|o| *o != r.onda_atual) {
                gravar_evento(&mut tx, &r.id, None, "onda", &format!("onda {onda}"), agora).await?;
            }
            r.id
        }
    };
    let r = banco(
        sqlx::query_as::<_, Rodada>(r#"SELECT * FROM "OrqRodada" WHERE "id" = ?"#)
            .bind(&id)
            .fetch_one(&mut *tx)
            .await,
    )?;
    banco(tx.commit().await)?;
    Ok(r)
}

/// `taskId` que não existe na tabela `Task` vira `NULL`: o quadro nunca derruba o lote por causa
/// de uma tarefa apagada.
async fn task_existente(tx: &mut sqlx::SqliteConnection, task_id: Option<&str>) -> Resultado<Option<String>> {
    let Some(id) = task_id.filter(|s| !s.is_empty()) else { return Ok(None) };
    let linha = banco(
        sqlx::query(r#"SELECT "id" FROM "Task" WHERE "id" = ?"#).bind(id).fetch_optional(tx).await,
    )?;
    Ok(linha.map(|l| l.get::<String, _>("id")))
}

/// Upsert por (`rodadaId`, `chave`). Devolve os itens gravados, na ordem da entrada. Erro de
/// domínio: rodada inexistente.
pub async fn upsert_itens(pool: &SqlitePool, rodada_id: &str, itens: Vec<ItemEntrada>) -> Resultado<Vec<Item>> {
    let agora = Ms::agora();
    let mut tx = banco(pool.begin().await)?;
    let achou = banco(
        sqlx::query(r#"SELECT 1 AS "x" FROM "OrqRodada" WHERE "id" = ?"#).bind(rodada_id).fetch_optional(&mut *tx).await,
    )?;
    if achou.is_none() {
        return Err(Erro::NaoEncontrado(format!("rodada {rodada_id}")));
    }
    let mut saida = Vec::with_capacity(itens.len());
    for e in itens {
        let atual = banco(
            sqlx::query_as::<_, Item>(r#"SELECT * FROM "OrqItem" WHERE "rodadaId" = ? AND "chave" = ?"#)
                .bind(rodada_id)
                .bind(&e.chave)
                .fetch_optional(&mut *tx)
                .await,
        )?;
        let task_id = task_existente(&mut tx, e.task_id.as_deref()).await?;
        match atual {
            None => {
                let id = cuid::novo();
                let coluna = e.coluna.clone().unwrap_or_else(|| "triagem".to_string());
                banco(
                    sqlx::query(
                        r#"INSERT INTO "OrqItem" ("id", "rodadaId", "taskId", "chave", "titulo", "grupo", "coluna", "onda",
                             "agente", "agenteId", "modelo", "passo", "arquivo", "acao", "decisao", "horaMarcada", "colunaDesde", "atualizadoEm")
                           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
                    )
                    .bind(&id)
                    .bind(rodada_id)
                    .bind(task_id.as_deref())
                    .bind(&e.chave)
                    .bind(e.titulo.as_deref().filter(|s| !s.is_empty()).unwrap_or(&e.chave))
                    .bind(e.grupo.as_deref().unwrap_or("1"))
                    .bind(&coluna)
                    .bind(e.onda)
                    .bind(e.agente.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.agente_id.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.modelo.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.passo.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.arquivo.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.acao.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.decisao.as_deref().filter(|s| !s.is_empty()))
                    .bind(e.hora_marcada.as_deref().filter(|s| !s.is_empty()))
                    .bind(agora)
                    .bind(agora)
                    .execute(&mut *tx)
                    .await,
                )?;
                gravar_evento(&mut tx, rodada_id, Some(&id), "criado", &format!("entrou em {coluna}"), agora).await?;
                if let Some(p) = e.passo.as_deref().filter(|s| !s.is_empty()) {
                    gravar_evento(&mut tx, rodada_id, Some(&id), "passo", p, agora).await?;
                }
                saida.push(id);
            }
            Some(a) => {
                let nova_coluna = e.coluna.as_deref().filter(|c| *c != a.coluna);
                banco(
                    sqlx::query(
                        r#"UPDATE "OrqItem" SET
                             "taskId" = COALESCE(?1, "taskId"),
                             "titulo" = COALESCE(NULLIF(?2, ''), "titulo"),
                             "grupo" = COALESCE(?3, "grupo"),
                             "coluna" = COALESCE(?4, "coluna"),
                             "onda" = COALESCE(?5, "onda"),
                             "agente" = CASE WHEN ?6 IS NULL THEN "agente" ELSE NULLIF(?6, '') END,
                             "agenteId" = CASE WHEN ?7 IS NULL THEN "agenteId" ELSE NULLIF(?7, '') END,
                             "modelo" = CASE WHEN ?8 IS NULL THEN "modelo" ELSE NULLIF(?8, '') END,
                             "passo" = CASE WHEN ?9 IS NULL THEN "passo" ELSE NULLIF(?9, '') END,
                             "arquivo" = CASE WHEN ?10 IS NULL THEN "arquivo" ELSE NULLIF(?10, '') END,
                             "acao" = CASE WHEN ?11 IS NULL THEN "acao" ELSE NULLIF(?11, '') END,
                             "decisao" = CASE WHEN ?12 IS NULL THEN "decisao" ELSE NULLIF(?12, '') END,
                             "horaMarcada" = CASE WHEN ?13 IS NULL THEN "horaMarcada" ELSE NULLIF(?13, '') END,
                             "colunaDesde" = CASE WHEN ?14 THEN ?15 ELSE "colunaDesde" END,
                             "atualizadoEm" = ?15
                           WHERE "id" = ?16"#,
                    )
                    .bind(task_id.as_deref())
                    .bind(e.titulo.as_deref())
                    .bind(e.grupo.as_deref())
                    .bind(e.coluna.as_deref())
                    .bind(e.onda)
                    .bind(e.agente.as_deref())
                    .bind(e.agente_id.as_deref())
                    .bind(e.modelo.as_deref())
                    .bind(e.passo.as_deref())
                    .bind(e.arquivo.as_deref())
                    .bind(e.acao.as_deref())
                    .bind(e.decisao.as_deref())
                    .bind(e.hora_marcada.as_deref())
                    .bind(nova_coluna.is_some())
                    .bind(agora)
                    .bind(&a.id)
                    .execute(&mut *tx)
                    .await,
                )?;
                if let Some(nova) = nova_coluna {
                    gravar_evento(&mut tx, rodada_id, Some(&a.id), "coluna", &format!("{} para {nova}", a.coluna), agora)
                        .await?;
                }
                if let Some(p) = e.passo.as_deref().filter(|p| !p.is_empty() && Some(*p) != a.passo.as_deref()) {
                    gravar_evento(&mut tx, rodada_id, Some(&a.id), "passo", p, agora).await?;
                }
                saida.push(a.id);
            }
        }
    }
    tocar_rodada(&mut tx, rodada_id, agora).await?;
    let mut itens_gravados = Vec::with_capacity(saida.len());
    for id in &saida {
        let i = banco(
            sqlx::query_as::<_, Item>(r#"SELECT * FROM "OrqItem" WHERE "id" = ?"#).bind(id).fetch_one(&mut *tx).await,
        )?;
        itens_gravados.push(i);
    }
    banco(tx.commit().await)?;
    Ok(itens_gravados)
}

/// Acrescenta uma linha do tempo. `chave` liga o evento a um item da rodada (se existir; senão o
/// evento fica solto na rodada). Erro de domínio: rodada inexistente.
pub async fn registrar_evento(
    pool: &SqlitePool,
    rodada_id: &str,
    chave: Option<&str>,
    tipo: &str,
    texto: &str,
) -> Resultado<Evento> {
    let agora = Ms::agora();
    let mut tx = banco(pool.begin().await)?;
    let achou = banco(
        sqlx::query(r#"SELECT 1 AS "x" FROM "OrqRodada" WHERE "id" = ?"#).bind(rodada_id).fetch_optional(&mut *tx).await,
    )?;
    if achou.is_none() {
        return Err(Erro::NaoEncontrado(format!("rodada {rodada_id}")));
    }
    let item_id: Option<String> = match chave.filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => banco(
            sqlx::query(r#"SELECT "id" FROM "OrqItem" WHERE "rodadaId" = ? AND "chave" = ?"#)
                .bind(rodada_id)
                .bind(c)
                .fetch_optional(&mut *tx)
                .await,
        )?
        .map(|l| l.get::<String, _>("id")),
    };
    let id = cuid::novo();
    banco(
        sqlx::query(
            r#"INSERT INTO "OrqEvento" ("id", "rodadaId", "itemId", "tipo", "texto", "criadoEm") VALUES (?, ?, ?, ?, ?, ?)"#,
        )
        .bind(&id)
        .bind(rodada_id)
        .bind(item_id.as_deref())
        .bind(tipo)
        .bind(texto)
        .bind(agora)
        .execute(&mut *tx)
        .await,
    )?;
    tocar_rodada(&mut tx, rodada_id, agora).await?;
    let ev = banco(
        sqlx::query_as::<_, Evento>(r#"SELECT * FROM "OrqEvento" WHERE "id" = ?"#).bind(&id).fetch_one(&mut *tx).await,
    )?;
    banco(tx.commit().await)?;
    Ok(ev)
}

/// Itens da rodada com a junção em `Task`, na ordem em que entraram na coluna atual.
pub async fn itens_com_tarefa(pool: &SqlitePool, rodada_id: &str) -> Resultado<Vec<ItemComTarefa>> {
    banco(
        sqlx::query_as::<_, ItemComTarefa>(
            r#"SELECT i.*, t."status" AS "status", t."deadline" AS "deadline", t."plannedFor" AS "plannedFor",
                      t."workspace" AS "workspace", t."sourcePath" AS "sourcePath"
               FROM "OrqItem" i LEFT JOIN "Task" t ON t."id" = i."taskId"
               WHERE i."rodadaId" = ?
               ORDER BY i."colunaDesde" ASC, i.rowid ASC"#,
        )
        .bind(rodada_id)
        .fetch_all(pool)
        .await,
    )
}

/// Os eventos mais novos primeiro.
pub async fn eventos_recentes(pool: &SqlitePool, rodada_id: &str, limite: i64) -> Resultado<Vec<Evento>> {
    banco(
        sqlx::query_as::<_, Evento>(
            r#"SELECT * FROM "OrqEvento" WHERE "rodadaId" = ? ORDER BY "criadoEm" DESC, rowid DESC LIMIT ?"#,
        )
        .bind(rodada_id)
        .bind(limite)
        .fetch_all(pool)
        .await,
    )
}

/// Ações ainda não lidas pela orquestradora (Fatia 3 grava; a Fatia 1 só lê).
pub async fn acoes_pendentes(pool: &SqlitePool, rodada_id: &str) -> Resultado<Vec<Acao>> {
    banco(
        sqlx::query_as::<_, Acao>(
            r#"SELECT * FROM "OrqAcao" WHERE "rodadaId" = ? AND "lidaEm" IS NULL ORDER BY "criadaEm" ASC, rowid ASC"#,
        )
        .bind(rodada_id)
        .fetch_all(pool)
        .await,
    )
}
