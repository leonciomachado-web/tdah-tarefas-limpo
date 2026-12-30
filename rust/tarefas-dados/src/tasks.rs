//! `lib/tasks.ts`: chamadas do Prisma sobre `Task` e `TaskEvento`.

use serde::{Deserialize, Serialize};
use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::cuid;
use crate::modelos::{Task, TaskEvento, dupla};
use crate::settings::{Valor, ligar};
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// O `data` de `prisma.task.create`. Campo ausente = default do banco
/// (`status` "todo", `order` 0); `null` explícito grava NULL, como no Prisma.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskNova {
    pub title: String,
    pub workspace: String,
    pub description: Option<String>,
    pub status: Option<String>,
    pub order: Option<i64>,
    pub planned_for: Option<String>,
    pub planned_time: Option<String>,
    pub deadline: Option<String>,
    pub deadline_time: Option<String>,
    pub estimate_min: Option<i64>,
    pub source_path: Option<String>,
    pub priority: Option<String>,
    pub parent_id: Option<String>,
    pub depends_on_id: Option<String>,
    pub source_session_id: Option<String>,
    pub google_event_id: Option<String>,
    pub goal_id: Option<String>,
    pub frequency: Option<String>,
    pub every_x: Option<i64>,
    pub start_date: Option<String>,
    pub repeat_days: Option<String>,
}

/// `assertRecorrenteSemPlannedFor` (`lib/validation.ts`): o dia de uma recorrente vem da regra,
/// nunca do `plannedFor`. Quem grava confere antes (a gravação aqui é crua, como no Prisma).
pub const ERRO_RECORRENTE_COM_PLANNED_FOR: &str =
    "tarefa recorrente não aceita plannedFor: o dia vem da regra de recorrência";

