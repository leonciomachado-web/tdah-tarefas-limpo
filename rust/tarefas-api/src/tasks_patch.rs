//! `PATCH /api/tasks/[id]`: a rota escolhe um de quatro ramos pelo corpo, e qualquer `throw`
//! vira 400 `{ error: message }`.
//! - `body.ocorrencia` verdade (JS): `marcarOcorrencia(id, o.date, o.completed)`, 200 `{ ocorrencia }`;
//! - `body.adiar === true`: `adiarTask(id)`, 200 `{ task }`;
//! - `body.complete === true`: `completeTask(id)`, 200 `{ task }`;
//! - senão: `updateTask(id, body)`, 200 `{ task }`.
//!
//! A ordem dos erros do `updateTask` é a do TS: `findUniqueOrThrow` ("No Task found"), os
//! `throw` dos campos (título, descrição, workspace, status, `sourcePath`), as guardas de ciclo
//! (`parentId`, depois `dependsOnId`), a validação de tipos do Prisma (D5: só o status é igual),
//! o UPDATE (FK) e a leitura de volta (Int fora de 32 bits). Depois, um `TaskEvento` por campo
//! cujo `String()` mudou, e, na passagem para `done`, o timer e o marco "entregou".
//!
//! Int fora de 32 bits já gravado no banco: o Prisma falha ao LER a linha (`findUniqueOrThrow`,
//! `findMany`), e o Rust lê normalmente. Aqui a rota reproduz a falha nas leituras que faz.

// O erro dos passos é a própria resposta 400 (`Response`), devolvida com `?`: tamanho aceito.
#![allow(clippy::result_large_err)]

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::modelos::{Task, TaskOcorrencia};
use tarefas_dados::tasks::{self, TaskParcial};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, SqlitePool, casos, ocorrencias, timeentries};

use crate::datas;
use crate::escrita::{erro400, js_string, ler_json_v8};
use crate::json;
use crate::json_js::numero;
use crate::metricas::ultima_da_cadeia;
use crate::sanitizar::{caractere_proibido, limpar_linha, limpar_texto, validar_source_path};
use crate::tasks_get::hoje_sp;
use crate::tasks_post::{WORKSPACES, d5_prisma, estouro_int, para_int, para_normalize};

const STATUSES: [&str; 4] = ["todo", "doing", "waiting", "done"];

type Passo<T> = Result<T, Response>;

#[derive(Serialize)]
struct CorpoTask {
    task: Task,
}

#[derive(Serialize)]
struct CorpoOcorrencia {
    ocorrencia: TaskOcorrencia,
}

/// Verdade do JS para um valor do `JSON.parse`.
fn verdade(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `x.k` do JS sobre um valor do `JSON.parse`: só objeto tem as chaves que a rota lê.
pub(crate) fn prop<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(k),
        _ => None,
    }
}

/// A primeira coluna Int da linha que não cabe em 32 bits, na ordem do modelo.
fn int_estourado(t: &Task) -> Option<(i64, &'static str)> {
    let fora = |v: i64| i32::try_from(v).is_err();
    if fora(t.order) {
        return Some((t.order, "order"));
    }
    if let Some(v) = t.estimate_min.filter(|v| fora(*v)) {
        return Some((v, "estimateMin"));
    }
    t.every_x.filter(|v| fora(*v)).map(|v| (v, "everyX"))
}

/// Uma linha lida pelo Prisma: com Int fora de 32 bits, a chamada `op` falha.
fn lida(op: &str, t: Task) -> Passo<Task> {
    match int_estourado(&t) {
        Some((v, k)) => Err(estouro_int(op, v, k)),
        None => Ok(t),
    }
}

fn erro_dados(e: &Erro) -> Response {
    erro400(&e.to_string())
}

/// `prisma.task.findUniqueOrThrow({ where: { id } })`.
async fn buscar(pool: &SqlitePool, id: &str) -> Passo<Task> {
    match tasks::buscar_task(pool, id).await {
        Ok(Some(t)) => lida("task.findUniqueOrThrow", t),
        Ok(None) => Err(erro400("No Task found")),
        Err(e) => Err(erro_dados(&e)),
    }
}

/// `closeOpenTimeEntry(id, motivo)`: nunca lança no TS; um erro do banco sai como 400.
async fn fechar_timer(pool: &SqlitePool, id: &str, motivo: &str) -> Passo<()> {
    timeentries::fechar_aberta(pool, Some(id), motivo).await.map(|_| ()).map_err(|e| erro_dados(&e))
}

