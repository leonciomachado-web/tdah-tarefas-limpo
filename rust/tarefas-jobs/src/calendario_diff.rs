//! `scripts/tarefas-sync-calendario-diff.ts`: imprime em JSON o que a rotina
//! `sincronizar-calendario` precisa criar, atualizar e apagar no Google Calendar.
//! Só leitura: nem o banco nem o arquivo de estado são gravados (quem grava o
//! estado é o `tarefas-sync-calendario-marcar.ts`, que continua em TS).
//!
//! Estado: `CALENDARIO_SYNC_ESTADO` ou `.calendario-sync-estado.json` no diretório
//! atual (a `.cmd` faz `pushd` na raiz do projeto, como o `new URL("..", import.meta.url)`
//! do TS). Arquivo ausente, ilegível ou fora da forma vale como estado vazio; só
//! entradas com texto contam (`carregarEstado`).

use std::collections::HashSet;

use serde_json::{Map, Value};
use sqlx::SqlitePool;
use tarefas_dados::agenda;
use tarefas_nucleo::port;

pub const VAR_ESTADO: &str = "CALENDARIO_SYNC_ESTADO";
const ARQUIVO_PADRAO: &str = ".calendario-sync-estado.json";

/// `carregarEstado`: nunca falha.
pub fn carregar_estado(caminho: &str) -> Value {
    let Ok(bruto) = std::fs::read_to_string(caminho) else {
        return Value::Object(Map::new());
    };
    // O Node não tira o BOM; o `JSON.parse` dele recusa e o estado vira vazio.
    let Ok(Value::Object(mapa)) = serde_json::from_str::<Value>(&bruto) else {
        return Value::Object(Map::new());
    };
    Value::Object(mapa.into_iter().filter(|(_, v)| v.is_string()).collect())
}

pub fn caminho_estado() -> String {
    std::env::var(VAR_ESTADO).unwrap_or_else(|_| ARQUIVO_PADRAO.to_string())
}

/// O JSON da saída (`JSON.stringify(..., null, 2)`).
pub async fn montar(pool: &SqlitePool, estado: &Value) -> Result<String, String> {
    let para_criar = agenda::para_criar(pool).await.map_err(|e| e.to_string())?;
    let com_evento = agenda::com_evento(pool).await.map_err(|e| e.to_string())?;
    let para_apagar = agenda::para_apagar(pool).await.map_err(|e| e.to_string())?;

    let candidatas: Vec<Value> =
        com_evento.iter().map(serde_json::to_value).collect::<Result<_, _>>().map_err(|e| e.to_string())?;
    let alteradas = port::tarefas_alteradas(candidatas, estado.clone())?;
    // O núcleo devolve `Value` (chaves em ordem alfabética): filtro as linhas
    // originais pelo id para manter a ordem do `select`.
    let ids: HashSet<&str> = alteradas.iter().filter_map(|v| v.get("id").and_then(Value::as_str)).collect();
    let para_atualizar: Vec<_> = com_evento.iter().filter(|t| ids.contains(t.id.as_str())).collect();

    // Chaves na ordem da saída do TS (`serde_json` sem `preserve_order` ordenaria).
    let a = serde_json::to_string_pretty(&para_criar).map_err(|e| e.to_string())?;
    let b = serde_json::to_string_pretty(&para_atualizar).map_err(|e| e.to_string())?;
    let c = serde_json::to_string_pretty(&para_apagar).map_err(|e| e.to_string())?;
    Ok(format!(
        "{{\n  \"paraCriar\": {},\n  \"paraAtualizar\": {},\n  \"paraApagar\": {}\n}}",
        recuar(&a),
        recuar(&b),
        recuar(&c)
    ))
}

/// Recua em 2 espaços toda linha menos a primeira (o valor entra aninhado).
fn recuar(json: &str) -> String {
    json.replace('\n', "\n  ")
}
