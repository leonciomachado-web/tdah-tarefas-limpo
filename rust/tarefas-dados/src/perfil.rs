//! `lib/perfilTdah.ts`: perfil (upsert id=1) e observações.

use serde::Deserialize;
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::{PerfilObservacao, PerfilTdah, dupla};
use crate::tempo::Ms;
use crate::{Erro, Resultado};

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PerfilParcial {
    #[serde(default, deserialize_with = "dupla")]
    pub diagnosticos: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub gatilhos: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub regulacao: Option<Option<String>>,
}

pub async fn get_perfil_tdah(pool: &SqlitePool) -> Resultado<PerfilTdah> {
    update_perfil_tdah(pool, PerfilParcial::default()).await
}

pub async fn update_perfil_tdah(pool: &SqlitePool, p: PerfilParcial) -> Resultado<PerfilTdah> {
    let colunas: Vec<(&str, Option<String>)> = [
        ("diagnosticos", p.diagnosticos),
        ("gatilhos", p.gatilhos),
        ("regulacao", p.regulacao),
    ]
    .into_iter()
    .filter_map(|(n, v)| v.map(|v| (n, v)))
    .collect();

    let mut qb = QueryBuilder::<Sqlite>::new(r#"INSERT INTO "PerfilTdah" ("id""#);
    for (n, _) in &colunas {
        qb.push(format!(r#", "{n}""#));
    }
    qb.push(") VALUES (1");
    for (_, v) in &colunas {
        qb.push(", ");
        qb.push_bind(v.clone());
    }
    qb.push(r#") ON CONFLICT ("id") DO "#);
    if colunas.is_empty() {
        qb.push("NOTHING");
    } else {
        qb.push("UPDATE SET ");
        let mut sep = qb.separated(", ");
        for (n, _) in &colunas {
            sep.push(format!(r#""{n}" = excluded."{n}""#));
        }
    }
    qb.build().execute(pool).await.map_err(Erro::de_sqlx)?;
    sqlx::query_as::<_, PerfilTdah>(r#"SELECT * FROM "PerfilTdah" WHERE "id" = 1"#)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `prisma.perfilObservacao.create({ data: { texto, origem } })`.
/// A validação (`origem`, texto vazio) e o `trim` ficam com quem chama.
pub async fn criar_observacao(pool: &SqlitePool, texto: &str, origem: &str) -> Resultado<PerfilObservacao> {
    let obs = PerfilObservacao {
        id: cuid::novo(),
        texto: texto.to_string(),
        origem: origem.to_string(),
        created_at: Ms::agora(),
    };
    sqlx::query(r#"INSERT INTO "PerfilObservacao" ("id", "texto", "origem", "createdAt") VALUES (?, ?, ?, ?)"#)
        .bind(&obs.id)
        .bind(&obs.texto)
        .bind(&obs.origem)
        .bind(obs.created_at)
        .execute(pool)
        .await
        .map_err(Erro::de_sqlx)?;
    Ok(obs)
}

/// `findMany({ where: { origem?, createdAt: { gte: desde }? }, orderBy: { createdAt: "desc" } })`.
pub async fn listar_observacoes(
    pool: &SqlitePool,
    origem: Option<&str>,
    desde: Option<Ms>,
) -> Resultado<Vec<PerfilObservacao>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "PerfilObservacao" WHERE 1=1"#);
    if let Some(o) = origem {
        qb.push(r#" AND "origem" = "#).push_bind(o.to_string());
    }
    if let Some(d) = desde {
        qb.push(r#" AND "createdAt" >= "#).push_bind(d);
    }
    qb.push(r#" ORDER BY "createdAt" DESC"#);
    qb.build_query_as::<PerfilObservacao>()
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}