/// `registrarMarcoEntregaSeForUltimaDaCadeia`: marco na raiz só se a tarefa é a última da
/// cadeia `dependsOnId` do caso. Qualquer falha (inclusive a leitura de uma linha com Int fora de
/// 32 bits, que o Prisma recusaria) só vai para o log: nunca bloqueia a conclusão.
async fn marco_entrega(pool: &SqlitePool, task_id: &str, quando: Ms) {
    let r: Result<(), String> = async {
        let Some(raiz) = casos::raiz_do_caso(pool, task_id).await.map_err(|e| e.to_string())? else {
            return Ok(());
        };
        let tarefas = casos::tarefas_do_caso(pool, &raiz.id).await.map_err(|e| e.to_string())?;
        if let Some((v, k)) = tarefas.iter().find_map(int_estourado) {
            return Err(format!("Int fora de 32 bits na leitura do caso: {k} = {v}"));
        }
        if ultima_da_cadeia(&tarefas).is_some_and(|f| f.id == task_id) {
            casos::registrar_marco(pool, &raiz.id, "entregou", quando).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    .await;
    if let Err(e) = r {
        eprintln!("registrarMarcoEntregaSeForUltimaDaCadeia: falha ao registrar marco entregou {e}");
    }
}

pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    if corpo.is_null() {
        return erro400("Cannot read properties of null (reading 'ocorrencia')");
    }
    if let Some(o) = prop(&corpo, "ocorrencia").filter(|v| verdade(v)) {
        return match ocorrencia(pool, id, o).await {
            Ok(oc) => json(StatusCode::OK, &CorpoOcorrencia { ocorrencia: oc }),
            Err(r) => r,
        };
    }
    let r = if prop(&corpo, "adiar") == Some(&Value::Bool(true)) {
        adiar(pool, id).await
    } else if prop(&corpo, "complete") == Some(&Value::Bool(true)) {
        completar(pool, id, "ui").await
    } else {
        let vazio = Map::new();
        let m = match &corpo {
            Value::Object(m) => m,
            _ => &vazio,
        };
        atualizar(pool, id, m, "ui").await
    };
    match r {
        Ok(task) => json(StatusCode::OK, &CorpoTask { task }),
        Err(r) => r,
    }
}

/// `marcarOcorrencia`: com `completed` verdade, fecha o timer ANTES da validação do Prisma
/// (`completed: "sim"` fecha e depois dá 400). Depois, o upsert por `(taskId, date)`.
async fn ocorrencia(pool: &SqlitePool, id: &str, o: &Value) -> Passo<TaskOcorrencia> {
    let completed = prop(o, "completed");
    if completed.is_some_and(verdade) {
        fechar_timer(pool, id, "executada").await?;
    }
    let op = "taskOcorrencia.upsert";
    let date = match prop(o, "date") {
        Some(Value::String(d)) => d,
        _ => return Err(d5_prisma(op, "date")),
    };
    let completed = match completed {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err(d5_prisma(op, "completed")),
    };
    match ocorrencias::registrar(pool, id, date, true, completed, None).await {
        Ok(oc) => Ok(oc),
        Err(Erro::ChaveEstrangeira(_)) => Err(erro400(
            "\nInvalid `prisma.taskOcorrencia.upsert()` invocation:\n\n\nForeign key constraint violated: `foreign key`",
        )),
        Err(e) => Err(erro_dados(&e)),
    }
}

/// `adiarTask`: fecha o timer ("adiada"); recorrente devolve a tarefa como estava; senão,
/// `plannedFor` vai para o dia seguinte ao maior entre o atual e hoje (`deadline` nunca muda).
async fn adiar(pool: &SqlitePool, id: &str) -> Passo<Task> {
    let antes = buscar(pool, id).await?;
    fechar_timer(pool, id, "adiada").await?;
    if antes.frequency.is_some() {
        return Ok(antes);
    }
    let hoje = hoje_sp();
    let base = match antes.planned_for.as_deref() {
        Some(p) if !p.is_empty() && p > hoje.as_str() => p.to_string(),
        _ => hoje,
    };
    // `proximoDiaCivil`: `new Date(`${d}T00:00:00`)` local, mais um dia; data inválida dá "NaN-NaN-NaN".
    let novo = datas::ymd_local(datas::add_days(datas::parse_local(&format!("{base}T00:00:00")), 1.0));
    let mut m = Map::new();
    m.insert("plannedFor".into(), Value::String(novo));
    atualizar(pool, id, &m, "ui").await
}

/// `completeTask`: sempre grava `done` e `completedAt`; o evento só se o status mudou; o timer e
/// o marco sempre.
pub(crate) async fn completar(pool: &SqlitePool, id: &str, origem: &str) -> Passo<Task> {
    let antes = buscar(pool, id).await?;
    let d = TaskParcial { status: Some("done".into()), completed_at: Some(Some(Ms::agora())), ..Default::default() };
    let task = tasks::atualizar_task(pool, id, d).await.map_err(|e| erro_dados(&e))?;
    if antes.status != "done" {
        tasks::criar_evento(pool, id, "status", Some(&antes.status), Some("done"), origem)
            .await
            .map_err(|e| erro_dados(&e))?;
    }
    fechar_timer(pool, id, "executada").await?;
    if let Some(quando) = task.completed_at {
        marco_entrega(pool, id, quando).await;
    }
    Ok(task)
}

/// Um campo do `data` do `updateTask`: o que vai ao banco e o `String()` do evento.
enum Banco {
    Texto(Option<String>),
    Int(Option<i64>),
    Instante(Option<Ms>),
}

struct Campo {
    nome: &'static str,
    banco: Banco,
    evento: Option<String>,
}

fn texto(nome: &'static str, v: Option<String>) -> Campo {
    Campo { nome, evento: v.clone(), banco: Banco::Texto(v) }
}

/// Tipo que o Prisma aceita num campo passado cru.
#[derive(Clone, Copy)]
enum Tipo {
    TextoNulo,
    IntNulo,
    Int,
}

/// Os campos crus do TS, na ordem das atribuições de `data` (que é a ordem dos eventos).
const CRUS_1: [(&str, Tipo); 5] = [
    ("plannedFor", Tipo::TextoNulo),
    ("plannedTime", Tipo::TextoNulo),
    ("deadline", Tipo::TextoNulo),
    ("deadlineTime", Tipo::TextoNulo),
    ("estimateMin", Tipo::IntNulo),
];
const CRUS_2: [(&str, Tipo); 6] = [
    ("order", Tipo::Int),
    ("priority", Tipo::TextoNulo),
    ("frequency", Tipo::TextoNulo),
    ("everyX", Tipo::IntNulo),
    ("startDate", Tipo::TextoNulo),
    ("repeatDays", Tipo::TextoNulo),
];
const CRUS_3: [(&str, Tipo); 3] =
    [("parentId", Tipo::TextoNulo), ("dependsOnId", Tipo::TextoNulo), ("goalId", Tipo::TextoNulo)];

/// Valor cru ainda sem a validação do Prisma, que só roda depois das guardas de ciclo.
struct Cru<'a> {
    nome: &'static str,
    tipo: Tipo,
    valor: &'a Value,
}

