//! `mcp-remoto/projecao.ts`: o que sai de cada tarefa. Lista fechada de campos.
//! `googleEventId` e `goalId` nunca saem; campos nulos não saem.

use serde_json::{Map, Value};
use tarefas_dados::remoto::TarefaBruta;

/// Corta em `max` unidades UTF-16 (como o `slice` do JS) sem deixar um substituto alto solto no fim.
/// Devolve o texto e se houve corte.
pub fn cortar_texto(texto: &str, max: usize) -> (String, bool) {
    let unidades: Vec<u16> = texto.encode_utf16().collect();
    if unidades.len() <= max {
        return (texto.to_string(), false);
    }
    let mut fim = max;
    if fim > 0 && (0xD800..0xDC00).contains(&unidades[fim - 1]) {
        fim -= 1;
    }
    (String::from_utf16_lossy(&unidades[..fim]), true)
}

pub fn projetar_tarefa(t: &TarefaBruta, corte_descricao: usize) -> Value {
    let mut o = Map::new();
    let texto = |o: &mut Map<String, Value>, k: &str, v: &Option<String>| {
        if let Some(v) = v {
            o.insert(k.into(), Value::String(v.clone()));
        }
    };
    o.insert("id".into(), Value::String(t.id.clone()));
    o.insert("title".into(), Value::String(t.title.clone()));
    o.insert("status".into(), Value::String(t.status.clone()));
    o.insert("workspace".into(), Value::String(t.workspace.clone()));
    texto(&mut o, "plannedFor", &t.planned_for);
    texto(&mut o, "plannedTime", &t.planned_time);
    texto(&mut o, "deadline", &t.deadline);
    texto(&mut o, "deadlineTime", &t.deadline_time);
    texto(&mut o, "priority", &t.priority);
    if let Some(d) = t.description.as_ref().filter(|d| !d.is_empty()) {
        let (cortado, truncado) = cortar_texto(d, corte_descricao);
        o.insert("description".into(), Value::String(cortado));
        if truncado {
            o.insert("descriptionTruncada".into(), Value::Bool(true));
        }
    }
    texto(&mut o, "sourcePath", &t.source_path);
    texto(&mut o, "sourceSessionId", &t.source_session_id);
    Value::Object(o)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn corte_nao_parte_emoji() {
        // "ab" + 😀 (2 unidades): cortar em 3 deixaria o substituto alto solto.
        let (t, cortou) = cortar_texto("ab😀cd", 3);
        assert_eq!(t, "ab");
        assert!(cortou);
        let (t, cortou) = cortar_texto("ab😀cd", 4);
        assert_eq!(t, "ab😀");
        assert!(cortou);
        assert_eq!(cortar_texto("abc", 3), ("abc".to_string(), false));
    }
}
