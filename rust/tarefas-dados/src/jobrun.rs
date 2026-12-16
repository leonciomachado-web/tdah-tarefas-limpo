//! `JobRun`: `lib/jobrun.ts`, mais as consultas de `jobDigest.ts` e
//! `jobSessoesVarredura.ts`. Os `findFirst` sem `orderBy` ficam sem ORDER BY,
//! como o Prisma manda ao SQLite.

use sqlx::SqlitePool;

use crate::cuid;
use crate::modelos::JobRun;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

const DOIS_DIAS_MS: i64 = 2 * 24 * 60 * 60 * 1000;

/// `startJobRun`: nasce como "error"/"em andamento" até o `finishJobRun`.
pub async fn iniciar(pool: &SqlitePool, job_name: &str, scheduled_for: &str) -> Resultado<JobRun> {
    sqlx::query_as::<_, JobRun>(
        r#"INSERT INTO "JobRun" ("id", "jobName", "scheduledFor", "startedAt", "status", "detail")
           VALUES (?, ?, ?, ?, 'error', 'em andamento') RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(job_name)
    .bind(scheduled_for)
    .bind(Ms::agora())
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}

pub async fn finalizar(pool: &SqlitePool, id: &str, status: &str, detail: Option<&str>) -> Resultado<JobRun> {
    sqlx::query_as::<_, JobRun>(
        r#"UPDATE "JobRun" SET "finishedAt" = ?, "status" = ?, "detail" = ? WHERE "id" = ? RETURNING *"#,
    )
    .bind(Ms::agora())
    .bind(status)
    .bind(detail)
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?
    .ok_or_else(|| Erro::NaoEncontrado(format!("JobRun {id}")))
}

async fn um(pool: &SqlitePool, sql: &str, binds: &[&str]) -> Resultado<Option<JobRun>> {
    let mut q = sqlx::query_as::<_, JobRun>(sql);
    for b in binds {
        q = q.bind(*b);
    }
    q.fetch_optional(pool).await.map_err(Erro::de_sqlx)
}

/// `getJobRun`: o mais recente de qualquer status.
pub async fn buscar(pool: &SqlitePool, job_name: &str, scheduled_for: &str) -> Resultado<Option<JobRun>> {
    um(
        pool,
        r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "scheduledFor" = ?) ORDER BY "startedAt" DESC LIMIT 1"#,
        &[job_name, scheduled_for],
    )
    .await
}

/// `hasSuccessfulRun` (sem `orderBy`).
pub async fn algum_ok(pool: &SqlitePool, job_name: &str, scheduled_for: &str) -> Resultado<Option<JobRun>> {
    um(
        pool,
        r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "scheduledFor" = ? AND "status" = 'ok') LIMIT 1"#,
        &[job_name, scheduled_for],
    )
    .await
}

/// `getSuccessfulJobRun`: o "ok" mais antigo.
pub async fn primeiro_ok(pool: &SqlitePool, job_name: &str, scheduled_for: &str) -> Resultado<Option<JobRun>> {
    um(
        pool,
        r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "scheduledFor" = ? AND "status" = 'ok') ORDER BY "startedAt" ASC LIMIT 1"#,
        &[job_name, scheduled_for],
    )
    .await
}

/// `getJobRunOkAnterior` de `jobDigest.ts`: só o `scheduledFor`.
pub async fn ok_anterior_do_digest(pool: &SqlitePool, hoje: &str) -> Resultado<Option<String>> {
    Ok(um(
        pool,
        r#"SELECT * FROM "JobRun" WHERE ("jobName" = 'digest' AND "status" = 'ok' AND "scheduledFor" < ?) ORDER BY "scheduledFor" DESC LIMIT 1"#,
        &[hoje],
    )
    .await?
    .map(|r| r.scheduled_for))
}

/// `detail: { contains }`: o Prisma manda `LIKE '%trecho%'` SEM escapar `%`
/// e `_`, e o LIKE do SQLite ignora caixa em ASCII. Repetido de propósito.
pub async fn ok_com_detalhe(pool: &SqlitePool, job_name: &str, trecho: &str) -> Resultado<Option<JobRun>> {
    let padrao = format!("%{trecho}%");
    um(
        pool,
        r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "status" = 'ok' AND "detail" LIKE ?) LIMIT 1"#,
        &[job_name, &padrao],
    )
    .await
}

/// `listAlertasNaoResolvidos`: por jobName visto nos últimos 2 dias, o erro
/// mais recente que nenhum "ok" posterior superou; do mais novo ao mais velho.
/// O `distinct` do Prisma no SQLite roda em memória (fica a 1ª ocorrência na
/// ordem do SELECT sem ORDER BY); aqui igual.
pub async fn alertas_nao_resolvidos(pool: &SqlitePool) -> Resultado<Vec<JobRun>> {
    let desde = Ms(Ms::agora().0 - DOIS_DIAS_MS);
    let nomes: Vec<String> = sqlx::query_scalar(r#"SELECT "jobName" FROM "JobRun" WHERE "startedAt" >= ?"#)
        .bind(desde)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    let mut vistos: Vec<String> = Vec::new();
    for n in nomes {
        if !vistos.contains(&n) {
            vistos.push(n);
        }
    }
    let mut fora: Vec<JobRun> = Vec::new();
    for nome in vistos {
        let ultimo_erro = sqlx::query_as::<_, JobRun>(
            r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "status" = 'error' AND "startedAt" >= ?) ORDER BY "startedAt" DESC LIMIT 1"#,
        )
        .bind(&nome)
        .bind(desde)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?;
        let Some(erro) = ultimo_erro else { continue };
        let superado = sqlx::query_as::<_, JobRun>(
            r#"SELECT * FROM "JobRun" WHERE ("jobName" = ? AND "status" = 'ok' AND "startedAt" > ?) LIMIT 1"#,
        )
        .bind(&nome)
        .bind(erro.started_at)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?;
        if superado.is_none() {
            fora.push(erro);
        }
    }
    // `Array.sort` do JS é estável; `sort_by_key` do Rust também.
    fora.sort_by_key(|r| std::cmp::Reverse(r.started_at.0));
    Ok(fora)
}