/// O valor atual de uma coluna Int, base dos objetos de operação.
fn int_antigo(t: &Task, nome: &str) -> Option<i64> {
    match nome {
        "estimateMin" => t.estimate_min,
        "order" => Some(t.order),
        "everyX" => t.every_x,
        _ => None,
    }
}

/// A validação do Prisma e a conversão do motor para um campo cru. Aceita os objetos de operação
/// que o `updateTask` repassa crus (uma chave só): `{ set }` em texto; `{ set }`, `{ increment }`,
/// `{ decrement }`, `{ multiply }` e `{ divide }` em Int. O motor faz a conta no SQL
/// (`col = col + n`), então valem as regras do SQLite: NULL na coluna dá NULL, divisão por zero
/// dá NULL, divisão inteira trunca. O argumento é truncado como um número cru. Estouro de 64 bits
/// na conta (o SQLite passaria a REAL): não visto, sai como NULL (D5).
fn converter(c: &Cru, antes: &Task) -> Passo<Campo> {
    let op = "task.update";
    let evento = (!c.valor.is_null()).then(|| js_string(c.valor));
    let inteiro = |n: &serde_json::Number| -> Passo<i64> {
        let f = n.as_f64().unwrap_or(f64::NAN);
        match para_int(Some(f)) {
            Ok(Some(i)) => Ok(i),
            _ => Err(estouro_int(op, numero(f), c.nome)),
        }
    };
    let banco = match (c.tipo, c.valor) {
        (Tipo::TextoNulo, Value::Null) => Banco::Texto(None),
        (Tipo::TextoNulo, Value::String(s)) => Banco::Texto(Some(s.clone())),
        (Tipo::TextoNulo, Value::Object(o)) if o.len() == 1 => match o.get("set") {
            Some(Value::Null) => Banco::Texto(None),
            Some(Value::String(s)) => Banco::Texto(Some(s.clone())),
            _ => return Err(d5_prisma(op, c.nome)),
        },
        (Tipo::IntNulo, Value::Null) => Banco::Int(None),
        (Tipo::IntNulo | Tipo::Int, Value::Number(n)) => Banco::Int(Some(inteiro(n)?)),
        (Tipo::IntNulo | Tipo::Int, Value::Object(o)) if o.len() == 1 => {
            let antigo = int_antigo(antes, c.nome);
            match o.iter().next() {
                Some((k, Value::Null)) if k == "set" && matches!(c.tipo, Tipo::IntNulo) => Banco::Int(None),
                Some((k, Value::Number(n))) if k == "set" => Banco::Int(Some(inteiro(n)?)),
                Some((k, Value::Number(n))) if matches!(k.as_str(), "increment" | "decrement" | "multiply" | "divide") => {
                    let a = inteiro(n)?;
                    Banco::Int(antigo.and_then(|x| match k.as_str() {
                        "increment" => x.checked_add(a),
                        "decrement" => x.checked_sub(a),
                        "multiply" => x.checked_mul(a),
                        _ => x.checked_div(a),
                    }))
                }
                _ => return Err(d5_prisma(op, c.nome)),
            }
        }
        _ => return Err(d5_prisma(op, c.nome)),
    };
    Ok(Campo { nome: c.nome, banco, evento })
}

