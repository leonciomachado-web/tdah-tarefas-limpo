//! `POST /api/tasks`: `createTask(await request.json())` de `lib/tasks.ts` e 201 `{ task }`;
//! qualquer `throw` vira 400 `{ error: message }`.
//!
//! Sem zod. A ordem dos erros é a do TS: `assertValidWorkspace`, `limparLinha(title)`, título
//! vazio, o objeto `data` (descrição por `limparTexto`, `sourcePath` por `validarSourcePath`), a
//! validação de tipos do Prisma, a conversão para Int e o INSERT (FK). Depois o evento `criada`.
//! Os erros de tipo são os do motor JS, com o nome minificado `e` do build atual do Next. As
//! mensagens de validação do Prisma são D5: só o status (400) é igual.

// O erro dos passos é a própria resposta 400 (`Response`), devolvida com `?`: tamanho aceito.
#![allow(clippy::result_large_err)]

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::modelos::Task;
use tarefas_dados::tasks::{self, TaskNova};
use tarefas_dados::{Erro, SqlitePool};

use crate::escrita::{erro400, js_string, ler_json_v8};
use crate::json;
use crate::json_js::numero;
use crate::sanitizar::{caractere_proibido, limpar_linha, limpar_texto, validar_source_path};

pub(crate) const WORKSPACES: [&str; 6] = ["financas", "atelier", "musica", "produtos", "comercial", "pessoal"];

#[derive(Serialize)]
struct Corpo {
    task: Task,
}

/// Validação de tipo do Prisma (D5: a mensagem real desenha o objeto `data` inteiro). `op` é a
/// chamada, como `task.create`.
pub(crate) fn d5_prisma(op: &str, campo: &str) -> Response {
    erro400(&format!("\nInvalid `prisma.{op}()` invocation:\n\nArgument `{campo}`: Invalid value provided."))
}

/// O argumento de `s.normalize("NFC")` em `limparLinha`/`limparTexto`.
pub(crate) fn para_normalize(v: Option<&Value>) -> Result<&str, Response> {
    match v {
        None => Err(erro400("Cannot read properties of undefined (reading 'normalize')")),
        Some(Value::Null) => Err(erro400("Cannot read properties of null (reading 'normalize')")),
        Some(Value::String(s)) => Ok(s),
        Some(_) => Err(erro400("e.normalize is not a function")),
    }
}

/// `input.x ?? null` numa coluna `String?`.
fn texto(m: &Map<String, Value>, k: &str) -> Result<Option<String>, Response> {
    match m.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(d5_prisma("task.create", k)),
    }
}

/// `input.x ?? null` numa coluna `Int?`: o número do JS, ainda sem a conversão do motor.
fn numero_js(m: &Map<String, Value>, k: &str) -> Result<Option<f64>, Response> {
    match m.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => Ok(Some(n.as_f64().unwrap_or(f64::NAN))),
        Some(_) => Err(d5_prisma("task.create", k)),
    }
}

/// O motor do Prisma trunca o `number` em direção a zero e grava o valor (o SQLite guarda 64
/// bits). Fora do `Int` de 32 bits, a falha vem só na leitura de volta do INSERT: a linha fica no
/// banco, sem o evento `criada`, e a rota responde 400. Fora de 64 bits: não visto (D5, sem gravar).
pub(crate) fn para_int(v: Option<f64>) -> Result<Option<i64>, ()> {
    let Some(f) = v else { return Ok(None) };
    let t = f.trunc();
    if (-9.223_372_036_854_775e18..9.223_372_036_854_775e18).contains(&t) {
        Ok(Some(t as i64))
    } else {
        Err(())
    }
}

pub(crate) fn estouro_int(op: &str, valor: impl std::fmt::Display, k: &str) -> Response {
    erro400(&format!(
        "\nInvalid `prisma.{op}()` invocation:\n\n\nInconsistent column data: Conversion failed: Value {valor} does not fit in an INT column, try migrating the '{k}' column type to BIGINT"
    ))
}

pub(crate) fn fora_de_i32(v: Option<i64>) -> bool {
    v.is_some_and(|n| i32::try_from(n).is_err())
}

pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    match criar(pool, &corpo, "ui").await {
        Ok(task) => json(StatusCode::CREATED, &Corpo { task }),
        Err(r) => r,
    }
}

