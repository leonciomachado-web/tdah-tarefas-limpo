//! Rotas `/api` do app Tarefas em Rust (F3). A porta da frente (`rust/app`)
//! chama [`responder`] para as rotas ligadas pelo `app wire`; o resto continua
//! no Node. `RUST_ANYTHING_UNIT_TAREFAS_API=original` devolve tudo ao Node.
//!
//! Cada rota reproduz a do Next byte a byte: status, `content-type`, o `vary`
//! que o Next acrescenta (diferença a remover só na F6/F7, com o ok do usuário) e
//! o corpo do `NextResponse.json` (ordem das chaves = ordem do objeto no TS).

use std::collections::HashMap;

use axum::body::Body;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::SqlitePool;
use tarefas_dados::modelos::Task;
use tokio::sync::OnceCell;

pub use abrir_pasta::raiz as raiz_do_app;
pub use escrita::portao;

mod abrir_claude;
mod agenda;
mod agora;
mod abrir_pasta;
mod ics_leitura;
mod caminho_win32;
mod email_digest;
mod capturas;
mod config;
mod decidir;
mod dia;
mod estimativas;
mod env_next;
mod datas;
mod escrita;
mod eventos;
mod feed_ics;
mod ficha;
mod foco;
mod goals;
pub mod icm;
mod ics;
mod jobruns;
mod json_js;
mod json_v8;
mod lote_dia;
mod metas;
mod metricas;
mod numero_js;
mod objetivos;
mod orquestrador;
mod orquestrador_ao_vivo;
mod pastas;
mod perfil_tdah;
mod preferencias;
mod sanitizar;
mod semana;
mod sessoes;
mod stat_win;
mod suggestions;
mod suggestions_patch;
mod tasks_get;
mod tasks_patch;
mod tasks_post;
mod worklog;

/// `listGoalsArvore` como texto JSON (o `list_goals` do MCP).
pub async fn arvore_de_metas_json(pool: &SqlitePool) -> Result<String, String> {
    goals::arvore_json(pool).await
}

/// `createTask`, `updateTask` e `completeTask` para o MCP: a Task como texto JSON, ou o
/// `err.message` do TS.
pub async fn criar_tarefa_json(pool: &SqlitePool, corpo: &Value, origem: &str) -> Result<String, String> {
    tarefa_em_texto(tasks_post::criar(pool, corpo, origem).await).await
}

pub async fn atualizar_tarefa_json(
    pool: &SqlitePool,
    id: &str,
    campos: &Map<String, Value>,
    origem: &str,
) -> Result<String, String> {
    tarefa_em_texto(tasks_patch::atualizar(pool, id, campos, origem).await).await
}

pub async fn concluir_tarefa_json(pool: &SqlitePool, id: &str, origem: &str) -> Result<String, String> {
    tarefa_em_texto(tasks_patch::completar(pool, id, origem).await).await
}

/// `PATCH` do foco para o MCP, sem o prazo fatal: grava com histórico e devolve o foco como ficou.
pub async fn gravar_foco_json(
    pool: &SqlitePool,
    id: &str,
    campos: &Map<String, Value>,
    origem: &str,
) -> Result<String, String> {
    let parcial = foco::ler(campos)?;
    if tarefas_dados::tasks::buscar_task(pool, id).await.map_err(|e| e.to_string())?.is_none() {
        return Err("Tarefa não encontrada.".into());
    }
    let (_, depois) = foco::gravar(pool, id, parcial, origem).await?;
    serde_json::to_string(&depois).map_err(|e| e.to_string())
}

/// O erro do domínio já vem pronto como `Response` `{ error }`: lê o texto de volta.
async fn tarefa_em_texto(r: Result<Task, Response>) -> Result<String, String> {
    let resposta = match r {
        Ok(t) => return serde_json::to_string(&t).map_err(|e| e.to_string()),
        Err(resposta) => resposta,
    };
    let bytes = axum::body::to_bytes(resposta.into_body(), usize::MAX).await.map_err(|e| e.to_string())?;
    let corpo: Option<Value> = serde_json::from_slice(&bytes).ok();
    Err(corpo
        .as_ref()
        .and_then(|c| c["error"].as_str())
        .map_or_else(|| String::from_utf8_lossy(&bytes).into_owned(), str::to_string))
}

