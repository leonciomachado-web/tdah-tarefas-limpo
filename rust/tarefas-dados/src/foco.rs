//! `TaskFoco`: próximo passo, onde parei, quem faz e tipo de prazo. Só existe em Rust.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::{FromRow, SqlitePool};

use crate::modelos::dupla;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct Foco {
    pub task_id: String,
    pub proximo_passo: Option<String>,
    pub onde_parei: Option<String>,
    pub onde_parei_em: Option<Ms>,
    pub quem_faz: Option<String>,
    pub prazo_tipo: Option<String>,
    pub atualizado_em: Ms,
}

impl Foco {
    pub fn vazio(task_id: &str) -> Self {
        Foco {
            task_id: task_id.into(),
            proximo_passo: None,
            onde_parei: None,
            onde_parei_em: None,
            quem_faz: None,
            prazo_tipo: None,
            atualizado_em: Ms(0),
        }
    }
}

/// Ausente = não mexe; `null` = apaga.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FocoParcial {
    #[serde(default, deserialize_with = "dupla")]
    pub proximo_passo: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub onde_parei: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub quem_faz: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub prazo_tipo: Option<Option<String>>,
}

pub async fn buscar(pool: &SqlitePool, task_id: &str) -> Resultado<Foco> {
    Ok(sqlx::query_as::<_, Foco>(r#"SELECT * FROM "TaskFoco" WHERE "taskId" = ?"#)
        .bind(task_id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .unwrap_or_else(|| Foco::vazio(task_id)))
}

/// Todos, por id da tarefa: as telas juntam em memória.
pub async fn mapa(pool: &SqlitePool) -> Resultado<HashMap<String, Foco>> {
    let v = sqlx::query_as::<_, Foco>(r#"SELECT * FROM "TaskFoco""#).fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    Ok(v.into_iter().map(|f| (f.task_id.clone(), f)).collect())
}

/// Grava e devolve como estava antes. Tarefa inexistente dá `ChaveEstrangeira`.
pub async fn gravar(pool: &SqlitePool, task_id: &str, p: FocoParcial, agora: Ms) -> Resultado<(Foco, Foco)> {
    let antes = buscar(pool, task_id).await?;
    let mut f = antes.clone();
    if let Some(v) = p.proximo_passo {
        f.proximo_passo = v;
    }
    if let Some(v) = p.onde_parei {
        f.onde_parei_em = v.is_some().then_some(agora);
        f.onde_parei = v;
    }
    if let Some(v) = p.quem_faz {
        f.quem_faz = v;
    }
    if let Some(v) = p.prazo_tipo {
        f.prazo_tipo = v;
    }
    f.atualizado_em = agora;
    por(pool, &f).await?;
    Ok((antes, f))
}

/// Grava a linha inteira (usado também para restaurar do arquivo).
pub async fn por(pool: &SqlitePool, f: &Foco) -> Resultado<()> {
    sqlx::query(
        r#"INSERT INTO "TaskFoco" ("taskId", "proximoPasso", "ondeParei", "ondePareiEm", "quemFaz", "prazoTipo", "atualizadoEm")
           VALUES (?, ?, ?, ?, ?, ?, ?)
           ON CONFLICT ("taskId") DO UPDATE SET "proximoPasso" = excluded."proximoPasso", "ondeParei" = excluded."ondeParei",
             "ondePareiEm" = excluded."ondePareiEm", "quemFaz" = excluded."quemFaz", "prazoTipo" = excluded."prazoTipo",
             "atualizadoEm" = excluded."atualizadoEm""#,
    )
    .bind(&f.task_id)
    .bind(&f.proximo_passo)
    .bind(&f.onde_parei)
    .bind(f.onde_parei_em)
    .bind(&f.quem_faz)
    .bind(&f.prazo_tipo)
    .bind(f.atualizado_em)
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(())
}
