//! `app/api/settings/metas/route.ts`: `GET` e `PATCH`.
//!
//! O `PATCH`, na ordem da rota: JSON (400 fixo), zod `patchMetasSchema` (400 com as mensagens
//! juntadas por "; ", na ordem do schema), guarda de origem (403) e `updateSettings`, um upsert
//! da linha id=1, com 200 `metasResponse`.
//!
//! O Int do Prisma: `metaTokens5h` a partir de 2^63 falha antes do UPDATE (500 sem gravar);
//! abaixo disso o valor é gravado e a leitura de volta falha fora do Int de 32 bits (500 com a
//! linha já gravada). Com um Int estourado no banco, todo `GET` e `PATCH` seguinte também dá
//! 500. O 500 do Next nesses casos tem corpo vazio e sem `content-type`.
//!
//! D5: `1e400` (o zod diz "Number must be finite"; o `serde_json` recusa o número e a rota
//! responde a mensagem de JSON inválido).

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::modelos::Settings;
use tarefas_dados::settings::{self, SettingsParcial};
use tarefas_dados::SqlitePool;

use crate::escrita::{ler_json, origem_autorizada, tipo_zod};
use crate::{erro500_vazio, json, numero_js};

/// `metasResponse(settings)`, na ordem do objeto do TS.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Metas {
    #[serde(serialize_with = "numero_js::serializar_opcao")]
    meta_custo5h_usd: Option<f64>,
    #[serde(serialize_with = "numero_js::serializar_opcao")]
    meta_custo7d_usd: Option<f64>,
    meta_tokens5h: Option<i64>,
}

#[derive(Serialize)]
struct CorpoErro<'a> {
    error: &'a str,
}

fn erro(status: StatusCode, msg: &str) -> Response {
    json(status, &CorpoErro { error: msg })
}

/// A leitura de uma linha `Settings` pelo Prisma: qualquer coluna `Int` fora de 32 bits falha.
fn int_estourado(s: &Settings) -> bool {
    let fora = |n: i64| i32::try_from(n).is_err();
    fora(s.id) || fora(s.lunch_min) || fora(s.day_start_offset_h) || s.meta_tokens5h.is_some_and(fora)
}

fn responder(s: Settings) -> Response {
    if int_estourado(&s) {
        return erro500_vazio("Settings com Int fora de 32 bits");
    }
    json(
        StatusCode::OK,
        &Metas { meta_custo5h_usd: s.meta_custo5h_usd, meta_custo7d_usd: s.meta_custo7d_usd, meta_tokens5h: s.meta_tokens5h },
    )
}

/// `GET`: `getSettings()` faz upsert da linha id=1 (cria `Settings` na leitura).
pub async fn get(pool: &SqlitePool) -> Response {
    match settings::get_settings(pool).await {
        Ok(s) => responder(s),
        Err(e) => erro500_vazio(&e.to_string()),
    }
}

/// Um campo `z.number()...nullable().optional()`: `Ok(None)` ausente, `Ok(Some(None))` null.
fn numero_zod(m: &Map<String, Value>, k: &str, inteiro: bool, erros: &mut Vec<String>) -> Option<Option<f64>> {
    match m.get(k) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(Value::Number(n)) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            let antes = erros.len();
            if inteiro && f.fract() != 0.0 {
                erros.push(format!("{k}: Expected integer, received float"));
            }
            if f < 0.0 {
                erros.push(format!("{k}: Number must be greater than or equal to 0"));
            }
            (erros.len() == antes).then_some(Some(f))
        }
        Some(outro) => {
            erros.push(format!("{k}: Expected number, received {}", tipo_zod(outro)));
            None
        }
    }
}

pub async fn patch(pool: &SqlitePool, req: Request) -> Response {
    let origem_ok = origem_autorizada(req.headers());
    let Some(corpo) = ler_json(req).await else {
        return erro(StatusCode::BAD_REQUEST, "corpo da requisição não é JSON válido");
    };
    let m = match &corpo {
        Value::Object(m) => m,
        outro => return erro(StatusCode::BAD_REQUEST, &format!(": Expected object, received {}", tipo_zod(outro))),
    };
    let mut erros = Vec::new();
    let custo5h = numero_zod(m, "metaCusto5hUsd", false, &mut erros);
    let custo7d = numero_zod(m, "metaCusto7dUsd", false, &mut erros);
    let tokens = numero_zod(m, "metaTokens5h", true, &mut erros);
    if !erros.is_empty() {
        return erro(StatusCode::BAD_REQUEST, &erros.join("; "));
    }
    if !origem_ok {
        return erro(StatusCode::FORBIDDEN, "origem não confiável");
    }
    // O motor do Prisma não converte um inteiro a partir de 2^63: falha antes do UPDATE.
    let meta_tokens5h = match tokens {
        Some(Some(f)) if f >= 2f64.powi(63) => return erro500_vazio("metaTokens5h acima de 2^63"),
        Some(Some(f)) => Some(Some(f as i64)),
        Some(None) => Some(None),
        None => None,
    };
    let parcial =
        SettingsParcial { meta_custo5h_usd: custo5h, meta_custo7d_usd: custo7d, meta_tokens5h, ..Default::default() };
    match settings::update_settings(pool, parcial).await {
        Ok(s) => responder(s),
        Err(e) => erro500_vazio(&e.to_string()),
    }
}