pub async fn buscar_task(pool: &SqlitePool, id: &str) -> Resultado<Option<Task>> {
    sqlx::query_as::<_, Task>(r#"SELECT * FROM "Task" WHERE "id" = ?"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `prisma.task.findUnique({ where: { id }, select: { sourcePath: true } })`. Lê só a coluna
/// pedida, então um Int estourado em outra coluna não derruba a busca (como no Prisma).
/// `None` = tarefa inexistente; `Some(None)` = `sourcePath` NULL.
pub async fn source_path(pool: &SqlitePool, id: &str) -> Resultado<Option<Option<String>>> {
    sqlx::query_scalar::<_, Option<String>>(r#"SELECT "sourcePath" FROM "Task" WHERE "id" = ? LIMIT 1"#)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `select: { sourcePath: true, title: true, description: true }` (rota `abrir-claude`).
/// `None` = tarefa inexistente.
pub async fn para_abrir_claude(pool: &SqlitePool, id: &str) -> Resultado<Option<(Option<String>, String, Option<String>, String)>> {
    sqlx::query_as::<_, (Option<String>, String, Option<String>, String)>(
        r#"SELECT "sourcePath", "title", "description", "workspace" FROM "Task" WHERE "id" = ? LIMIT 1"#,
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// `findUniqueOrThrow`.
pub async fn buscar_task_ou_erro(pool: &SqlitePool, id: &str) -> Resultado<Task> {
    buscar_task(pool, id)
        .await?
        .ok_or_else(|| Erro::NaoEncontrado(format!("Task {id}")))
}

/// `prisma.task.create({ data })`.
pub async fn criar_task(pool: &SqlitePool, d: TaskNova) -> Resultado<Task> {
    let id = cuid::novo();
    let agora = Ms::agora();
    let mut col: Vec<(&str, Valor)> = vec![
        ("title", Valor::Texto(Some(d.title))),
        ("workspace", Valor::Texto(Some(d.workspace))),
        ("description", Valor::Texto(d.description)),
    ];
    if let Some(s) = d.status {
        col.push(("status", Valor::Texto(Some(s))));
    }
    if let Some(o) = d.order {
        col.push(("order", Valor::Int(Some(o))));
    }
    col.extend([
        ("plannedFor", Valor::Texto(d.planned_for)),
        ("plannedTime", Valor::Texto(d.planned_time)),
        ("deadline", Valor::Texto(d.deadline)),
        ("deadlineTime", Valor::Texto(d.deadline_time)),
        ("estimateMin", Valor::Int(d.estimate_min)),
        ("sourcePath", Valor::Texto(d.source_path)),
        ("priority", Valor::Texto(d.priority)),
        ("parentId", Valor::Texto(d.parent_id)),
        ("dependsOnId", Valor::Texto(d.depends_on_id)),
        ("sourceSessionId", Valor::Texto(d.source_session_id)),
        ("googleEventId", Valor::Texto(d.google_event_id)),
        ("goalId", Valor::Texto(d.goal_id)),
        ("frequency", Valor::Texto(d.frequency)),
        ("everyX", Valor::Int(d.every_x)),
        ("startDate", Valor::Texto(d.start_date)),
        ("repeatDays", Valor::Texto(d.repeat_days)),
    ]);

    let mut qb = QueryBuilder::<Sqlite>::new(r#"INSERT INTO "Task" ("id", "createdAt", "updatedAt""#);
    for (n, _) in &col {
        qb.push(format!(r#", "{n}""#));
    }
    qb.push(") VALUES (");
    qb.push_bind(id.clone()).push(", ").push_bind(agora).push(", ").push_bind(agora);
    for (_, v) in col {
        qb.push(", ");
        ligar(&mut qb, v);
    }
    qb.push(")");
    qb.build().execute(pool).await.map_err(Erro::de_sqlx)?;
    buscar_task_ou_erro(pool, &id).await
}

/// `listTasks`: `findMany({ where, orderBy: [{ order: "asc" }, { createdAt: "asc" }] })`.
/// `due_before` compara `plannedFor <= due_before` (texto "YYYY-MM-DD").
pub async fn listar_tasks(
    pool: &SqlitePool,
    workspace: Option<&str>,
    status: Option<&str>,
    due_before: Option<&str>,
) -> Resultado<Vec<Task>> {
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "Task" WHERE 1=1"#);
    if let Some(w) = workspace {
        qb.push(r#" AND "workspace" = "#).push_bind(w.to_string());
    }
    if let Some(s) = status {
        qb.push(r#" AND "status" = "#).push_bind(s.to_string());
    }
    if let Some(d) = due_before {
        qb.push(r#" AND "plannedFor" <= "#).push_bind(d.to_string());
    }
    qb.push(r#" ORDER BY "order" ASC, "createdAt" ASC"#);
    qb.build_query_as::<Task>().fetch_all(pool).await.map_err(Erro::de_sqlx)
}

/// `prisma.taskEvento.create({ data: { taskId, campo, valorAntigo, valorNovo, origem } })`.
pub async fn criar_evento(
    pool: &SqlitePool,
    task_id: &str,
    campo: &str,
    valor_antigo: Option<&str>,
    valor_novo: Option<&str>,
    origem: &str,
) -> Resultado<TaskEvento> {
    let ev = TaskEvento {
        id: cuid::novo(),
        task_id: task_id.to_string(),
        campo: campo.to_string(),
        valor_antigo: valor_antigo.map(str::to_string),
        valor_novo: valor_novo.map(str::to_string),
        origem: origem.to_string(),
        created_at: Ms::agora(),
    };
    sqlx::query(
        r#"INSERT INTO "TaskEvento" ("id", "taskId", "campo", "valorAntigo", "valorNovo", "origem", "createdAt")
           VALUES (?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(&ev.id)
    .bind(&ev.task_id)
    .bind(&ev.campo)
    .bind(&ev.valor_antigo)
    .bind(&ev.valor_novo)
    .bind(&ev.origem)
    .bind(ev.created_at)
    .execute(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(ev)
}

/// O `data` de `prisma.task.update`: ausente = não mexe; `null` = grava NULL.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TaskParcial {
    pub title: Option<String>,
    #[serde(default, deserialize_with = "dupla")]
    pub description: Option<Option<String>>,
    pub workspace: Option<String>,
    pub status: Option<String>,
    pub order: Option<i64>,
    #[serde(default, deserialize_with = "dupla")]
    pub completed_at: Option<Option<Ms>>,
    #[serde(default, deserialize_with = "dupla")]
    pub planned_for: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub planned_time: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub deadline: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub deadline_time: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub estimate_min: Option<Option<i64>>,
    #[serde(default, deserialize_with = "dupla")]
    pub source_path: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub priority: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub parent_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub depends_on_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub source_session_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub google_event_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub goal_id: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub frequency: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub every_x: Option<Option<i64>>,
    #[serde(default, deserialize_with = "dupla")]
    pub start_date: Option<Option<String>>,
    #[serde(default, deserialize_with = "dupla")]
    pub repeat_days: Option<Option<String>>,
}

impl TaskParcial {
    fn colunas(self) -> Vec<(&'static str, Valor)> {
        let mut c: Vec<(&'static str, Valor)> = Vec::new();
        let mut t = |n: &'static str, v: Option<Option<String>>| {
            if let Some(v) = v {
                c.push((n, Valor::Texto(v)));
            }
        };
        t("title", self.title.map(Some));
        t("description", self.description);
        t("workspace", self.workspace.map(Some));
        t("status", self.status.map(Some));
        if let Some(v) = self.order {
            c.push(("order", Valor::Int(Some(v))));
        }
        if let Some(v) = self.completed_at {
            c.push(("completedAt", Valor::Int(v.map(|m| m.0))));
        }
        let textos = [
            ("plannedFor", self.planned_for),
            ("plannedTime", self.planned_time),
            ("deadline", self.deadline),
            ("deadlineTime", self.deadline_time),
        ];
        for (n, v) in textos {
            if let Some(v) = v {
                c.push((n, Valor::Texto(v)));
            }
        }
        if let Some(v) = self.estimate_min {
            c.push(("estimateMin", Valor::Int(v)));
        }
        let textos = [
            ("sourcePath", self.source_path),
            ("priority", self.priority),
            ("parentId", self.parent_id),
            ("dependsOnId", self.depends_on_id),
            ("sourceSessionId", self.source_session_id),
            ("googleEventId", self.google_event_id),
            ("goalId", self.goal_id),
            ("frequency", self.frequency),
        ];
        for (n, v) in textos {
            if let Some(v) = v {
                c.push((n, Valor::Texto(v)));
            }
        }
        if let Some(v) = self.every_x {
            c.push(("everyX", Valor::Int(v)));
        }
        for (n, v) in [("startDate", self.start_date), ("repeatDays", self.repeat_days)] {
            if let Some(v) = v {
                c.push((n, Valor::Texto(v)));
            }
        }
        c
    }
}

/// `prisma.task.update({ where: { id }, data })`.
/// - `data` vazio: o Prisma só lê (SELECT), sem tocar `updatedAt`;
/// - senão: UPDATE dos campos mais `updatedAt` (o `@updatedAt` é do cliente);
/// - sem linha: `NaoEncontrado` (P2025).
pub async fn atualizar_task(pool: &SqlitePool, id: &str, d: TaskParcial) -> Resultado<Task> {
    let col = d.colunas();
    if col.is_empty() {
        return buscar_task_ou_erro(pool, id).await;
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"UPDATE "Task" SET "#);
    for (n, v) in col {
        qb.push(format!(r#""{n}" = "#));
        ligar(&mut qb, v);
        qb.push(", ");
    }
    qb.push(r#""updatedAt" = "#).push_bind(Ms::agora());
    qb.push(r#" WHERE "id" = "#).push_bind(id.to_string());
    qb.push(" RETURNING *");
    qb.build_query_as::<Task>()
        .fetch_optional(pool)
        .await
        .map_err(Erro::de_sqlx)?
        .ok_or_else(|| Erro::NaoEncontrado(format!("Task {id}")))
}

/// `listEventos`: `findMany({ where: { taskId }, orderBy: { createdAt: "desc" } })`.
/// As concluídas por "Não vou fazer" (ou por desfazer a anotação): o evento é da conclusão atual, não de uma já desfeita.
pub async fn desistidas(pool: &SqlitePool) -> Resultado<std::collections::HashSet<String>> {
    let v: Vec<(String,)> = sqlx::query_as(
        r#"SELECT DISTINCT t."id" FROM "Task" t JOIN "TaskEvento" e ON e."taskId" = t."id"
           WHERE t."status" = 'done' AND e."campo" = 'desistiu' AND e."createdAt" >= COALESCE(t."completedAt", 0)"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    Ok(v.into_iter().map(|(id,)| id).collect())
}

pub async fn listar_eventos(pool: &SqlitePool, task_id: &str) -> Resultado<Vec<TaskEvento>> {
    sqlx::query_as::<_, TaskEvento>(r#"SELECT * FROM "TaskEvento" WHERE "taskId" = ? ORDER BY "createdAt" DESC"#)
        .bind(task_id)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// Mudanças de situação e de dia, e os "Manter", de todas as tarefas não concluídas, da mais nova para a mais velha,
/// numa consulta só (a fila da tela Decidir).
pub async fn listar_eventos_das_abertas(pool: &SqlitePool) -> Resultado<Vec<TaskEvento>> {
    sqlx::query_as::<_, TaskEvento>(
        r#"SELECT e.* FROM "TaskEvento" e JOIN "Task" t ON t."id" = e."taskId"
           WHERE t."status" <> 'done' AND e."campo" IN ('status', 'plannedFor', 'manter') ORDER BY e."createdAt" DESC"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)
}

/// `searchTasks`: `findMany({ orderBy: [{ updatedAt: "desc" }] })`. O filtro de
/// texto (sem acento, sem caixa) é em memória e fica no núcleo.
pub async fn todas_por_atualizacao(pool: &SqlitePool) -> Resultado<Vec<Task>> {
    sqlx::query_as::<_, Task>(r#"SELECT * FROM "Task" ORDER BY "updatedAt" DESC"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// Uma task de `listTasksEstagnadas` com o `include` de eventos: as colunas da
/// task e, por último, `eventos` (o Prisma põe a relação depois dos escalares).
#[derive(Debug, Serialize)]
pub struct TaskComEventos {
    #[serde(flatten)]
    pub task: Task,
    pub eventos: Vec<TaskEvento>,
}

/// `listTasksEstagnadas`: `findMany({ where: { status: { notIn: ["done",
/// "waiting"] }, frequency: null }, include: { eventos: { orderBy: { createdAt:
/// "desc" }, take: 1 } } })`. Fato do log do Prisma: o `take: 1` NÃO vai ao SQL.
/// A 2ª consulta traz TODOS os eventos das tasks em ordem decrescente, e o
/// cliente fica com o primeiro de cada task. Aqui é igual.
pub async fn estagnadas(pool: &SqlitePool) -> Resultado<Vec<TaskComEventos>> {
    let tasks = sqlx::query_as::<_, Task>(
        r#"SELECT * FROM "Task" WHERE ("status" NOT IN ('done', 'waiting') AND "frequency" IS NULL)"#,
    )
    .fetch_all(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    if tasks.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "TaskEvento" WHERE "taskId" IN ("#);
    let mut sep = qb.separated(", ");
    for t in &tasks {
        sep.push_bind(t.id.clone());
    }
    qb.push(r#") ORDER BY "createdAt" DESC"#);
    let eventos = qb.build_query_as::<TaskEvento>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
    Ok(tasks
        .into_iter()
        .map(|task| {
            let ultimo = eventos.iter().find(|e| e.task_id == task.id).cloned();
            TaskComEventos { task, eventos: ultimo.into_iter().collect() }
        })
        .collect())
}
