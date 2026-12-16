//! `lib/settings.ts`: `getSettings` e `updateSettings` (upsert da linha id=1).

use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::modelos::{Settings, dupla};
use crate::{Erro, Resultado};

/// Valor de coluna para SQL montado em tempo de execução.
#[derive(Debug, Clone)]
pub enum Valor {
    Texto(Option<String>),
    Int(Option<i64>),
    Real(Option<f64>),
}

pub fn ligar(qb: &mut QueryBuilder<'_, Sqlite>, v: Valor) {
    match v {
        Valor::Texto(x) => qb.push_bind(x),
        Valor::Int(x) => qb.push_bind(x),
        Valor::Real(x) => qb.push_bind(x),
    };
}

/// `Partial<Settings>` do TS.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsParcial {
    pub work_start: Option<String>,
    pub work_end: Option<String>,
    pub lunch_min: Option<i64>,
    pub day_start_offset_h: Option<i64>,
    #[serde(default, deserialize_with = "dupla")]
    pub paused_until: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub meta_custo5h_usd: Option<Option<f64>>,
    #[serde(default, deserialize_with = "dupla")]
    pub meta_custo7d_usd: Option<Option<f64>>,
    #[serde(default, deserialize_with = "dupla")]
    pub meta_tokens5h: Option<Option<i64>>,
}

impl SettingsParcial {
    fn colunas(self) -> Vec<(&'static str, Valor)> {
        let mut c = Vec::new();
        if let Some(v) = self.work_start {
            c.push(("workStart", Valor::Texto(Some(v))));
        }
        if let Some(v) = self.work_end {
            c.push(("workEnd", Valor::Texto(Some(v))));
        }
        if let Some(v) = self.lunch_min {
            c.push(("lunchMin", Valor::Int(Some(v))));
        }
        if let Some(v) = self.day_start_offset_h {
            c.push(("dayStartOffsetH", Valor::Int(Some(v))));
        }
        if let Some(v) = self.paused_until {
            c.push(("pausedUntil", Valor::Texto(v)));
        }
        if let Some(v) = self.meta_custo5h_usd {
            c.push(("metaCusto5hUsd", Valor::Real(v)));
        }
        if let Some(v) = self.meta_custo7d_usd {
            c.push(("metaCusto7dUsd", Valor::Real(v)));
        }
        if let Some(v) = self.meta_tokens5h {
            c.push(("metaTokens5h", Valor::Int(v)));
        }
        c
    }
}

async fn ler(pool: &SqlitePool) -> Resultado<Settings> {
    sqlx::query_as::<_, Settings>(r#"SELECT * FROM "Settings" WHERE "id" = 1"#)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

pub async fn get_settings(pool: &SqlitePool) -> Resultado<Settings> {
    update_settings(pool, SettingsParcial::default()).await
}

pub async fn update_settings(pool: &SqlitePool, parcial: SettingsParcial) -> Resultado<Settings> {
    let colunas = parcial.colunas();
    let mut qb = QueryBuilder::<Sqlite>::new(r#"INSERT INTO "Settings" ("id""#);
    for (nome, _) in &colunas {
        qb.push(format!(r#", "{nome}""#));
    }
    qb.push(") VALUES (1");
    for (_, v) in colunas.iter().cloned() {
        qb.push(", ");
        ligar(&mut qb, v);
    }
    qb.push(r#") ON CONFLICT ("id") DO "#);
    if colunas.is_empty() {
        qb.push("NOTHING");
    } else {
        qb.push("UPDATE SET ");
        for (i, (nome, _)) in colunas.iter().enumerate() {
            if i > 0 {
                qb.push(", ");
            }
            qb.push(format!(r#""{nome}" = excluded."{nome}""#));
        }
    }
    qb.build().execute(pool).await.map_err(Erro::de_sqlx)?;
    ler(pool).await
}
