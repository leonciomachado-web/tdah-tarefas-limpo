//! `app/api/goals/route.ts`. `GET`: reproduz `listGoalsArvore` + `montarArvoreGoals` de `lib/goals.ts`:
//! 3 consultas planas e a árvore montada em memória.

use std::collections::HashMap;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use tarefas_dados::modelos::Goal;
use serde_json::Value;
use tarefas_dados::{Erro, SqlitePool, goals};

use crate::escrita::ler_json_v8;
use crate::tasks_get::js_trim;
use crate::json;

/// `TaskResumo`, na ordem do objeto montado no TS.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct TaskResumo {
    id: String,
    title: String,
    status: String,
    workspace: String,
    criada_por_rotina: bool,
}

/// `{ ...g, subGoals, totalTasks, tasksConcluidas, tasks }`: os campos do Goal
/// na ordem do modelo do Prisma, depois os 4 calculados.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GoalComProgresso {
    #[serde(flatten)]
    goal: Goal,
    sub_goals: Vec<GoalComProgresso>,
    total_tasks: i64,
    tasks_concluidas: i64,
    tasks: Vec<TaskResumo>,
}

#[derive(Serialize)]
struct Corpo {
    goals: Vec<GoalComProgresso>,
}

#[derive(Serialize)]
struct Falha {
    error: String,
}

/// `montarArvoreGoals`: filhos na ordem em que vieram (createdAt asc); o
/// progresso soma os subGoals em qualquer status, e as concluídas arquivadas
/// entram no total e nas concluídas.
fn montar(goals: Vec<Goal>, tasks_por_goal: &HashMap<String, Vec<TaskResumo>>) -> Vec<GoalComProgresso> {
    let mut por_pai: HashMap<Option<String>, Vec<Goal>> = HashMap::new();
    for g in goals {
        por_pai.entry(g.parent_goal_id.clone()).or_default().push(g);
    }
    construir(None, &mut por_pai, tasks_por_goal)
}

fn construir(
    pai: Option<String>,
    por_pai: &mut HashMap<Option<String>, Vec<Goal>>,
    tasks_por_goal: &HashMap<String, Vec<TaskResumo>>,
) -> Vec<GoalComProgresso> {
    let filhos = por_pai.remove(&pai).unwrap_or_default();
    filhos
        .into_iter()
        .map(|g| {
            let sub_goals = construir(Some(g.id.clone()), por_pai, tasks_por_goal);
            let tasks = tasks_por_goal.get(&g.id).cloned().unwrap_or_default();
            let arquivadas = g.concluidas_arquivadas;
            let total_direto = tasks.len() as i64 + arquivadas;
            let concluidas_direto = tasks.iter().filter(|t| t.status == "done").count() as i64 + arquivadas;
            let total_tasks = total_direto + sub_goals.iter().map(|s| s.total_tasks).sum::<i64>();
            let tasks_concluidas = concluidas_direto + sub_goals.iter().map(|s| s.tasks_concluidas).sum::<i64>();
            GoalComProgresso { goal: g, sub_goals, total_tasks, tasks_concluidas, tasks }
        })
        .collect()
}

async fn arvore(pool: &SqlitePool) -> tarefas_dados::Resultado<Vec<GoalComProgresso>> {
    let lista = goals::listar(pool).await?;
    let tasks = goals::listar_tasks_com_meta(pool).await?;
    let ids: Vec<String> = tasks.iter().map(|t| t.id.clone()).collect();
    // `new Map(eventos.map(...))`: com 2 eventos da mesma task, vale o último.
    let mut origem_por_task: HashMap<String, String> = HashMap::new();
    for e in goals::listar_origens_de_criacao(pool, &ids).await? {
        origem_por_task.insert(e.task_id, e.origem);
    }
    let mut tasks_por_goal: HashMap<String, Vec<TaskResumo>> = HashMap::new();
    for t in tasks {
        let Some(goal_id) = t.goal_id else { continue };
        let criada_por_rotina = origem_por_task.get(&t.id).is_some_and(|o| o == "auto");
        tasks_por_goal.entry(goal_id).or_default().push(TaskResumo {
            id: t.id,
            title: t.title,
            status: t.status,
            workspace: t.workspace,
            criada_por_rotina,
        });
    }
    Ok(montar(lista, &tasks_por_goal))
}

pub(crate) async fn arvore_json(pool: &SqlitePool) -> Result<String, String> {
    let metas = arvore(pool).await.map_err(|e| e.to_string())?;
    serde_json::to_string(&metas).map_err(|e| e.to_string())
}