/// `createTask(input, origem)` com o `input` já lido (a rota e o aceite de "newTask"): a Task
/// criada, com o evento `criada`, ou a resposta 400 do primeiro `throw`.
pub(crate) async fn criar(pool: &SqlitePool, corpo: &Value, origem: &str) -> Result<Task, Response> {
    let vazio = Map::new();
    let m = match corpo {
        Value::Null => return Err(erro400("Cannot read properties of null (reading 'workspace')")),
        Value::Object(m) => m,
        _ => &vazio,
    };
    let workspace = match m.get("workspace") {
        Some(Value::String(w)) if WORKSPACES.contains(&w.as_str()) => w.clone(),
        outro => {
            let w = outro.map_or_else(|| "undefined".to_string(), js_string);
            return Err(erro400(&format!("workspace inválido: \"{w}\". Use um de: {}", WORKSPACES.join(", "))));
        }
    };
    let title = match para_normalize(m.get("title")) {
        Ok(s) => limpar_linha(s),
        Err(r) => return Err(r),
    };
    if title.is_empty() {
        return Err(erro400("title não pode ser vazio"));
    }
    let description = match m.get("description") {
        None | Some(Value::Null) => None,
        v => match para_normalize(v) {
            Ok(s) => Some(limpar_texto(s)),
            Err(r) => return Err(r),
        },
    };
    let source_path = match m.get("sourcePath") {
        None | Some(Value::Null) => None,
        Some(Value::String(p)) => match validar_source_path(p) {
            Ok(t) => Some(t),
            Err(e) => return Err(erro400(&e)),
        },
        // `CAMINHO_PROIBIDO.test(p)` converte para texto; depois `p.trim()` falha.
        Some(outro) => {
            return Err(match validar_source_path(&js_string(outro)) {
                Err(e) if js_string(outro).chars().any(caractere_proibido) => erro400(&e),
                _ => erro400("e.trim is not a function"),
            });
        }
    };
    let campos = (|| {
        Ok::<_, Response>((
            texto(m, "plannedFor")?,
            texto(m, "plannedTime")?,
            texto(m, "deadline")?,
            texto(m, "deadlineTime")?,
            numero_js(m, "estimateMin")?,
            texto(m, "priority")?,
            texto(m, "parentId")?,
            texto(m, "dependsOnId")?,
            texto(m, "frequency")?,
            numero_js(m, "everyX")?,
            texto(m, "startDate")?,
            texto(m, "repeatDays")?,
            texto(m, "goalId")?,
        ))
    })();
    let (planned_for, planned_time, deadline, deadline_time, estimate, priority, parent_id, depends_on_id, frequency, every, start_date, repeat_days, goal_id) =
        match campos {
            Ok(c) => c,
            Err(r) => return Err(r),
        };
    let (estimate_min, every_x) = match (para_int(estimate), para_int(every)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(()), _) => return Err(estouro_int("task.create", numero(estimate.unwrap_or_default()), "estimateMin")),
        (_, Err(())) => return Err(estouro_int("task.create", numero(every.unwrap_or_default()), "everyX")),
    };
    if frequency.is_some() && planned_for.is_some() {
        return Err(erro400(tasks::ERRO_RECORRENTE_COM_PLANNED_FOR));
    }
    let nova = TaskNova {
        title,
        workspace,
        description,
        planned_for,
        planned_time,
        deadline,
        deadline_time,
        estimate_min,
        source_path,
        priority,
        parent_id,
        depends_on_id,
        frequency,
        every_x,
        start_date,
        repeat_days,
        goal_id,
        ..Default::default()
    };
    let task = match tasks::criar_task(pool, nova).await {
        Ok(t) => t,
        Err(Erro::ChaveEstrangeira(_)) => {
            return Err(erro400("\nInvalid `prisma.task.create()` invocation:\n\n\nForeign key constraint violated: `foreign key`"));
        }
        Err(e) => return Err(erro400(&e.to_string())),
    };
    // A leitura de volta do Prisma lê as colunas na ordem do modelo: `estimateMin` antes de `everyX`.
    if fora_de_i32(task.estimate_min) {
        return Err(estouro_int("task.create", task.estimate_min.unwrap_or_default(), "estimateMin"));
    }
    if fora_de_i32(task.every_x) {
        return Err(estouro_int("task.create", task.every_x.unwrap_or_default(), "everyX"));
    }
    // `registrarEvento(task.id, "criada", null, task.title, origem)`: o título nunca é vazio aqui.
    if let Err(e) = tasks::criar_evento(pool, &task.id, "criada", None, Some(&task.title), origem).await {
        return Err(erro400(&e.to_string()));
    }
    Ok(task)
}
