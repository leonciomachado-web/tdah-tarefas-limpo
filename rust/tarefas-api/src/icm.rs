//! O próximo passo do `_HANDOFF.md` da pasta de cada tarefa, no formato `DoHandoff` das telas.
//!
//! Lido do disco a cada pedido (a crate guarda em memória por data do arquivo). Nunca vai para o banco, para o
//! log nem para aviso: o conteúdo de uma pasta só aparece junto da tarefa dela.

use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::{Value, json};
use tarefas_dados::modelos::Task;

/// Caminho que o Windows nunca cria: sem raiz configurada nada fica "dentro das pastas", nem relativo
/// à pasta atual.
const SEM_RAIZ: &str = r"?:\sem-raiz";

/// A raiz das pastas de trabalho (ver `tarefas_dados::local::raiz_das_pastas`).
pub fn raiz() -> PathBuf {
    PathBuf::from(tarefas_dados::local::raiz_das_pastas().unwrap_or_else(|| SEM_RAIZ.into()))
}

/// `{ passo, data, ambiguo, selo }`, ou nulo se a pasta não tem handoff. `trabalho` é o instante da última conversa.
pub(crate) fn na_tela(caminho: &str, trabalho: Option<i64>, hoje: &str) -> Value {
    let Ok(p) = tarefas_icm::abrir(&raiz(), caminho, hoje) else { return Value::Null };
    // Sem área é a própria raiz: o handoff dela é da casa toda, não desta tarefa.
    if p.area.is_empty() {
        return Value::Null;
    }
    let Some(h) = &p.handoff else { return Value::Null };
    let passo = h.conteudo.passo.as_ref();
    json!({
        "passo": passo.map(|x| &x.texto),
        "data": passo.and_then(|x| x.data.as_ref()).or(h.conteudo.data_topo.as_ref()),
        "ambiguo": passo.is_some_and(|x| x.ambiguo),
        "selo": tarefas_icm::selos(&p, trabalho, hoje).first().map(|s| s.frase()),
    })
}

/// O mesmo para várias tarefas, por id, fora do fio assíncrono (lê disco).
pub(crate) async fn de_varias(tarefas: &[&Task], trabalho: &HashMap<String, i64>, hoje: &str) -> HashMap<String, Value> {
    let pedidos: Vec<(String, String, Option<i64>)> = tarefas
        .iter()
        .filter_map(|t| {
            let c = t.source_path.as_deref().map(str::trim).filter(|c| !c.is_empty())?;
            Some((t.id.clone(), c.to_string(), trabalho.get(&t.id).copied()))
        })
        .collect();
    let hoje = hoje.to_string();
    tokio::task::spawn_blocking(move || pedidos.into_iter().map(|(id, c, w)| (id, na_tela(&c, w, &hoje))).collect())
        .await
        .unwrap_or_default()
}
