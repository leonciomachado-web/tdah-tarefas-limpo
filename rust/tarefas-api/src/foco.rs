//! `PATCH /api/foco/{id}`: o que ajuda a começar e a voltar. Só existe em Rust.
//!
//! Corpo: `{ proximoPasso?, ondeParei?, quemFaz?, prazoTipo?, fatal? }`; ausente não mexe, `null` apaga.
//! Resposta: `{ foco, antes }`, e `antes` serve de corpo para desfazer.
//!
//! O prazo fatal continua sendo a marca `#fatal` na descrição: é ela que o alarme do celular lê.
//! Mexer aqui não muda `updatedAt` da tarefa (as sugestões pendentes dela não vencem por isso).

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::foco::{self, Foco, FocoParcial};
use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, tasks};
use tarefas_nucleo::port;

use crate::escrita::{erro400, ler_json};
use crate::sanitizar::{limpar_linha, limpar_texto};
use crate::{json as resposta, tasks_patch};

pub(crate) const QUEM: [&str; 3] = ["eu", "claude", "terceiro"];
pub(crate) const PRAZOS: [&str; 2] = ["real", "meta"];
const MAX_PASSO: usize = 280;
const MAX_NOTA: usize = 1000;

pub(crate) fn eh_fatal(t: &Task) -> bool {
    port::eh_fatal(t.description.clone()).unwrap_or(false)
}

/// Um campo de texto do corpo: `None` = ausente; `Some(None)` = apagar.
fn texto(m: &Map<String, Value>, k: &str, maximo: usize, limpar: fn(&str) -> String) -> Result<Option<Option<String>>, String> {
    match m.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => {
            let s = limpar(s);
            if s.chars().count() > maximo {
                return Err(format!("{k} is longer than {maximo} characters"));
            }
            Ok(Some((!s.is_empty()).then_some(s)))
        }
        Some(_) => Err(format!("{k} must be text")),
    }
}

fn opcao(m: &Map<String, Value>, k: &str, aceitos: &[&str]) -> Result<Option<Option<String>>, String> {
    let v = texto(m, k, 20, limpar_linha)?;
    match &v {
        Some(Some(s)) if !aceitos.contains(&s.as_str()) => Err(format!("{k} must be one of: {}", aceitos.join(", "))),
        _ => Ok(v),
    }
}

/// Lê e confere o corpo sem gravar nada.
pub(crate) fn ler(m: &Map<String, Value>) -> Result<FocoParcial, String> {
    Ok(FocoParcial {
        proximo_passo: texto(m, "proximoPasso", MAX_PASSO, limpar_linha)?,
        onde_parei: texto(m, "ondeParei", MAX_NOTA, limpar_texto)?,
        quem_faz: opcao(m, "quemFaz", &QUEM)?,
        prazo_tipo: opcao(m, "prazoTipo", &PRAZOS)?,
    })
}

/// Grava e registra no histórico o que mudou.
pub(crate) async fn gravar(pool: &SqlitePool, id: &str, p: FocoParcial, origem: &str) -> Result<(Foco, Foco), String> {
    let texto = |e: tarefas_dados::Erro| e.to_string();
    let (antes, depois) = foco::gravar(pool, id, p, Ms::agora()).await.map_err(texto)?;
    let campos = [
        ("proximoPasso", &antes.proximo_passo, &depois.proximo_passo),
        ("ondeParei", &antes.onde_parei, &depois.onde_parei),
        ("quemFaz", &antes.quem_faz, &depois.quem_faz),
        ("prazoTipo", &antes.prazo_tipo, &depois.prazo_tipo),
    ];
    for (campo, a, d) in campos.into_iter().filter(|(_, a, d)| a != d) {
        tasks::criar_evento(pool, id, campo, a.as_deref(), d.as_deref(), origem).await.map_err(texto)?;
    }
    Ok((antes, depois))
}

fn como_json(f: &Foco, fatal: bool) -> Value {
    json!({ "proximoPasso": f.proximo_passo, "ondeParei": f.onde_parei, "ondePareiEm": f.onde_parei_em,
        "quemFaz": f.quem_faz, "prazoTipo": f.prazo_tipo, "fatal": fatal })
}

