//! `PATCH /api/suggestions/[id]`: `body.accept === true` aceita (`acceptSuggestion`), qualquer
//! outro corpo rejeita (`rejectSuggestion`); 200 `{ resultado }` e qualquer `throw` vira 400
//! `{ error: message }`.
//!
//! Aceitar, na ordem do TS: `findUniqueOrThrow` com a task ("No Suggestion found"), a guarda de
//! sugestão já decidida, o kind "order" (não suportado) e o efeito de cada kind:
//! - "breakdown": `JSON.parse(value)` com erro próprio, array de strings, e a transação que cria
//!   uma subtarefa por título (`suggestions::aceitar_breakdown`); devolve o array de Tasks;
//! - "newTask": `createTask(JSON.parse(value), "ui")` (`tasks_post::criar`) e o `taskId` da nova;
//! - "newGoal": `createGoal(JSON.parse(value))` (`goals::criar`);
//! - "linkGoal" e os demais: `updateTask(taskId, efeito)` (`tasks_patch::atualizar`); kind
//!   desconhecido manda efeito vazio.
//!
//! Só depois do efeito a sugestão vira "accepted": efeito que falha deixa a sugestão pendente.
//! Rejeitar não tem guarda: muda até uma sugestão já aceita.
//!
//! D5 (o banco não chega a esses estados): Int fora de 32 bits na task incluída (o Prisma falha
//! ao ler), `taskId` nulo num kind que não é "newTask", e o que o `JSON.parse` do V8 aceita e o
//! `serde_json` recusa no `value`.

// O erro dos passos é a própria resposta 400 (`Response`), devolvida com `?`: tamanho aceito.
#![allow(clippy::result_large_err)]

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, SqlitePool, capturas, suggestions};

use crate::escrita::{erro400, ler_json_v8};
use crate::json_v8::erro_json_v8;
use crate::tasks_patch::{atualizar, prop};
use crate::tasks_post::d5_prisma;
use crate::{goals, json, tasks_post};

type Passo<T> = Result<T, Response>;

pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let corpo = match ler_json_v8(req).await {
        Ok(v) => v,
        Err(msg) => return erro400(&msg),
    };
    if corpo.is_null() {
        return erro400("Cannot read properties of null (reading 'accept')");
    }
    let r = if prop(&corpo, "accept") == Some(&Value::Bool(true)) {
        aceitar(pool, id).await
    } else {
        rejeitar(pool, id).await
    };
    match r {
        Ok(resultado) => json(StatusCode::OK, &json!({ "resultado": resultado })),
        Err(r) => r,
    }
}

/// `prisma.suggestion.update` sem a linha.
fn sem_linha(e: Erro) -> Response {
    match e {
        Erro::NaoEncontrado(_) => erro400(
            "\nInvalid `prisma.suggestion.update()` invocation:\n\n\nAn operation failed because it depends on one or more records that were required but not found. Record to update not found.",
        ),
        e => erro400(&e.to_string()),
    }
}

/// `rejectSuggestion`: sem guarda de status.
async fn rejeitar(pool: &SqlitePool, id: &str) -> Passo<Value> {
    let s = suggestions::decidir(pool, id, "rejected", None).await.map_err(sem_linha)?;
    capturas::decidida(pool, id, None, Ms::agora()).await.map_err(|e| erro400(&e.to_string()))?;
    Ok(json!(s))
}

/// `JSON.parse(sugestao.value)` sem `try`: o erro sobe com a mensagem do V8.
fn parse_v8(value: &str) -> Passo<Value> {
    if let Some(msg) = erro_json_v8(value) {
        return Err(erro400(&msg));
    }
    serde_json::from_str(value).map_err(|e| erro400(&e.to_string()))
}

/// Os campos do `propose_new_task`, todos mostrados antes do aceite. `propose_plan` aceita qualquer
/// texto: um `sourcePath` escondido escolheria a pasta que o app abre.
fn so_campos_visiveis(proposta: Value) -> Value {
    match proposta {
        Value::Object(mut m) => {
            m.retain(|k, _| matches!(k.as_str(), "title" | "workspace" | "description" | "plannedFor" | "deadline"));
            Value::Object(m)
        }
        outra => outra,
    }
}

/// A pasta da proposta, só quando o motivo mostrado no cartão a escreve por extenso (varredura das pastas) e
/// ela é uma pasta de trabalho com handoff.
fn pasta_a_vista(proposta: &Value, motivo: &str) -> Option<String> {
    let p = proposta["sourcePath"].as_str().filter(|p| motivo.contains(&format!("na pasta {p}.")))?;
    let lida = tarefas_icm::abrir(&crate::icm::raiz(), p, &crate::tasks_get::hoje_sp()).ok()?;
    (lida.subiu == 0 && lida.handoff.is_some() && !lida.area.is_empty()).then(|| p.to_string())
}