/// O que pode ser lido antes de alguém pedir. Chamar uma vez, depois de o servidor estar no ar.
pub fn aquecer() {
    std::thread::spawn(pastas::aquecer);
}

/// `limparLinha` de `lib/sanitizar.ts`.
pub fn linha_limpa(texto: &str) -> String {
    sanitizar::limpar_linha(texto)
}

/// `limparTexto` de `lib/sanitizar.ts`.
pub fn texto_limpo(texto: &str) -> String {
    sanitizar::limpar_texto(texto)
}

/// `new Date(texto)` do V8 em milissegundos; `NaN` para data inválida.
pub fn data_js(texto: &str) -> f64 {
    datas::parse_local(texto)
}

/// O `vary` que o Next põe em toda resposta de rota `/api`.
const VARY_NEXT: &str = "RSC, Next-Router-State-Tree, Next-Router-Prefetch";

static POOL: OnceCell<SqlitePool> = OnceCell::const_new();

/// O pool do mesmo `tarefas.db` do Node, aberto na 1ª rota pelo `DATABASE_URL`.
async fn pool() -> Result<&'static SqlitePool, String> {
    POOL.get_or_try_init(|| async {
        let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL ausente".to_string())?;
        tarefas_dados::conectar(&url).await.map_err(|e| e.to_string())
    })
    .await
}

/// `NextResponse.json(corpo, { status })`.
fn json<T: Serialize>(status: StatusCode, corpo: &T) -> Response {
    match serde_json::to_vec(corpo) {
        Ok(bytes) => Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::VARY, VARY_NEXT)
            .body(Body::from(bytes))
            .unwrap_or_else(|_| erro_interno("resposta inválida")),
        Err(e) => erro_interno(&e.to_string()),
    }
}

/// Falha que o Next devolveria como 500 (exceção não tratada na rota).
fn erro_interno(motivo: &str) -> Response {
    eprintln!("tarefas-api: erro interno: {motivo}");
    let mut r = Response::new(Body::from("Internal Server Error"));
    *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
    r
}

/// O 500 do Next quando a rota lança fora de um `try` (falha do Prisma): corpo vazio, sem
/// `content-type` (o `vary` do Next fica).
fn erro500_vazio(motivo: &str) -> Response {
    eprintln!("tarefas-api: erro interno: {motivo}");
    let mut r = Response::new(Body::empty());
    *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
    r.headers_mut().insert(header::VARY, header::HeaderValue::from_static(VARY_NEXT));
    r
}

