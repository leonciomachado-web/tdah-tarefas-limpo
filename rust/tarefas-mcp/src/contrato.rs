//! O contrato capturado do TS e a validação de argumentos que o zod fazia.

use std::sync::LazyLock;

use serde_json::{Map, Value};

const BRUTO: &str = include_str!("../../f5/contrato-mcp.json");
/// Os exemplos das descrições seguem as pastas desta instalação; no pacote ficam neutros.
const EXEMPLOS: (&str, &str) = match option_env!("TAREFAS_PACOTE") {
    Some(_) => ("", "um projeto ou assunto com pasta própria, etc."),
    None => (" (financas/atelier/musica/produtos/comercial)", "um caso em financas/casos/, um projeto em produtos/, etc."),
};

/// O contrato com os marcadores `{{NOME}}`, `{{AREAS}}` e `{{PASTAS}}` preenchidos.
fn montar(nome: &str, (areas, pastas): (&str, &str)) -> Value {
    // O nome entra dentro de um texto JSON: escapado como tal.
    let nome = serde_json::to_string(nome).expect("texto");
    let texto = BRUTO.replace("{{AREAS}}", areas).replace("{{PASTAS}}", pastas).replace("{{NOME}}", &nome[1..nome.len() - 1]);
    serde_json::from_str(&texto).expect("contrato-mcp.json")
}

static CONTRATO: LazyLock<Value> = LazyLock::new(|| montar(&tarefas_dados::local::nome(), EXEMPLOS));

#[cfg(test)]
mod testes_montagem {
    use super::*;

    #[test]
    fn nome_e_exemplos_entram_nas_descricoes() {
        let texto = montar("Ana \"A\"", ("", "uma pasta qualquer")).to_string();
        assert!(texto.contains("Ana") && texto.contains("uma pasta qualquer"));
        assert!(!texto.contains("{{") && !texto.contains("the user") && !texto.contains("financas/casos"));
        let casa = montar("the user", (" (financas)", "um caso em financas/casos/")).to_string();
        assert!(casa.contains("pedido explícito do the user") && casa.contains("CLAUDE.md raiz (financas);"));
    }
}

pub fn tools() -> &'static Value {
    &CONTRATO["tools"]
}

/// Como o zod: devolve só as chaves declaradas no `inputSchema`, na ordem do
/// schema, também nos objetos dentro de arrays. O texto do erro é diferente do
/// zod (D5).
pub fn validar(nome: &str, args: Option<Value>) -> Result<Map<String, Value>, String> {
    let tool = tools()
        .as_array()
        .and_then(|a| a.iter().find(|t| t["name"] == nome))
        .ok_or_else(|| format!("MCP error -32602: Tool {nome} not found"))?;
    let invalido = |detalhe: String| {
        format!("MCP error -32602: Input validation error: Invalid arguments for tool {nome}: {detalhe}")
    };
    let Some(Value::Object(args)) = args else {
        return Err(invalido("arguments ausente".into()));
    };
    let schema = &tool["inputSchema"];
    objeto(schema, schema, args).map_err(invalido)
}

/// Um objeto contra `properties` e `required`.
fn objeto(raiz: &Value, s: &Value, mut v: Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut saida = Map::new();
    for (k, prop) in s["properties"].as_object().into_iter().flatten() {
        match v.remove(k) {
            Some(valor) => {
                let limpo = aceita(raiz, prop, valor).ok_or_else(|| format!("{k}: valor inválido"))?;
                saida.insert(k.clone(), limpo);
            }
            None if s["required"].as_array().is_some_and(|r| r.iter().any(|o| o == k)) => {
                return Err(format!("{k}: obrigatório"));
            }
            None => {}
        }
    }
    Ok(saida)
}

/// O subconjunto de JSON Schema que o contrato usa. `None` = recusado.
fn aceita(raiz: &Value, s: &Value, v: Value) -> Option<Value> {
    if let Some(r) = s["$ref"].as_str() {
        return aceita(raiz, raiz.pointer(r.trim_start_matches('#'))?, v);
    }
    if let Some(opcoes) = s["anyOf"].as_array() {
        return opcoes.iter().find_map(|o| aceita(raiz, o, v.clone()));
    }
    let tipo_ok = |t: &str| match t {
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.as_f64().is_some_and(|n| n.fract() == 0.0),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => false,
    };
    let tipo = match &s["type"] {
        Value::String(t) => tipo_ok(t),
        Value::Array(ts) => ts.iter().filter_map(Value::as_str).any(tipo_ok),
        _ => true,
    };
    if !tipo || s["enum"].as_array().is_some_and(|e| !e.contains(&v)) {
        return None;
    }
    let ok = match &v {
        Value::String(texto) => {
            // zod conta `.length`: unidades UTF-16.
            let n = texto.encode_utf16().count() as u64;
            s["minLength"].as_u64().is_none_or(|m| n >= m)
                && s["maxLength"].as_u64().is_none_or(|m| n <= m)
                && s["pattern"].as_str().is_none_or(|p| {
                    // `\d` do JS é só ASCII.
                    regex_lite::Regex::new(p).is_ok_and(|r| r.is_match(texto))
                })
        }
        Value::Number(numero) => {
            let n = numero.as_f64().unwrap_or(f64::NAN);
            s["minimum"].as_f64().is_none_or(|m| n >= m)
                && s["maximum"].as_f64().is_none_or(|m| n <= m)
                && s["exclusiveMinimum"].as_f64().is_none_or(|m| n > m)
        }
        Value::Array(itens) => s["minItems"].as_u64().is_none_or(|m| itens.len() as u64 >= m),
        _ => true,
    };
    if !ok {
        return None;
    }
    match v {
        Value::Array(itens) => itens
            .into_iter()
            .map(|i| aceita(raiz, &s["items"], i))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        Value::Object(m) if s["properties"].is_object() => objeto(raiz, s, m).ok().map(Value::Object),
        outro => Some(outro),
    }
}