async fn aceitar(pool: &SqlitePool, id: &str) -> Passo<Value> {
    let com = match suggestions::buscar_com_task(pool, id).await {
        Ok(c) => c,
        Err(Erro::NaoEncontrado(_)) => return Err(erro400("No Suggestion found")),
        Err(e) => return Err(erro400(&e.to_string())),
    };
    let s = com.sugestao;
    if s.status != "pending" {
        return Err(erro400(&format!(
            "sugestão já foi decidida (status=\"{}\") — não pode ser aceita de novo",
            s.status
        )));
    }
    match s.kind.as_str() {
        "order" => Err(erro400(&format!(
            "Aceitar sugestões do tipo \"{}\" ainda não é suportado (fica pra uma fase futura).",
            s.kind
        ))),
        "breakdown" => {
            // `JSON.parse` dentro de `try`: qualquer falha vira a mensagem própria.
            let lido = match erro_json_v8(&s.value) {
                Some(_) => None,
                None => serde_json::from_str::<Value>(&s.value).ok(),
            };
            let Some(lido) = lido else {
                return Err(erro400("valor da sugestão breakdown não é um JSON válido"));
            };
            let titulos: Option<Vec<String>> = match &lido {
                Value::Array(a) => a.iter().map(|t| t.as_str().map(str::to_string)).collect(),
                _ => None,
            };
            let Some(titulos) = titulos else {
                return Err(erro400("valor da sugestão breakdown precisa ser um array de strings (títulos)"));
            };
            if com.task.is_none() && !titulos.is_empty() {
                return Err(erro400("Cannot read properties of null (reading 'workspace')"));
            }
            match suggestions::aceitar_breakdown(pool, id, &titulos).await {
                Ok(criadas) => Ok(json!(criadas)),
                Err(Erro::Recusa(msg)) => Err(erro400(&msg)),
                Err(e) => Err(erro400(&e.to_string())),
            }
        }
        "newTask" => {
            let proposta = parse_v8(&s.value)?;
            // Diferença do TS: só entram os campos que o cartão mostra (a proposta vem de fora).
            let pasta = pasta_a_vista(&proposta, &s.rationale);
            let mut proposta = so_campos_visiveis(proposta);
            if let (Some(p), Some(m)) = (pasta, proposta.as_object_mut()) {
                m.insert("sourcePath".into(), Value::String(p));
            }
            // Diferença do TS ("ui"): a origem fica gravada, e o `abrir_claude` a usa.
            let task = tasks_post::criar(pool, &proposta, "sugestao").await?;
            suggestions::decidir(pool, id, "accepted", Some(Some(&task.id))).await.map_err(sem_linha)?;
            capturas::decidida(pool, id, Some(&task.id), Ms::agora()).await.map_err(|e| erro400(&e.to_string()))?;
            Ok(json!(task))
        }
        "newGoal" => {
            let proposta = parse_v8(&s.value)?;
            let goal = goals::criar(pool, &proposta).await?;
            suggestions::decidir(pool, id, "accepted", None).await.map_err(sem_linha)?;
            Ok(json!(goal))
        }
        kind => {
            let campo = match kind {
                "linkGoal" => Some("goalId"),
                "plannedFor" => Some("plannedFor"),
                "deadline" => Some("deadline"),
                "priority" => Some("priority"),
                "dependsOn" => Some("dependsOnId"),
                "parent" => Some("parentId"),
                _ => None,
            };
            let mut efeito = Map::new();
            if let Some(c) = campo {
                efeito.insert(c.to_string(), Value::String(s.value.clone()));
            }
            let Some(task_id) = s.task_id.as_deref() else {
                return Err(d5_prisma("task.findUniqueOrThrow", "where"));
            };
            let task = atualizar(pool, task_id, &efeito, "ui").await?;
            suggestions::decidir(pool, id, "accepted", None).await.map_err(sem_linha)?;
            Ok(json!(task))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn campo_que_o_cartao_nao_mostra_nao_entra() {
        let p = json!({"title": "t", "workspace": "pessoal", "deadline": "2026-12-30", "sourcePath": "C:\\x", "frequency": "daily"});
        assert_eq!(so_campos_visiveis(p), json!({"title": "t", "workspace": "pessoal", "deadline": "2026-12-30"}));
        assert_eq!(so_campos_visiveis(Value::Null), Value::Null);
    }
}
