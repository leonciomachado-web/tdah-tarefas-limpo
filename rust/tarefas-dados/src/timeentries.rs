//! `TimeEntry`: `lib/timeEntries.ts` (o timer por tarefa).
//!
//! Toda transação interativa do Prisma no SQLite abre com `BEGIN IMMEDIATE`
//! (conferido no log de 30/11/2026): a trava de escrita vem ANTES da leitura,
//! e é isso que mantém a regra "no máximo 1 entrada aberta no banco inteiro"
//! quando duas chamadas chegam juntas. Aqui se usa o mesmo `BEGIN IMMEDIATE`.

use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqliteConnection, SqlitePool};

use crate::casos;
use crate::cuid;
use crate::modelos::TimeEntry;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// `TOLERANCIA_TIMER_MS`: passou de 6h aberta, presume-se esquecida.
pub const TOLERANCIA_TIMER_MS: i64 = 6 * 60 * 60 * 1000;

const SO_ABERTA: &str = r#"SELECT * FROM "TimeEntry" WHERE "endedAt" IS NULL LIMIT 1"#;

/// `cortarEntradasVencidas`: fecha cada entrada aberta cujo início passou do
/// teto, gravando `endedAt = startedAt + 6h` (NUNCA "agora": o corte é
/// silencioso e a duração registrada é sempre exatamente 6h).
/// Devolve quantas fechou. O Prisma faz SELECT e um UPDATE por linha; um só
/// UPDATE dentro da mesma transação deixa o banco igual.
pub async fn cortar_vencidas(pool: &SqlitePool, agora: Ms) -> Resultado<u64> {
    let limite = agora.0 - TOLERANCIA_TIMER_MS;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let n = sqlx::query(
        r#"UPDATE "TimeEntry" SET "endedAt" = "startedAt" + ?, "endReason" = 'corte_automatico'
           WHERE "endedAt" IS NULL AND "startedAt" < ?"#,
    )
    .bind(TOLERANCIA_TIMER_MS)
    .bind(limite)
    .execute(&mut *tx)
    .await
    .map_err(Erro::de_sqlx)?
    .rows_affected();
    tx.commit().await.map_err(Erro::de_sqlx)?;
    Ok(n)
}

async fn fechar(con: &mut SqliteConnection, id: &str, quando: Ms, motivo: &str) -> Resultado<TimeEntry> {
    sqlx::query_as::<_, TimeEntry>(
        r#"UPDATE "TimeEntry" SET "endedAt" = ?, "endReason" = ? WHERE "id" = ? RETURNING *"#,
    )
    .bind(quando)
    .bind(motivo)
    .bind(id)
    .fetch_one(con)
    .await
    .map_err(Erro::de_sqlx)
}

/// A entrada aberta, se houver (no máximo uma no banco inteiro). Só lê.
pub async fn aberta(pool: &SqlitePool) -> Resultado<Option<TimeEntry>> {
    sqlx::query_as::<_, TimeEntry>(SO_ABERTA).fetch_optional(pool).await.map_err(Erro::de_sqlx)
}