/// `GET`: `{ goals }`; qualquer falha vira 400 `{ error }`, como o `catch` da rota.
pub async fn get(pool: &SqlitePool) -> Response {
    match arvore(pool).await {
        Ok(goals) => json(StatusCode::OK, &Corpo { goals }),
        Err(e) => json(StatusCode::BAD_REQUEST, &Falha { error: e.to_string() }),
    }
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

fn erro400(msg: &str) -> Response {
    json(StatusCode::BAD_REQUEST, &CorpoErro { error: msg })
}

/// Falha do Prisma na validação dos argumentos (tipo errado). A mensagem do Prisma desenha o
/// objeto do pedido; aqui sai só o resumo. Divergência D5: a interface nunca manda esses tipos.
fn erro_prisma_d5(op: &str, arg: &str) -> Response {
    erro400(&format!("\nInvalid `prisma.goal.{op}()` invocation:\n\nArgument `{arg}`: Invalid value provided."))
}

/// Verdade no JS (`if (x)`), para um valor de JSON.
fn verdade(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `POST`: `createGoal(await request.json())` e 201 com o Goal; qualquer `throw` vira 400
/// `{ error: message }`. Sem zod: os erros de tipo são os do motor JS (`input.title.trim()`,
/// nome minificado `e` no build atual do Next) e os da validação do Prisma, na ordem do TS:
/// título, pai (só se for verdade), `create`.
pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    match criar(pool, &corpo).await {
        Ok(goal) => json(StatusCode::CREATED, &goal),
        Err(r) => r,
    }
}

/// `createGoal(input)` com o `input` já lido (a rota e o aceite de "newGoal").
// O erro é a própria resposta 400, como nos outros núcleos: tamanho aceito.
#[allow(clippy::result_large_err)]
pub(crate) async fn criar(pool: &SqlitePool, corpo: &Value) -> Result<Goal, Response> {
    let m = match corpo {
        Value::Null => return Err(erro400("Cannot read properties of null (reading 'title')")),
        Value::Object(m) => Some(m),
        _ => None,
    };
    let campo = |k: &str| m.and_then(|m| m.get(k));
    let title = match campo("title") {
        None => return Err(erro400("Cannot read properties of undefined (reading 'trim')")),
        Some(Value::Null) => return Err(erro400("Cannot read properties of null (reading 'trim')")),
        Some(Value::String(s)) => js_trim(s),
        Some(_) => return Err(erro400("e.title.trim is not a function")),
    };
    if title.is_empty() {
        return Err(erro400("title nao pode ser vazio"));
    }
    let pai = campo("parentGoalId");
    if verdade(pai) {
        let Some(Value::String(id)) = pai else { return Err(erro_prisma_d5("findUnique", "id")) };
        match goals::buscar(pool, id).await {
            Ok(Some(_)) => {}
            Ok(None) => return Err(erro400(&format!("parentGoalId \"{id}\" nao existe"))),
            Err(e) => return Err(erro400(&e.to_string())),
        }
    }
    let description = match campo("description") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        Some(_) => return Err(erro_prisma_d5("create", "description")),
    };
    let pai = match pai {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.as_str()),
        Some(_) => return Err(erro_prisma_d5("create", "parentGoalId")),
    };
    match goals::criar(pool, title, description, pai).await {
        Ok(goal) => Ok(goal),
        Err(Erro::ChaveEstrangeira(_)) => {
            Err(erro400("\nInvalid `prisma.goal.create()` invocation:\n\n\nForeign key constraint violated: `foreign key`"))
        }
        Err(e) => Err(erro400(&e.to_string())),
    }
}

const STATUS_GOAL: [&str; 4] = ["ativo", "pausado", "concluido", "arquivado"];

/// Núcleo do `PATCH /api/goals/[id]`: `updateGoal(id, { status })`. Só o status passa por aqui.
/// Ordem do TS: `status` string (senão "status e obrigatorio"), `assertValidGoalStatus`, UPDATE
/// com `completedAt` = agora ao concluir e NULL em qualquer outro status. Id inexistente: o erro
/// do Prisma. O erro é a própria mensagem do 400.
pub(crate) async fn mudar_status(pool: &SqlitePool, id: &str, corpo: &Value) -> Result<Goal, String> {
    let status = match corpo.get("status") {
        Some(Value::String(s)) => s.as_str(),
        _ => return Err("status e obrigatorio".to_string()),
    };
    if !STATUS_GOAL.contains(&status) {
        return Err(format!("status de Goal inválido: \"{status}\". Use um de: {}", STATUS_GOAL.join(", ")));
    }
    let parcial = goals::GoalParcial {
        status: Some(status.to_string()),
        completed_at: Some(if status == "concluido" { Some(tarefas_dados::tempo::Ms::agora()) } else { None }),
        ..Default::default()
    };
    match goals::atualizar(pool, id, parcial).await {
        Ok(g) => Ok(g),
        Err(Erro::NaoEncontrado(_)) => Err(
            "\nInvalid `prisma.goal.update()` invocation:\n\n\nAn operation failed because it depends on one or more records that were required but not found. Record to update not found.".to_string(),
        ),
        Err(e) => Err(e.to_string()),
    }
}

/// Só em Rust: `{ title, description }`, os dois juntos, para o "Editar" da tela Objetivos.
pub(crate) async fn editar(pool: &SqlitePool, id: &str, corpo: &Value) -> Result<Goal, String> {
    let title = corpo["title"].as_str().map(js_trim).filter(|t| !t.is_empty()).ok_or("O título não pode ficar vazio.")?;
    let description = match corpo.get("description") {
        Some(Value::Null) => None,
        Some(Value::String(s)) => Some(js_trim(s)).filter(|d| !d.is_empty()).map(String::from),
        _ => return Err("A descrição precisa ser um texto.".into()),
    };
    let parcial = goals::GoalParcial { title: Some(title.to_string()), description: Some(description), ..Default::default() };
    goals::atualizar(pool, id, parcial).await.map_err(|e| match e {
        Erro::NaoEncontrado(_) => "Este objetivo não existe mais.".into(),
        e => e.to_string(),
    })
}

#[derive(Serialize)]
struct CorpoGoal {
    goal: Goal,
}

/// `PATCH`: 200 `{ goal }`; qualquer `throw` vira 400 `{ error: message }`.
pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    let r = if corpo.get("title").is_some() && corpo.get("status").is_none() {
        editar(pool, id, &corpo).await
    } else {
        mudar_status(pool, id, &corpo).await
    };
    match r {
        Ok(goal) => json(StatusCode::OK, &CorpoGoal { goal }),
        Err(msg) => erro400(&msg),
    }
}
