//! "Caso": as consultas de `lib/casos.ts`. As partes puras (`ultimaDaCadeia`,
//! `metricasDeCaso`, `extrairProcesso`) já estão no núcleo (F1); `listarCasos`
//! junta as duas camadas e fica para a F3.
//!
//! Raiz de caso (estrutural, nunca pelo título): `Task` com `parentId` nulo que
//! tem AO MENOS UMA filha.

use sqlx::{QueryBuilder, Sqlite, SqlitePool};

use crate::modelos::{Task, TaskEvento};
use crate::tasks;
use crate::tempo::Ms;
use crate::{Erro, Resultado};

/// Defesa contra ciclo pré-existente em `parentId` (bug alhures).
const PROFUNDIDADE_MAXIMA_RAIZ: usize = 20;

/// `prisma.task.count({ where: { parentId: id } })`.
pub async fn contar_filhos(pool: &SqlitePool, id: &str) -> Resultado<i64> {
    sqlx::query_scalar::<_, i64>(r#"SELECT COUNT(*) FROM "Task" WHERE "parentId" = ?"#)
        .bind(id)
        .fetch_one(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `raizDoCaso`: sobe por `parentId` até o último ancestral (no máximo 20
/// passos). `None` se a tarefa não existe ou se o ancestral não tem filhas.
pub async fn raiz_do_caso(pool: &SqlitePool, task_id: &str) -> Resultado<Option<Task>> {
    let Some(mut atual) = tasks::buscar_task(pool, task_id).await? else {
        return Ok(None);
    };
    let mut profundidade = 0;
    while profundidade < PROFUNDIDADE_MAXIMA_RAIZ {
        let Some(pai_id) = atual.parent_id.clone() else { break };
        // parentId órfão: trata `atual` como candidata a raiz.
        let Some(pai) = tasks::buscar_task(pool, &pai_id).await? else { break };
        atual = pai;
        profundidade += 1;
    }
    Ok(if contar_filhos(pool, &atual.id).await? > 0 { Some(atual) } else { None })
}

/// `tarefasDoCaso`: a raiz e todas as descendentes, nível a nível, com guarda
/// de visitadas. Cada nível é `Task WHERE parentId IN (...)` sem ORDER BY,
/// como no Prisma (a ordem vem do índice `Task_parentId_idx`).
pub async fn tarefas_do_caso(pool: &SqlitePool, raiz_id: &str) -> Resultado<Vec<Task>> {
    let Some(raiz) = tasks::buscar_task(pool, raiz_id).await? else {
        return Ok(Vec::new());
    };
    let mut visitados = vec![raiz.id.clone()];
    let mut fronteira = vec![raiz.id.clone()];
    let mut resultado = vec![raiz];
    while !fronteira.is_empty() {
        let mut qb = QueryBuilder::<Sqlite>::new(r#"SELECT * FROM "Task" WHERE "parentId" IN ("#);
        let mut sep = qb.separated(", ");
        for id in &fronteira {
            sep.push_bind(id.clone());
        }
        qb.push(")");
        let filhos = qb.build_query_as::<Task>().fetch_all(pool).await.map_err(Erro::de_sqlx)?;
        let novos: Vec<Task> = filhos.into_iter().filter(|f| !visitados.contains(&f.id)).collect();
        if novos.is_empty() {
            break;
        }
        fronteira = novos.iter().map(|f| f.id.clone()).collect();
        visitados.extend(fronteira.iter().cloned());
        resultado.extend(novos);
    }
    Ok(resultado)
}

/// `prisma.task.findMany({ where: { parentId: null } })`: as candidatas a raiz.
pub async fn candidatas_a_raiz(pool: &SqlitePool) -> Resultado<Vec<Task>> {
    sqlx::query_as::<_, Task>(r#"SELECT * FROM "Task" WHERE "parentId" IS NULL"#)
        .fetch_all(pool)
        .await
        .map_err(Erro::de_sqlx)
}

/// `registrarMarco`: idempotente. Se já há `TaskEvento` com `campo =
/// "marco:<marco>"` nesta tarefa, não grava de novo. `valorNovo` é o ISO de
/// `quando`; `createdAt` é o agora da gravação.
pub async fn registrar_marco(pool: &SqlitePool, task_id: &str, marco: &str, quando: Ms) -> Resultado<()> {
    let campo = format!("marco:{marco}");
    let existente = sqlx::query_as::<_, TaskEvento>(
        r#"SELECT * FROM "TaskEvento" WHERE "taskId" = ? AND "campo" = ? LIMIT 1"#,
    )
    .bind(task_id)
    .bind(&campo)
    .fetch_optional(pool)
    .await
    .map_err(Erro::de_sqlx)?;
    if existente.is_none() {
        tasks::criar_evento(pool, task_id, &campo, None, Some(&quando.iso()), "ui").await?;
    }
    Ok(())
}
