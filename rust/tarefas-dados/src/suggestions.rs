//! `Suggestion`: `lib/suggestions.ts` e as duas leituras de `arquivoTarefas.ts`.
//! Os `findMany` daqui não têm `orderBy` no Prisma: ficam sem ORDER BY.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sqlx::{FromRow, QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::{Suggestion, Task};
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// O `data` de `prisma.suggestion.create` (o `input` já validado).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestionNova {
    pub task_id: Option<String>,
    pub kind: String,
    pub value: String,
    pub rationale: String,
    pub batch_id: Option<String>,
}

pub async fn criar(pool: &SqlitePool, s: SuggestionNova) -> Resultado<Suggestion> {
    sqlx::query_as::<_, Suggestion>(
        r#"INSERT INTO "Suggestion" ("id", "taskId", "kind", "value", "rationale", "batchId", "status", "createdAt")
           VALUES (?, ?, ?, ?, ?, ?, 'pending', ?) RETURNING *"#,
    )
    .bind(cuid::novo())
    .bind(s.task_id)
    .bind(s.kind)
    .bind(s.value)
    .bind(s.rationale)
    .bind(s.batch_id)
    .bind(Ms::agora())
    .fetch_one(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// Uma Suggestion com `include: { task: true }`: os campos dela e, no fim,
/// `"task"` (objeto ou null), na ordem em que o Prisma imprime.
#[derive(Debug)]
pub struct ComTask {
    pub sugestao: Suggestion,
    pub task: Option<Task>,
}

impl Serialize for ComTask {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut m: Map<String, Value> = match json!(self.sugestao) {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        m.insert("task".into(), json!(self.task));
        Value::Object(m).serialize(s)
    }
}

/// O `include` do Prisma: uma 2ª consulta `Task WHERE id IN (...)`.
async fn incluir_task(pool: &SqlitePool, sugestoes: Vec<Suggestion>) -> Resultado<Vec<ComTask>> {
    let mut ids: Vec<String> = Vec::new();
    for s in &sugestoes {
        if let Some(t) = &s.task_id
            && !ids.contains(t)
        {
            ids.push(t.clone());
        }
    }
    let mut tasks: Vec<Task> = Vec::new();
    if !ids.is_empty() {
        let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "Task" WHERE "id" IN ("#);
        let mut sep = qb.separated(", ");
        for id in &ids {
            sep.push_bind(id.clone());
        }
        qb.push(")");
        tasks = qb.build_query_as::<Task>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    }
    Ok(sugestoes
        .into_iter()
        .map(|s| {
            let task = s.task_id.as_ref().and_then(|id| tasks.iter().find(|t| &t.id == id).cloned());
            ComTask { sugestao: s, task }
        })
        .collect())
}

/// `listSuggestions`: com `status = "pending"`, tira a sugestão obsoleta
/// (a Task mudou depois dela: `task.updatedAt > createdAt`).
pub async fn listar(pool: &SqlitePool, task_id: Option<&str>, status: Option<&str>) -> Resultado<Vec<ComTask>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "Suggestion" WHERE 1=1"#);
    if let Some(t) = task_id {
        qb.push(r#" AND "taskId" = "#).push_bind(t.to_string());
    }
    if let Some(s) = status {
        qb.push(r#" AND "status" = "#).push_bind(s.to_string());
    }
    let sugestoes = qb.build_query_as::<Suggestion>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    let com = incluir_task(pool, sugestoes).await?;
    if status != Some("pending") {
        return Ok(com);
    }
    Ok(com
        .into_iter()
        .filter(|c| c.task.as_ref().is_none_or(|t| t.updated_at.0 <= c.sugestao.created_at.0))
        .collect())
}

/// `findUniqueOrThrow({ where: { id }, include: { task: true } })`.
pub async fn buscar_com_task(pool: &SqlitePool, id: &str) -> Resultado<ComTask> {
    let s = sqlx::query_as::<_, Suggestion>(r#"SELECT * FROM "Suggestion" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| Erro::NaoEncontrado(format!("Suggestion {id}")))?;
    Ok(incluir_task(pool, vec![s]).await?.remove(0))
}

/// Aceitar ou rejeitar: `status`, `decidedAt` agora e, no "newTask", o
/// `taskId` da tarefa criada (`Some(None)` grava NULL).
pub async fn decidir(pool: &SqlitePool, id: &str, status: &str, task_id: Option<Option<&str>>) -> Resultado<Suggestion> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"UPDATE "Suggestion" SET "status" = "#);
    qb.push_bind(status.to_string());
    qb.push(r#", "decidedAt" = "#).push_bind(Ms::agora());
    if let Some(t) = task_id {
        qb.push(r#", "taskId" = "#).push_bind(t.map(str::to_string));
    }
    qb.push(r#" WHERE "id" = "#).push_bind(id.to_string()).push(" RETURNING *");
    qb.build_query_as::<Suggestion>()
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| Erro::NaoEncontrado(format!("Suggestion {id}")))
}

#[derive(Debug, Serialize, FromRow)]
#[serde(rename_all = "camelCase")]
#[sqlx(rename_all = "camelCase")]
pub struct SoTaskId {
    pub task_id: Option<String>,
}

/// `arquivoTarefas`: quais destas tasks têm sugestão pendente.
pub async fn pendentes_das_tasks(pool: &SqlitePool, task_ids: &[String]) -> Resultado<Vec<SoTaskId>> {
    if task_ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT "id", "taskId" FROM "Suggestion" WHERE ("taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for id in task_ids {
        sep.push_bind(id.clone());
    }
    qb.push(r#") AND "status" = 'pending')"#);
    qb.build_query_as::<SoTaskId>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

pub async fn listar_da_task(pool: &SqlitePool, task_id: &str) -> Resultado<Vec<Suggestion>> {
    sqlx::query_as::<_, Suggestion>(r#"SELECT * FROM "Suggestion" WHERE "taskId" = ?"#)
        .bind(task_id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `acceptSuggestion` do kind "breakdown", a parte atômica: o `prisma.$transaction`
/// que cria uma subtarefa por título (workspace e `parentId` da task alvo), o
/// evento "criada" de cada uma e marca a sugestão como aceita. Título vazio no
/// meio desfaz TUDO (nenhuma subtarefa fica). A leitura e a validação do JSON
/// de `value` (array de strings) vêm antes da transação e ficam na F3; aqui
/// chegam os títulos já lidos. Transação com `BEGIN IMMEDIATE`, como o Prisma.
pub async fn aceitar_breakdown(pool: &SqlitePool, id: &str, titulos: &[String]) -> Resultado<Vec<Task>> {
    let com = buscar_com_task(pool, id).await?;
    let alvo = com
        .task
        .ok_or_else(|| Erro::NaoEncontrado(format!("Task da Suggestion {id}")))?;
    let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.map_err(Erro::de_sqlx)?;
    let mut criadas: Vec<Task> = Vec::new();
    for bruto in titulos {
        let title = crate::texto::js_trim(bruto);
        if title.is_empty() {
            // `tx` cai sem commit: rollback de tudo o que já entrou.
            return Err(Erro::Recusa(
                "título vazio na lista de breakdown — nenhuma subtarefa é criada".into(),
            ));
        }
        let agora = Ms::agora();
        let nova = sqlx::query_as::<_, Task>(
            r#"INSERT INTO "Task" ("id", "createdAt", "updatedAt", "title", "workspace", "parentId")
               VALUES (?, ?, ?, ?, ?, ?) RETURNING *"#,
        )
        .bind(cuid::novo())
        .bind(agora)
        .bind(agora)
        .bind(title)
        .bind(&alvo.workspace)
        .bind(&alvo.id)
        .fetch_one(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
        sqlx::query(
            r#"INSERT INTO "TaskEvento" ("id", "taskId", "campo", "valorAntigo", "valorNovo", "origem", "createdAt")
               VALUES (?, ?, 'criada', NULL, ?, 'sugestao', ?)"#,
        )
        .bind(cuid::novo())
        .bind(&nova.id)
        .bind(&nova.title)
        .bind(Ms::agora())
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
        criadas.push(nova);
    }
    sqlx::query(r#"UPDATE "Suggestion" SET "status" = 'accepted', "decidedAt" = ? WHERE "id" = ?"#)
        .bind(Ms::agora())
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(Erro::de_sqlx)?;
    tx.commit().await.map_err(Erro::de_sqlx)?;
    Ok(criadas)
}