/// Entrada única chamada pela cola de `rust/app`: `rota` é a rota como foi
/// ligada (`GET /api/jobruns`), `params` os parâmetros do caminho.
pub async fn responder(rota: &str, params: HashMap<String, String>, req: Request) -> Response {
    if let Some(barrado) = escrita::portao(req.method().as_str(), req.headers()) {
        return barrado;
    }
    let pool = match pool().await {
        Ok(p) => p,
        Err(e) => return erro_interno(&e),
    };
    match rota {
        "POST /api/abrir-claude" => abrir_claude::post(pool, req).await,
        "POST /api/abrir-pasta" => abrir_pasta::post(pool, req).await,
        "GET /api/agora" => agora::get(pool).await,
        "POST /api/agora/comecar" => agora::comecar(pool, req).await,
        "POST /api/agora/parar" => agora::parar(pool, req).await,
        "GET /api/decidir" => decidir::get(pool, req.uri().query()).await,
        "POST /api/decidir" => decidir::manter(pool, req).await,
        "GET /api/ficha/{id}" => ficha::get(pool, params.get("id").map_or("", String::as_str)).await,
        "GET /api/semana" => semana::get(pool, req.uri().query()).await,
        "POST /api/lote-dia" => lote_dia::post(pool, req).await,
        "GET /api/config" => config::get(),
        "GET /api/email-digest" => email_digest::get(pool).await,
        "PATCH /api/email-digest/{id}" => {
            email_digest::patch(pool, params.get("id").map_or("", String::as_str), req).await
        }
        "GET /api/goals" => goals::get(pool).await,
        "POST /api/goals" => goals::post(pool, req).await,
        "PATCH /api/goals/{id}" => goals::patch(pool, params.get("id").map_or("", String::as_str), req).await,
        "POST /api/tasks" => tasks_post::post(pool, req).await,
        "PATCH /api/tasks/{id}" => tasks_patch::patch(pool, params.get("id").map_or("", String::as_str), req).await,
        "PATCH /api/suggestions/{id}" => {
            suggestions_patch::patch(pool, params.get("id").map_or("", String::as_str), req).await
        }
        "GET /api/jobruns" => jobruns::get(pool).await,
        "GET /api/metricas" => metricas::get(pool).await,
        "GET /api/objetivos/{raizId}" => {
            objetivos::get(pool, params.get("raizId").map_or("", String::as_str)).await
        }
        "GET /api/orquestrador" => orquestrador::get(pool, req.uri().query()).await,
        "GET /api/orquestrador/rodadas" => orquestrador::get_rodadas(pool).await,
        "GET /api/orquestrador/acoes" => orquestrador::get_acoes(pool, req.uri().query()).await,
        "POST /api/orquestrador/acoes" => orquestrador::post_acao(pool, req).await,
        "POST /api/orquestrador/acoes/{id}/lida" => {
            orquestrador::post_acao_lida(pool, params.get("id").map_or("", String::as_str), req).await
        }
        "POST /api/orquestrador/evento" => orquestrador::post_evento(pool, req).await,
        "POST /api/orquestrador/itens" => orquestrador::post_itens(pool, req).await,
        "POST /api/orquestrador/rodada" => orquestrador::post_rodada(pool, req).await,
        "GET /api/perfil-tdah" => perfil_tdah::get(pool).await,
        "PATCH /api/perfil-tdah" => perfil_tdah::patch(pool, req).await,
        "GET /api/sessoes" => sessoes::get(pool, req.uri().query()).await,
        "GET /api/feed.ics" => feed_ics::get(pool).await,
        "GET /api/settings/ics" => ics::get(pool).await,
        "PUT /api/settings/ics" => ics::put(pool, req).await,
        "GET /api/settings/metas" => metas::get(pool).await,
        "PATCH /api/settings/metas" => metas::patch(pool, req).await,
        "GET /api/suggestions" => suggestions::get(pool, req.uri().query()).await,
        "GET /api/tasks" => tasks_get::get(pool, req.uri().query()).await,
        "GET /api/tasks/{id}/eventos" => eventos::get(pool, params.get("id").map_or("", String::as_str)).await,
        "GET /api/worklog" => worklog::get(pool).await,
        "PATCH /api/foco/{id}" => foco::patch(pool, params.get("id").map_or("", String::as_str), req).await,
        "GET /api/capturas" => capturas::get(pool).await,
        "POST /api/capturas" => capturas::post(pool, req).await,
        "PATCH /api/capturas/{id}" => capturas::patch(pool, params.get("id").map_or("", String::as_str), req).await,
        "GET /api/dia" => dia::get(pool).await,
        "POST /api/dia/comecar" => dia::comecar(pool, req).await,
        "POST /api/dia/fechar" => dia::fechar(pool, req).await,
        "GET /api/pastas" => pastas::get(pool).await,
        "GET /api/pastas/tarefa/{id}" => pastas::da_tarefa(pool, params.get("id").map_or("", String::as_str)).await,
        "GET /api/settings/dia" => preferencias::get(pool).await,
        "PATCH /api/settings/dia" => preferencias::patch(pool, req).await,
        "GET /api/estimativas" => estimativas::get(pool).await,
        "POST /api/email-digest/lote" => email_digest::lote(pool, req).await,
        outra => erro_interno(&format!("rota ligada sem handler: {outra}")),
    }
}
#[cfg(test)]
mod testes_agora;
#[cfg(test)]
mod testes_base;
#[cfg(test)]
mod testes_capturas;
#[cfg(test)]
mod testes_dia;
#[cfg(test)]
mod testes_dividas;
#[cfg(test)]
mod testes_estimativas;
#[cfg(test)]
mod testes_ficha;
#[cfg(test)]
mod testes_foco;
#[cfg(test)]
mod testes_goals_patch;
#[cfg(test)]
mod testes_orquestrador;
#[cfg(test)]
mod testes_orquestrador_ao_vivo;
#[cfg(test)]
mod testes_orquestrador_acoes;
#[cfg(test)]
mod testes_pastas;
#[cfg(test)]
mod testes_decidir;
#[cfg(test)]
mod testes_semana;