/// O mesmo, no formato que as telas leem dentro de outras respostas.
pub(crate) fn na_tela(f: Option<&Foco>, t: &Task) -> Value {
    f.map_or_else(|| como_json(&Foco::vazio(&t.id), eh_fatal(t)), |f| como_json(f, eh_fatal(t)))
}

/// Descrição com ou sem a marca, sem mexer no resto do texto.
pub(crate) fn marcar_fatal(descricao: Option<&str>, fatal: bool) -> String {
    let d = descricao.unwrap_or_default();
    if fatal {
        return if d.trim().is_empty() { "#fatal".into() } else { format!("{}\n#fatal", d.trim_end()) };
    }
    let mut s = d.to_string();
    // A marca vale sem distinguir maiúsculas; `#fatalidade` é outra palavra.
    while let Some(i) = s.to_ascii_lowercase().match_indices("#fatal").map(|(i, _)| i).find(|i| {
        !s[i + 6..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    }) {
        s.replace_range(i..i + 6, "");
    }
    s.trim().to_string()
}

pub async fn patch(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let Some(Value::Object(corpo)) = ler_json(req).await else { return erro400("the body must be a JSON object") };
    let parcial = match ler(&corpo) {
        Ok(p) => p,
        Err(e) => return erro400(&e),
    };
    let fatal = match corpo.get("fatal") {
        None => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return erro400("fatal must be true or false"),
    };
    let t = match tasks::buscar_task(pool, id).await {
        Ok(Some(t)) => t,
        Ok(None) => return erro400("Task not found."),
        Err(e) => return erro400(&e.to_string()),
    };
    let era = eh_fatal(&t);
    if fatal == Some(true) && t.deadline.as_deref().is_none_or(str::is_empty) {
        return erro400("To mark it as a hard deadline, the task needs a due date.");
    }
    if let Some(f) = fatal.filter(|f| *f != era) {
        let campos = Map::from_iter([("description".to_string(), json!(marcar_fatal(t.description.as_deref(), f)))]);
        if let Err(r) = tasks_patch::atualizar(pool, id, &campos, "ui").await {
            return r;
        }
    }
    match gravar(pool, id, parcial, "ui").await {
        Ok((antes, depois)) => resposta(
            StatusCode::OK,
            &json!({ "foco": como_json(&depois, fatal.unwrap_or(era)), "antes": corpo_de_volta(&corpo, &como_json(&antes, era)) }),
        ),
        Err(e) => erro400(&e),
    }
}

/// Só os campos que o pedido mudou, com o valor de antes.
fn corpo_de_volta(pedido: &Map<String, Value>, antes: &Value) -> Value {
    Value::Object(pedido.keys().filter_map(|k| antes.get(k).map(|v| (k.clone(), v.clone()))).collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn marca_fatal_vai_e_volta() {
        assert_eq!(marcar_fatal(Some("Ofício.\n"), true), "Ofício.\n#fatal");
        assert_eq!(marcar_fatal(None, true), "#fatal");
        assert_eq!(marcar_fatal(Some("Ofício.\n#fatal"), false), "Ofício.");
        assert_eq!(marcar_fatal(Some("#FATAL ação #fatalidade"), false), "ação #fatalidade");
    }

    #[test]
    fn corpo_conferido_antes_de_gravar() {
        let m = |v: Value| v.as_object().unwrap().clone();
        assert!(ler(&m(json!({ "quemFaz": "gato" }))).is_err());
        assert!(ler(&m(json!({ "proximoPasso": 3 }))).is_err());
        assert!(ler(&m(json!({ "proximoPasso": "é".repeat(281) }))).is_err());
        let p = ler(&m(json!({ "proximoPasso": "  abrir\n o arquivo ", "ondeParei": null }))).unwrap();
        assert_eq!((p.proximo_passo, p.onde_parei, p.quem_faz), (Some(Some("abrir o arquivo".into())), Some(None), None));
    }
}
