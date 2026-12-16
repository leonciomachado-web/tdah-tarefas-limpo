//! As tools só de leitura (`mcp-server/tools.ts`) e os helpers das respostas.

use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::modelos::Task;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, email, perfil, suggestions, tasks};
use tarefas_nucleo::port::{date_value, pagina};

/// Teto do texto de `list_tasks`, em unidades UTF-16 (`String.length`).
const TETO_CARACTERES: usize = 60_000;
const AVISO: &str = "Há mais resultados. Peça a próxima página com cursor=proximoCursor, ou refine o filtro.";

pub async fn chamar(pool: &SqlitePool, nome: &str, args: &Map<String, Value>) -> Result<String, String> {
    // Texto vazio é "sem filtro", como o `if (filter.x)` do TS.
    let texto = |k: &str| args.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
    match nome {
        "list_tasks" => {
            let todas = tasks::listar_tasks(pool, texto("workspace"), texto("status"), texto("dueBefore"))
                .await
                .map_err(erro)?;
            let limite = args.get("limite").and_then(Value::as_f64);
            paginar(todas, texto("status").is_none(), limite, texto("cursor"))
        }
        "list_suggestions" => json(&suggestions::listar(pool, texto("taskId"), texto("status")).await.map_err(erro)?),
        "list_goals" => tarefas_api::arvore_de_metas_json(pool).await,
        "list_perfil_observacoes" => {
            let desde = texto("desde")
                .map(|d| data(&format!("{d}T00:00:00")).ok_or("desde inválido"))
                .transpose()?;
            json(&perfil::listar_observacoes(pool, texto("origem"), desde).await.map_err(erro)?)
        }
        "get_perfil_tdah" => json(&perfil::get_perfil_tdah(pool).await.map_err(erro)?),
        "list_email_digest_items" => {
            let desde = texto("recebidoDesde")
                .map(|d| data(&format!("{d}T00:00:00Z")).ok_or("recebidoDesde inválido"))
                .transpose()?;
            let so_ids = matches!(args.get("somenteIds"), Some(Value::Bool(true)))
                || texto("somenteIds") == Some("true");
            if so_ids {
                json(&email::listar_ids(pool, texto("status"), desde).await.map_err(erro)?)
            } else {
                json(&email::listar(pool, texto("status"), desde).await.map_err(erro)?)
            }
        }
        _ => Err(format!("tool {nome} ainda não portada para o Rust")),
    }
}

pub fn erro(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn json(v: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(v).map_err(erro)
}

/// `new Date(texto)`; `None` quando o JS daria "Invalid Date".
pub fn data(texto: &str) -> Option<Ms> {
    let ms = tarefas_api::data_js(texto);
    ms.is_finite().then_some(Ms(ms as i64))
}

/// `paginar` + `listarComTeto` de `lib/paginacaoTarefas.ts`. Ordem e cursor são
/// os já portados em `tarefas-nucleo`.
fn paginar(
    mut todas: Vec<Task>,
    sem_concluidas: bool,
    limite: Option<f64>,
    cursor: Option<&str>,
) -> Result<String, String> {
    if sem_concluidas {
        todas.retain(|t| t.status != "done");
    }
    let limite = pagina::limite_efetivo(limite) as usize;
    // A forma que o `comparar` portado lê: `createdAt` como Date, e `i` para
    // voltar à Task original depois de ordenar.
    let chaves: Vec<Value> = todas
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut v = serde_json::to_value(t).map_err(erro)?;
            v["createdAt"] = date_value(t.created_at.0 as f64);
            v["i"] = Value::from(i);
            Ok(v)
        })
        .collect::<Result<_, String>>()?;
    let ordenadas = pagina::ordenar(&Value::Array(chaves))?;
    let inicio = match cursor {
        Some(c) => {
            let marca = pagina::decodificar_cursor(c)
                .map_err(|_| "Cursor inválido. Peça a primeira página de novo, sem cursor.".to_string())?;
            let mut inicio = ordenadas.len();
            for (posicao, t) in ordenadas.iter().enumerate() {
                if pagina::comparar(t, &marca)? > 0.0 {
                    inicio = posicao;
                    break;
                }
            }
            inicio
        }
        None => 0,
    };
    let itens = &ordenadas[inicio..ordenadas.len().min(inicio + limite)];
    let restantes = ordenadas.len() - (inicio + itens.len());
    let mut cursores = Vec::new();
    let mut textos = Vec::new();
    for chave in itens {
        cursores.push(pagina::codificar_cursor(chave)?);
        let i = chave["i"].as_u64().unwrap_or_default() as usize;
        textos.push(json(&todas[i])?);
    }
    let montar = |n: usize| {
        let mais = n < itens.len() || restantes > 0;
        let mut s = format!(r#"{{"total":{},"retornadas":{n},"truncado":{mais}"#, todas.len());
        if mais {
            s += &format!(r#","aviso":{}"#, pagina::quote(AVISO));
            if n > 0 {
                s += &format!(r#","proximoCursor":{}"#, pagina::quote(&cursores[n - 1]));
            }
        }
        s + &format!(r#","tarefas":[{}]}}"#, textos[..n].join(","))
    };
    let mut n = 0;
    while n < itens.len() && montar(n + 1).encode_utf16().count() <= TETO_CARACTERES {
        n += 1;
    }
    Ok(montar(n))
}