/// `wouldCreateCycle`: sobe pela cadeia de `campo` a partir do novo valor; achar a própria
/// tarefa é ciclo; um ciclo pré-existente alhures não é.
fn criaria_ciclo(task_id: &str, novo: &Value, todas: &[Task], campo: &str) -> bool {
    let Value::String(novo) = novo else { return false };
    let achar = |id: &str| todas.iter().find(|t| t.id == id);
    let mut atual = achar(novo);
    let mut visitados: Vec<&str> = Vec::new();
    while let Some(t) = atual {
        if t.id == task_id {
            return true;
        }
        if visitados.contains(&t.id.as_str()) {
            return false;
        }
        visitados.push(&t.id);
        let proximo = if campo == "dependsOnId" { &t.depends_on_id } else { &t.parent_id };
        atual = proximo.as_deref().and_then(achar);
    }
    false
}

/// O valor atual da coluna, como `String(antes[campo])` do evento.
fn valor_antigo(t: &Task, nome: &str) -> Option<String> {
    let s = |v: &Option<String>| v.clone();
    match nome {
        "title" => Some(t.title.clone()),
        "description" => s(&t.description),
        "workspace" => Some(t.workspace.clone()),
        "status" => Some(t.status.clone()),
        "plannedFor" => s(&t.planned_for),
        "plannedTime" => s(&t.planned_time),
        "deadline" => s(&t.deadline),
        "deadlineTime" => s(&t.deadline_time),
        "estimateMin" => t.estimate_min.map(|v| v.to_string()),
        "sourcePath" => s(&t.source_path),
        "order" => Some(t.order.to_string()),
        "priority" => s(&t.priority),
        "frequency" => s(&t.frequency),
        "everyX" => t.every_x.map(|v| v.to_string()),
        "startDate" => s(&t.start_date),
        "repeatDays" => s(&t.repeat_days),
        "parentId" => s(&t.parent_id),
        "dependsOnId" => s(&t.depends_on_id),
        "goalId" => s(&t.goal_id),
        _ => None,
    }
}

