//! `Dia`: começar e fechar o dia. Só existe em Rust.

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::modelos::{TaskEvento, TimeEntry};
use crate::tempo::Ms;
use crate::{Erro, Resultado};

pub const MODOS: [&str; 3] = ["normal", "leve", "dificil"];
/// Quantas tarefas se escolhem para o dia.
pub const MAXIMO: usize = 3;

#[derive(Debug, Clone, PartialEq, FromRow)]
#[sqlx(rename_all = "camelCase")]
struct Linha {
    data: String,
    modo: String,
    escolhidas: String,
    primeiro_passo: Option<String>,
    primeira_hora: Option<String>,
    comecou_em: Option<Ms>,
    fechou_em: Option<Ms>,
    atualizado_em: Ms,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dia {
    pub data: String,
    pub modo: String,
    /// Ids de tarefa, em ordem, no máximo [`MAXIMO`].
    pub escolhidas: Vec<String>,
    pub primeiro_passo: Option<String>,
    pub primeira_hora: Option<String>,
    pub comecou_em: Option<Ms>,
    pub fechou_em: Option<Ms>,
    pub atualizado_em: Ms,
}

impl Dia {
    pub fn vazio(data: &str) -> Self {
        Dia {
            data: data.into(),
            modo: "normal".into(),
            escolhidas: Vec::new(),
            primeiro_passo: None,
            primeira_hora: None,
            comecou_em: None,
            fechou_em: None,
            atualizado_em: Ms(0),
        }
    }
}

impl From<Linha> for Dia {
    fn from(l: Linha) -> Self {
        Dia {
            data: l.data,
            modo: l.modo,
            escolhidas: serde_json::from_str(&l.escolhidas).unwrap_or_default(),
            primeiro_passo: l.primeiro_passo,
            primeira_hora: l.primeira_hora,
            comecou_em: l.comecou_em,
            fechou_em: l.fechou_em,
            atualizado_em: l.atualizado_em,
        }
    }
}

pub async fn buscar(pool: &SqlitePool, data: &str) -> Resultado<Option<Dia>> {
    let l = sqlx::query_as::<_, Linha>(r#"SELECT * FROM "Dia" WHERE "data" = ?"#)
        .bind(data)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    Ok(l.map(Dia::from))
}

/// O último dia começado ou fechado antes de `data` (para saber há quantos dias a pessoa não vem).
pub async fn ultimo_antes(pool: &SqlitePool, data: &str) -> Resultado<Option<Dia>> {
    let l = sqlx::query_as::<_, Linha>(
        r#"SELECT * FROM "Dia" WHERE "data" < ? AND ("comecouEm" IS NOT NULL OR "fechouEm" IS NOT NULL) ORDER BY "data" DESC LIMIT 1"#,
    )
    .bind(data)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(l.map(Dia::from))
}

/// Grava a linha inteira.
pub async fn por(pool: &SqlitePool, d: &Dia) -> Resultado<()> {
    let escolhidas = serde_json::to_string(&d.escolhidas).unwrap_or_else(|_| "[]".into());
    sqlx::query(
        r#"INSERT INTO "Dia" ("data", "modo", "escolhidas", "primeiroPasso", "primeiraHora", "comecouEm", "fechouEm", "atualizadoEm")
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)
           ON CONFLICT ("data") DO UPDATE SET "modo" = excluded."modo", "escolhidas" = excluded."escolhidas",
             "primeiroPasso" = excluded."primeiroPasso", "primeiraHora" = excluded."primeiraHora",
             "comecouEm" = excluded."comecouEm", "fechouEm" = excluded."fechouEm", "atualizadoEm" = excluded."atualizadoEm""#,
    )
    .bind(&d.data)
    .bind(&d.modo)
    .bind(escolhidas)
    .bind(&d.primeiro_passo)
    .bind(&d.primeira_hora)
    .bind(d.comecou_em)
    .bind(d.fechou_em)
    .bind(d.atualizado_em)
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(())
}

/// Remove a linha do dia (desfazer um começo que não tinha linha antes).
pub async fn apagar(pool: &SqlitePool, data: &str) -> Resultado<()> {
    sqlx::query(r#"DELETE FROM "Dia" WHERE "data" = ?"#).bind(data).execute(pool).await.map_err(Erro::de_sqlx)?;
    Ok(())
}

/// O último sinal de vida da pessoa: mudança feita na tela, anotação, contador, repetição concluída (vale o
/// meio-dia do dia dela), dia começado ou fechado.
pub async fn ultimo_sinal(pool: &SqlitePool) -> Resultado<Option<Ms>> {
    let v: Option<i64> = sqlx::query_scalar(
        r#"SELECT max(x) FROM (
             SELECT max("createdAt") AS x FROM "TaskEvento" WHERE "origem" = 'ui'
             UNION ALL SELECT max("criadaEm") FROM "Captura" WHERE "origem" <> 'claude'
             UNION ALL SELECT max("startedAt") FROM "TimeEntry"
             UNION ALL SELECT CAST(strftime('%s', max("date") || ' 15:00:00') AS INTEGER) * 1000 FROM "TaskOcorrencia" WHERE "completed" = 1
             UNION ALL SELECT max("comecouEm") FROM "Dia"
             UNION ALL SELECT max("fechouEm") FROM "Dia") WHERE typeof(x) = 'integer'"#,
    )
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(v.map(Ms))
}

/// Mudanças de situação e desistências desde `desde`, na ordem em que aconteceram.
pub async fn conclusoes_desde(pool: &SqlitePool, desde: Ms) -> Resultado<Vec<TaskEvento>> {
    sqlx::query_as::<_, TaskEvento>(
        r#"SELECT * FROM "TaskEvento" WHERE "campo" IN ('status', 'desistiu') AND "createdAt" >= ? ORDER BY "createdAt", rowid"#,
    )
    .bind(desde)
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// Os contadores iniciados desde `desde`.
pub async fn contadores_desde(pool: &SqlitePool, desde: Ms) -> Resultado<Vec<TimeEntry>> {
    sqlx::query_as::<_, TimeEntry>(r#"SELECT * FROM "TimeEntry" WHERE "startedAt" >= ?"#)
        .bind(desde)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}