/// `startTimeEntry`: abre o timer de `task_id`. `None` se a tarefa não existe.
/// Ordem: corta as vencidas; reaproveita a aberta da MESMA tarefa; fecha a de
/// OUTRA tarefa com "trocou" ("corte_automatico" fica só para o esquecimento); cria a nova. Depois, se criou, grava o
/// marco "comecou" na raiz do caso quando esta é a 1ª entrada do caso
/// inteiro. Falha no marco não impede o timer (o TS loga e segue; aqui também).
pub async fn iniciar(pool: &SqlitePool, task_id: &str) -> Resultado<Option<TimeEntry>> {
    let existe: Option<(String,)> = sqlx::query_as(r#"SELECT "id" FROM "Task" WHERE "id" = ?"#)
        .bind(task_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    if existe.is_none() {
        return Ok(None);
    }
    let agora = Ms::agora();
    cortar_vencidas(pool, agora).await?;

    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let aberta = sqlx::query_as::<_, TimeEntry>(SO_ABERTA)
        .fetch_optional(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    if let Some(a) = &aberta {
        if a.task_id == task_id {
            tx.commit().await.map_err(Erro::de_sqlx)?;
            return Ok(aberta);
        }
        fechar(&mut tx, &a.id, agora, "trocou").await?;
    }
    let nova = sqlx::query_as::<_, TimeEntry>(
        r#"INSERT INTO "TimeEntry" ("id", "taskId", "startedAt") VALUES (?, ?, ?) RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(task_id)
    .bind(agora)
    .fetch_one(&mut *tx)
    .await
    .map_err(Erro::de_sqlx)?;
    tx.commit().await.map_err(Erro::de_sqlx)?;

    if let Err(e) = marcar_comeco_do_caso(pool, task_id, nova.started_at).await {
        eprintln!("iniciar: falha ao registrar marco comecou: {e}");
    }
    Ok(Some(nova))
}

async fn marcar_comeco_do_caso(pool: &SqlitePool, task_id: &str, quando: Ms) -> Resultado<()> {
    let Some(raiz) = casos::raiz_do_caso(pool, task_id).await? else {
        return Ok(());
    };
    let ids: Vec<String> = casos::tarefas_do_caso(pool, &raiz.id).await?.into_iter().map(|t| t.id).collect();
    if contar_das_tasks(pool, &ids).await? == 1 {
        casos::registrar_marco(pool, &raiz.id, "comecou", quando).await?;
    }
    Ok(())
}

/// `prisma.timeEntry.count({ where: { taskId: { in: ids } } })`.
pub async fn contar_das_tasks(pool: &SqlitePool, ids: &[String]) -> Resultado<i64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT COUNT(*) FROM "TimeEntry" WHERE "taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id.clone());
    }
    qb.push(")");
    qb.build_query_scalar::<i64>().fetch_one(pool).await.map_err(Erro::de_sqlx)
}

/// `prisma.timeEntry.findMany({ where: { taskId: { in: ids } } })`, sem ORDER BY
/// (como no Prisma). Lista vazia devolve [] sem ir ao banco.
pub async fn listar_das_tasks(pool: &SqlitePool, ids: &[String]) -> Resultado<Vec<TimeEntry>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "TimeEntry" WHERE "taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for id in ids {
        sep.push_bind(id.clone());
    }
    qb.push(")");
    qb.build_query_as::<TimeEntry>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

/// `closeOpenTimeEntry` (`Some(task_id)`) e `closeAnyOpenTimeEntry` (`None`):
/// fecha a entrada aberta com `endedAt = agora` e o motivo. `None` se não há.
pub async fn fechar_aberta(pool: &SqlitePool, task_id: Option<&str>, motivo: &str) -> Resultado<Option<TimeEntry>> {
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let aberta = match task_id {
        Some(t) => {
            sqlx::query_as::<_, TimeEntry>(
                r#"SELECT * FROM "TimeEntry" WHERE "taskId" = ? AND "endedAt" IS NULL LIMIT 1"#,
            )
            .bind(t)
            .fetch_optional(&mut *tx)
            .await
        }
        None => sqlx::query_as::<_, TimeEntry>(SO_ABERTA).fetch_optional(&mut *tx).await,
    }
    .map_err(Erro::de_sqlx)?;
    let r = match aberta {
        Some(a) => Some(fechar(&mut tx, &a.id, Ms::agora(), motivo).await?),
        None => None,
    };
    tx.commit().await.map_err(Erro::de_sqlx)?;
    Ok(r)
}

/// `sumTimeEntriesMs`: soma só os ciclos JÁ FECHADOS da tarefa.
pub async fn somar_ms(pool: &SqlitePool, task_id: &str) -> Resultado<i64> {
    sqlx::query_scalar::<_, i64>(
        r#"SELECT COALESCE(SUM("endedAt" - "startedAt"), 0) FROM "TimeEntry"
           WHERE "taskId" = ? AND "endedAt" IS NOT NULL"#,
    )
    .bind(task_id)
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// Uma linha nova com datas dadas. Usado pela restauração do arquivo (fatia
/// 5b, `createMany`) e para semear cenários. `endedAt`/`endReason` ausentes
/// ficam NULL, como no `create` do Prisma.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TimeEntryNova {
    pub task_id: String,
    pub started_at: Ms,
    pub ended_at: Option<Ms>,
    pub end_reason: Option<String>,
}

pub async fn criar(pool: &SqlitePool, e: TimeEntryNova) -> Resultado<TimeEntry> {
    sqlx::query_as::<_, TimeEntry>(
        r#"INSERT INTO "TimeEntry" ("id", "taskId", "startedAt", "endedAt", "endReason")
           VALUES (?, ?, ?, ?, ?) RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(e.task_id)
    .bind(e.started_at)
    .bind(e.ended_at)
    .bind(e.end_reason)
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}