fn parcial(campos: &[Campo]) -> TaskParcial {
    let mut d = TaskParcial::default();
    for c in campos {
        let t = || match &c.banco {
            Banco::Texto(v) => v.clone(),
            _ => None,
        };
        let i = match &c.banco {
            Banco::Int(v) => *v,
            _ => None,
        };
        match c.nome {
            "title" => d.title = t(),
            "description" => d.description = Some(t()),
            "workspace" => d.workspace = t(),
            "status" => d.status = t(),
            "completedAt" => {
                if let Banco::Instante(v) = c.banco {
                    d.completed_at = Some(v);
                }
            }
            "plannedFor" => d.planned_for = Some(t()),
            "plannedTime" => d.planned_time = Some(t()),
            "deadline" => d.deadline = Some(t()),
            "deadlineTime" => d.deadline_time = Some(t()),
            "estimateMin" => d.estimate_min = Some(i),
            "sourcePath" => d.source_path = Some(t()),
            "order" => d.order = i,
            "priority" => d.priority = Some(t()),
            "frequency" => d.frequency = Some(t()),
            "everyX" => d.every_x = Some(i),
            "startDate" => d.start_date = Some(t()),
            "repeatDays" => d.repeat_days = Some(t()),
            "parentId" => d.parent_id = Some(t()),
            "dependsOnId" => d.depends_on_id = Some(t()),
            "goalId" => d.goal_id = Some(t()),
            _ => {}
        }
    }
    d
}

/// `updateTask(id, body)`.
pub(crate) async fn atualizar(pool: &SqlitePool, id: &str, m: &Map<String, Value>, origem: &str) -> Passo<Task> {
    let antes = buscar(pool, id).await?;
    // Fase 1: os `throw` do TS, campo a campo. Os crus só guardam o valor.
    let mut ordem: Vec<Result<Campo, Cru>> = Vec::new();
    if let Some(v) = m.get("title") {
        let title = limpar_linha(para_normalize(Some(v))?);
        if title.is_empty() {
            return Err(erro400("title não pode ser vazio"));
        }
        ordem.push(Ok(texto("title", Some(title))));
    }
    if let Some(v) = m.get("description") {
        let d = if v.is_null() { None } else { Some(limpar_texto(para_normalize(Some(v))?)) };
        ordem.push(Ok(texto("description", d)));
    }
    if let Some(v) = m.get("workspace") {
        match v {
            Value::String(w) if WORKSPACES.contains(&w.as_str()) => ordem.push(Ok(texto("workspace", Some(w.clone())))),
            _ => {
                return Err(erro400(&format!(
                    "workspace inválido: \"{}\". Use um de: {}",
                    js_string(v),
                    WORKSPACES.join(", ")
                )));
            }
        }
    }
    let mut status_novo: Option<String> = None;
    if let Some(v) = m.get("status") {
        match v {
            Value::String(s) if STATUSES.contains(&s.as_str()) => {
                ordem.push(Ok(texto("status", Some(s.clone()))));
                let quando = (s == "done").then(Ms::agora);
                ordem.push(Ok(Campo { nome: "completedAt", banco: Banco::Instante(quando), evento: None }));
                status_novo = Some(s.clone());
            }
            _ => {
                return Err(erro400(&format!(
                    "status inválido: \"{}\". Use um de: {}",
                    js_string(v),
                    STATUSES.join(", ")
                )));
            }
        }
    }
    fn crus<'a>(m: &'a Map<String, Value>, ordem: &mut Vec<Result<Campo, Cru<'a>>>, lista: &[(&'static str, Tipo)]) {
        for &(nome, tipo) in lista {
            if let Some(valor) = m.get(nome) {
                ordem.push(Err(Cru { nome, tipo, valor }));
            }
        }
    }
    crus(m, &mut ordem, &CRUS_1);
    if let Some(v) = m.get("sourcePath") {
        let p = match v {
            Value::Null => None,
            Value::String(p) => Some(validar_source_path(p).map_err(|e| erro400(&e))?),
            // `CAMINHO_PROIBIDO.test(p)` converte para texto; depois `p.trim()` falha.
            outro => {
                let s = js_string(outro);
                return Err(match validar_source_path(&s) {
                    Err(e) if s.chars().any(caractere_proibido) => erro400(&e),
                    _ => erro400("e.trim is not a function"),
                });
            }
        };
        ordem.push(Ok(texto("sourcePath", p)));
    }
    crus(m, &mut ordem, &CRUS_2);
    // Guardas de ciclo: só carregam a lista se há cadeia nova (null nunca cria ciclo).
    let pai = m.get("parentId").filter(|v| !v.is_null());
    let dep = m.get("dependsOnId").filter(|v| !v.is_null());
    if pai.is_some() || dep.is_some() {
        let todas = tasks::listar_tasks(pool, None, None, None).await.map_err(|e| erro_dados(&e))?;
        if let Some((v, k)) = todas.iter().find_map(int_estourado) {
            return Err(estouro_int("task.findMany", v, k));
        }
        if pai.is_some_and(|p| criaria_ciclo(id, p, &todas, "parentId")) {
            return Err(erro400("parentId criaria um ciclo na árvore de decomposição"));
        }
        if dep.is_some_and(|d| criaria_ciclo(id, d, &todas, "dependsOnId")) {
            return Err(erro400("dependsOnId criaria um ciclo no grafo de dependências"));
        }
    }
    crus(m, &mut ordem, &CRUS_3);
    // Fase 2: a validação do Prisma sobre o `data` inteiro, antes de gravar.
    let campos = ordem
        .iter()
        .map(|c| match c {
            Ok(c) => Ok(Campo { nome: c.nome, banco: copiar(&c.banco), evento: c.evento.clone() }),
            Err(cru) => converter(cru, &antes),
        })
        .collect::<Passo<Vec<Campo>>>()?;
    // `order` é a única Int NOT NULL: `{ divide: 0 }` a deixa NULL e o SQLite recusa o UPDATE.
    if campos.iter().any(|c| c.nome == "order" && matches!(c.banco, Banco::Int(None))) {
        return Err(erro400(
            "\nInvalid `prisma.task.update()` invocation:\n\n\nNull constraint violation on the fields: (`order`)",
        ));
    }
    // Só quando o PATCH toca um dos dois campos: linha antiga com os dois continua editável.
    let novo = |nome: &str| campos.iter().find(|c| c.nome == nome).map(|c| c.evento.is_some());
    let (frequencia, planejada) = (novo("frequency"), novo("plannedFor"));
    if (frequencia.is_some() || planejada.is_some())
        && frequencia.unwrap_or(antes.frequency.is_some())
        && planejada.unwrap_or(antes.planned_for.is_some())
    {
        return Err(erro400(tasks::ERRO_RECORRENTE_COM_PLANNED_FOR));
    }
    let task = match tasks::atualizar_task(pool, id, parcial(&campos)).await {
        Ok(t) => t,
        Err(Erro::ChaveEstrangeira(_)) => {
            return Err(erro400(
                "\nInvalid `prisma.task.update()` invocation:\n\n\nForeign key constraint violated: `foreign key`",
            ));
        }
        Err(e) => return Err(erro_dados(&e)),
    };
    // A leitura de volta do UPDATE: a linha fica gravada, sem eventos, sem timer.
    let task = lida("task.update", task)?;
    for c in campos.iter().filter(|c| c.nome != "completedAt") {
        let antigo = valor_antigo(&antes, c.nome);
        if antigo != c.evento {
            tasks::criar_evento(pool, id, c.nome, antigo.as_deref(), c.evento.as_deref(), origem)
                .await
                .map_err(|e| erro_dados(&e))?;
        }
    }
    if status_novo.as_deref() == Some("done") && antes.status != "done" {
        fechar_timer(pool, id, "executada").await?;
        if let Some(quando) = task.completed_at {
            marco_entrega(pool, id, quando).await;
        }
    }
    Ok(task)
}

fn copiar(b: &Banco) -> Banco {
    match b {
        Banco::Texto(v) => Banco::Texto(v.clone()),
        Banco::Int(v) => Banco::Int(*v),
        Banco::Instante(v) => Banco::Instante(*v),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn verdade_js() {
        assert!(!verdade(&serde_json::json!(0)));
        assert!(!verdade(&serde_json::json!("")));
        assert!(!verdade(&serde_json::json!(null)));
        assert!(verdade(&serde_json::json!([])));
        assert!(verdade(&serde_json::json!({})));
        assert!(verdade(&serde_json::json!("0")));
        assert!(verdade(&serde_json::json!(-0.5)));
    }

    #[test]
    fn proximo_dia() {
        let p = |d: &str| datas::ymd_local(datas::add_days(datas::parse_local(&format!("{d}T00:00:00")), 1.0));
        assert_eq!(p("2026-12-31"), "2027-01-01");
        assert_eq!(p("zzz"), "NaN-NaN-NaN");
        assert_eq!(p("2026-12-01 "), "NaN-NaN-NaN");
    }
}
