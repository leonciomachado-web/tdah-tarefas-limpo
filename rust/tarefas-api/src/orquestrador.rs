//! Quadro do orquestrador: `/api/orquestrador*`.
//!
//! Rota nova, sem contraparte no Node (a UI é export estático do Next: não há rota de API do Next
//! em produção). Ideias de forma tiradas de estudos de dois quadros de código aberto (só o formato
//! dos dados; nenhum código copiado).
//!
//! - `POST /api/orquestrador/rodada`: cria ou atualiza a rodada por (`sessionId`, `dia`).
//! - `POST /api/orquestrador/itens`: upsert por `chave`; campo ausente não apaga o antigo.
//! - `POST /api/orquestrador/evento`: acrescenta uma linha do tempo.
//! - `GET /api/orquestrador?rodada=<id>`: o quadro (puro: nenhuma escrita).
//! - `GET /api/orquestrador/rodadas`: as 15 últimas, para o seletor.
//!
//! Fatia 3 (respostas do usuário):
//! - `POST /api/orquestrador/acoes`: grava `ok`, `nao`, `vetar` ou `nota` (uma linha, até 500).
//! - `GET /api/orquestrador/acoes?rodada=<id>&pendentes=1`: as respostas, sem marcar nada.
//! - `POST /api/orquestrador/acoes/{id}/lida`: a primeira leitura ganha; depois, 409.
//!
//! O portão de origem barra página de fora, não um processo local (um subagente tem shell). Por
//! isso o `ok` do quadro **não** autoriza envio para fora (e-mail, protocolo, publicação, push,
//! deploy): a orquestradora pede a confirmação na janela dela. O quadro nunca executa envio.
//!
//! Fatia 2: numa rodada não fechada, o GET junta ao quadro o que os arquivos do Claude Code mostram
//! dos subagentes (`orquestrador_ao_vivo`), sem escrever nada.
//!
//! Os POST passam pelo portão de origem de `escrita::portao` (chamado em `responder`). Cada núcleo
//! (`gravar_*`, `ler_quadro`) recebe o pool e o corpo já lido, para o teste não precisar de HTTP.
//! Todo texto passa pela limpeza de controle e bidi do app (`sanitizar`); caminhos seguem a regra
//! de `sourcePath`. `coluna`, `grupo` e `fase` fora da lista dão 400.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::orquestrador::{
    self, Acao, AcaoComItem, AcaoEntrada, Evento, Item, ItemComTarefa, ItemEntrada, Rodada, RodadaEntrada,
};
use tarefas_dados::{Erro, SqlitePool};

use crate::escrita::{erro400, ler_json_v8};
use crate::orquestrador_ao_vivo::{self as ao_vivo, Aprovacao, Atividade, Fontes};
use crate::sanitizar::{limpar_linha, limpar_texto, validar_source_path};
use crate::{erro_interno, json};

pub(crate) const FASES: [&str; 4] = ["triagem", "executando", "conduzindo", "fechada"];
pub(crate) const GRUPOS: [&str; 5] = ["1", "2", "3", "no_dia", "fora"];
/// Na ordem da tela.
pub(crate) const COLUNAS: [&str; 9] =
    ["triagem", "fila", "rodando", "verificando", "pacote", "so_dono", "aguardando", "bloqueado", "feito"];

const MAX_ITENS_POR_LOTE: usize = 500;
const MAX_TITULO: usize = 200;
const MAX_PASSO: usize = 200;
const MAX_TEXTO_LONGO: usize = 2000;
const MAX_EVENTO: usize = 300;
const EVENTOS_NO_QUADRO: i64 = 60;
const RODADAS_NO_SELETOR: i64 = 15;
pub(crate) const TIPOS_DE_ACAO: [&str; 4] = ["ok", "nao", "vetar", "nota"];
const MAX_NOTA: usize = 500;
/// O corpo de uma resposta cabe com folga: `acao` e `decisao` vistas têm até 2.000 caracteres.
const LIMITE_CORPO_ACAO: usize = 32 * 1024;

/// Falha de núcleo: o status e a mensagem do `{ error }`.
pub(crate) type Falha = (StatusCode, String);

fn f400<T>(msg: impl Into<String>) -> Result<T, Falha> {
    Err((StatusCode::BAD_REQUEST, msg.into()))
}

fn de_dados(e: Erro) -> Falha {
    match e {
        Erro::NaoEncontrado(m) => (StatusCode::NOT_FOUND, format!("registro não encontrado: {m}")),
        Erro::Recusa(m) => (StatusCode::CONFLICT, m),
        outro => (StatusCode::INTERNAL_SERVER_ERROR, outro.to_string()),
    }
}

// --- Leitura de campos do corpo --------------------------------------------------------------

fn objeto<'a>(v: &'a Value, onde: &str) -> Result<&'a Map<String, Value>, Falha> {
    match v {
        Value::Object(m) => Ok(m),
        _ => f400(format!("{onde} deve ser um objeto JSON")),
    }
}

/// Texto opcional de uma linha: ausente ou `null` = `None`; tipo errado ou acima do limite = 400.
fn linha(m: &Map<String, Value>, campo: &str, max: usize, onde: &str) -> Result<Option<String>, Falha> {
    match m.get(campo) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = limpar_linha(s);
            if t.chars().count() > max {
                return f400(format!("{onde}{campo} longo demais (máximo {max} caracteres)"));
            }
            Ok(Some(t))
        }
        Some(_) => f400(format!("{onde}{campo} deve ser texto")),
    }
}

/// Texto opcional de várias linhas (`acao`, `decisao`).
fn texto(m: &Map<String, Value>, campo: &str, max: usize, onde: &str) -> Result<Option<String>, Falha> {
    match m.get(campo) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let t = limpar_texto(s);
            if t.chars().count() > max {
                return f400(format!("{onde}{campo} longo demais (máximo {max} caracteres)"));
            }
            Ok(Some(t))
        }
        Some(_) => f400(format!("{onde}{campo} deve ser texto")),
    }
}

fn caminho(m: &Map<String, Value>, campo: &str, onde: &str) -> Result<Option<String>, Falha> {
    match m.get(campo) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Some(String::new())),
        Some(Value::String(s)) => validar_source_path(s)
            .map(Some)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{onde}{campo}: {e}"))),
        Some(_) => f400(format!("{onde}{campo} deve ser texto")),
    }
}

fn inteiro(m: &Map<String, Value>, campo: &str, max: i64, onde: &str) -> Result<Option<i64>, Falha> {
    match m.get(campo) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) if (0..=max).contains(&i) => Ok(Some(i)),
            _ => f400(format!("{onde}{campo} deve ser um inteiro de 0 a {max}")),
        },
        Some(_) => f400(format!("{onde}{campo} deve ser um número inteiro")),
    }
}

/// Valor de lista fechada. Aceita número onde a lista tem dígitos (`grupo: 1`).
fn da_lista(m: &Map<String, Value>, campo: &str, lista: &[&str], onde: &str) -> Result<Option<String>, Falha> {
    let bruto = match m.get(campo) {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(_) => return f400(format!("{onde}{campo} deve ser texto")),
    };
    if lista.contains(&bruto.as_str()) {
        Ok(Some(bruto))
    } else {
        f400(format!("{onde}{campo} inválido: \"{}\". Use um de: {}", limpar_linha(&bruto), lista.join(", ")))
    }
}

fn obrigatorio_linha(m: &Map<String, Value>, campo: &str, max: usize, onde: &str) -> Result<String, Falha> {
    match linha(m, campo, max, onde)? {
        Some(s) if !s.is_empty() => Ok(s),
        _ => f400(format!("{onde}{campo} é obrigatório")),
    }
}

/// `AAAA-MM-DD` de um dia que existe.
fn dia_valido(s: &str) -> bool {
    s.len() == 10 && chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

fn hora_valida(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && b[..2].iter().chain(&b[3..]).all(u8::is_ascii_digit)
        && s[..2].parse::<u8>().is_ok_and(|h| h < 24)
        && s[3..].parse::<u8>().is_ok_and(|mi| mi < 60)
}

// --- Núcleos de escrita -----------------------------------------------------------------------

/// `POST /rodada`: cria ou atualiza a rodada por (`sessionId`, `dia`).
pub(crate) async fn gravar_rodada(pool: &SqlitePool, corpo: &Value) -> Result<Rodada, Falha> {
    let m = objeto(corpo, "corpo")?;
    let session_id = obrigatorio_linha(m, "sessionId", 200, "")?;
    let dia = obrigatorio_linha(m, "dia", 10, "")?;
    if !dia_valido(&dia) {
        return f400("dia inválido: use AAAA-MM-DD");
    }
    let entrada = RodadaEntrada {
        session_id,
        dia,
        versao_prompt: linha(m, "versaoPrompt", 100, "")?,
        fase: da_lista(m, "fase", &FASES, "")?,
        onda_atual: inteiro(m, "ondaAtual", 1000, "")?,
        relatorio_path: caminho(m, "relatorioPath", "")?,
    };
    orquestrador::upsert_rodada(pool, entrada).await.map_err(de_dados)
}

fn ler_item(v: &Value, i: usize) -> Result<ItemEntrada, Falha> {
    let onde = format!("itens[{i}].");
    let m = objeto(v, &format!("itens[{i}]"))?;
    let chave = obrigatorio_linha(m, "chave", 200, &onde)?;
    let hora = linha(m, "horaMarcada", 5, &onde)?;
    if hora.as_deref().is_some_and(|h| !h.is_empty() && !hora_valida(h)) {
        return f400(format!("{onde}horaMarcada inválida: use HH:MM"));
    }
    Ok(ItemEntrada {
        chave,
        task_id: linha(m, "taskId", 100, &onde)?,
        titulo: linha(m, "titulo", MAX_TITULO, &onde)?,
        grupo: da_lista(m, "grupo", &GRUPOS, &onde)?,
        coluna: da_lista(m, "coluna", &COLUNAS, &onde)?,
        onda: inteiro(m, "onda", 1000, &onde)?,
        agente: linha(m, "agente", 300, &onde)?,
        agente_id: linha(m, "agenteId", 100, &onde)?,
        modelo: linha(m, "modelo", 100, &onde)?,
        passo: linha(m, "passo", MAX_PASSO, &onde)?,
        arquivo: caminho(m, "arquivo", &onde)?,
        acao: texto(m, "acao", MAX_TEXTO_LONGO, &onde)?,
        decisao: texto(m, "decisao", MAX_TEXTO_LONGO, &onde)?,
        hora_marcada: hora,
    })
}

/// `POST /itens`: `{ rodadaId, itens: [...] }`. O lote inteiro é validado antes de gravar qualquer
/// linha: um item inválido dá 400 e nada entra.
pub(crate) async fn gravar_itens(pool: &SqlitePool, corpo: &Value) -> Result<Vec<Item>, Falha> {
    let m = objeto(corpo, "corpo")?;
    let rodada_id = obrigatorio_linha(m, "rodadaId", 100, "")?;
    let lista = match m.get("itens") {
        Some(Value::Array(a)) => a,
        _ => return f400("itens deve ser uma lista"),
    };
    if lista.len() > MAX_ITENS_POR_LOTE {
        return f400(format!("itens acima do limite por lote ({MAX_ITENS_POR_LOTE})"));
    }
    let entradas = lista.iter().enumerate().map(|(i, v)| ler_item(v, i)).collect::<Result<Vec<_>, _>>()?;
    orquestrador::upsert_itens(pool, &rodada_id, entradas).await.map_err(de_dados)
}

/// `POST /evento`: `{ rodadaId, chave?, tipo, texto }`.
pub(crate) async fn gravar_evento(pool: &SqlitePool, corpo: &Value) -> Result<Evento, Falha> {
    let m = objeto(corpo, "corpo")?;
    let rodada_id = obrigatorio_linha(m, "rodadaId", 100, "")?;
    let chave = linha(m, "chave", 200, "")?;
    let tipo = obrigatorio_linha(m, "tipo", 40, "")?;
    let texto = obrigatorio_linha(m, "texto", MAX_EVENTO, "")?;
    orquestrador::registrar_evento(pool, &rodada_id, chave.as_deref(), &tipo, &texto).await.map_err(de_dados)
}

/// `POST /acoes`: `{ rodadaId, itemId?, tipo, texto?, acaoVista?, arquivoVisto?, decisaoVista? }`.
pub(crate) async fn gravar_acao(pool: &SqlitePool, corpo: &Value) -> Result<Acao, Falha> {
    let m = objeto(corpo, "corpo")?;
    let tipo = da_lista(m, "tipo", &TIPOS_DE_ACAO, "")?;
    let Some(tipo) = tipo else { return f400("tipo é obrigatório") };
    let nota = linha(m, "texto", MAX_NOTA, "")?.filter(|t| !t.is_empty());
    if tipo == "nota" && nota.is_none() {
        return f400("texto é obrigatório na nota");
    }
    let vista = |campo: &str| Ok::<_, Falha>(texto(m, campo, MAX_TEXTO_LONGO, "")?.filter(|t| !t.is_empty()));
    let entrada = AcaoEntrada {
        rodada_id: obrigatorio_linha(m, "rodadaId", 100, "")?,
        item_id: linha(m, "itemId", 100, "")?.filter(|i| !i.is_empty()),
        tipo,
        texto: nota,
        acao_vista: vista("acaoVista")?,
        arquivo_visto: caminho(m, "arquivoVisto", "")?.filter(|a| !a.is_empty()),
        decisao_vista: vista("decisaoVista")?,
    };
    orquestrador::criar_acao(pool, entrada).await.map_err(de_dados)
}

/// `POST /acoes/{id}/lida`: `{ resultado? }`.
pub(crate) async fn ler_acao(pool: &SqlitePool, id: &str, corpo: &Value) -> Result<Acao, Falha> {
    let m = objeto(corpo, "corpo")?;
    let resultado = linha(m, "resultado", MAX_PASSO, "")?.filter(|t| !t.is_empty());
    orquestrador::marcar_lida(pool, id, resultado.as_deref()).await.map_err(de_dados)
}

// --- Núcleos de leitura (nenhuma escrita) -----------------------------------------------------

/// `GET /acoes?rodada=<id>[&pendentes=1]`.
pub(crate) async fn listar_acoes(pool: &SqlitePool, query: Option<&str>) -> Result<Vec<AcaoComItem>, Falha> {
    let (mut rodada, mut pendentes) = (String::new(), false);
    for (k, v) in form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match k.as_ref() {
            "rodada" => rodada = v.into_owned(),
            "pendentes" => pendentes = v == "1",
            _ => {}
        }
    }
    if rodada.is_empty() {
        return f400("rodada é obrigatória");
    }
    if orquestrador::rodada_por_id(pool, &rodada).await.map_err(de_dados)?.is_none() {
        return Err((StatusCode::NOT_FOUND, "rodada não existe".to_string()));
    }
    orquestrador::acoes_da_rodada(pool, &rodada, pendentes).await.map_err(de_dados)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Quadro {
    rodada: Option<Rodada>,
    itens: Vec<ItemQuadro>,
    contagem: Map<String, Value>,
    eventos_recentes: Vec<Evento>,
    acoes_pendentes: Vec<Acao>,
    subagentes_sem_card: Vec<Atividade>,
    aguardando_aprovacao: Option<Aprovacao>,
}

/// O item com a junção de `Task` e, em `rodando`, o subagente que cuida dele.
#[derive(Serialize)]
struct ItemQuadro {
    #[serde(flatten)]
    base: ItemComTarefa,
    #[serde(skip_serializing_if = "Option::is_none")]
    atividade: Option<Atividade>,
}

/// `GET /api/orquestrador`: com `rodada`, essa (404 se não existe); sem, a mais recente não
/// fechada, senão a última; sem nenhuma, um quadro vazio com `rodada: null`.
pub(crate) async fn ler_quadro(pool: &SqlitePool, rodada: Option<&str>) -> Result<Quadro, Falha> {
    let achada = match rodada.filter(|r| !r.is_empty()) {
        Some(id) => match orquestrador::rodada_por_id(pool, id).await.map_err(de_dados)? {
            Some(r) => Some(r),
            None => return Err((StatusCode::NOT_FOUND, format!("rodada {id} não existe"))),
        },
        None => orquestrador::rodada_mais_recente(pool).await.map_err(de_dados)?,
    };
    let mut contagem = Map::new();
    for c in COLUNAS {
        contagem.insert(c.to_string(), Value::from(0));
    }
    let Some(r) = achada else {
        return Ok(Quadro {
            rodada: None,
            itens: vec![],
            contagem,
            eventos_recentes: vec![],
            acoes_pendentes: vec![],
            subagentes_sem_card: vec![],
            aguardando_aprovacao: None,
        });
    };
    let itens = orquestrador::itens_com_tarefa(pool, &r.id).await.map_err(de_dados)?;
    for i in &itens {
        if let Some(n) = contagem.get_mut(&i.item.coluna) {
            *n = Value::from(n.as_i64().unwrap_or(0) + 1);
        }
    }
    let eventos_recentes = orquestrador::eventos_recentes(pool, &r.id, EVENTOS_NO_QUADRO).await.map_err(de_dados)?;
    let acoes_pendentes = orquestrador::acoes_pendentes(pool, &r.id).await.map_err(de_dados)?;
    let itens = itens.into_iter().map(|base| ItemQuadro { base, atividade: None }).collect();
    Ok(Quadro {
        rodada: Some(r),
        itens,
        contagem,
        eventos_recentes,
        acoes_pendentes,
        subagentes_sem_card: vec![],
        aguardando_aprovacao: None,
    })
}

/// Liga os subagentes da sessão aos itens: pelo `agenteId` emitido; sem ele, pela descrição igual
/// ao campo `agente`. Só item `rodando` recebe `atividade` (o mais recente que casa). O que não casa
/// com item nenhum vai para `subagentesSemCard`. Rodada fechada fica como está.
pub(crate) fn enriquecer(quadro: &mut Quadro, fontes: &Fontes, agora_ms: f64) {
    let Some(r) = quadro.rodada.as_ref().filter(|r| r.fase != "fechada") else {
        return;
    };
    let subagentes = ao_vivo::ler_subagentes(fontes, &r.session_id, agora_ms);
    quadro.aguardando_aprovacao = ao_vivo::aguardando_aprovacao(fontes, &r.session_id, &subagentes, agora_ms);
    for a in subagentes {
        let mut com_card = false;
        for i in &mut quadro.itens {
            let item = &i.base.item;
            let casa = match item.agente_id.as_deref().filter(|id| !id.is_empty()) {
                Some(id) => id == a.agente_id,
                None => item.agente.as_deref().is_some_and(|n| !n.is_empty() && a.descricao.as_deref() == Some(n)),
            };
            if casa {
                com_card = true;
                if item.coluna == "rodando" && i.atividade.is_none() {
                    i.atividade = Some(a.clone());
                }
            }
        }
        if !com_card {
            quadro.subagentes_sem_card.push(a);
        }
    }
}

#[derive(Serialize)]
struct CorpoRodadas {
    rodadas: Vec<Rodada>,
}

pub(crate) async fn listar_rodadas(pool: &SqlitePool) -> Result<Vec<Rodada>, Falha> {
    orquestrador::rodadas_recentes(pool, RODADAS_NO_SELETOR).await.map_err(de_dados)
}

// --- Handlers axum ----------------------------------------------------------------------------

fn resposta_falha((status, msg): Falha) -> Response {
    if status == StatusCode::INTERNAL_SERVER_ERROR {
        return erro_interno(&msg);
    }
    if status == StatusCode::BAD_REQUEST {
        return erro400(&msg);
    }
    #[derive(Serialize)]
    struct Corpo<'a> {
        error: &'a str,
    }
    json(status, &Corpo { error: &msg })
}

// O erro é a própria resposta 400, como nos outros núcleos: tamanho aceito.
#[allow(clippy::result_large_err)]
async fn corpo_json(req: Request) -> Result<Value, Response> {
    ler_json_v8(req).await.map_err(|m| erro400(&m))
}

pub async fn post_rodada(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match corpo_json(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    #[derive(Serialize)]
    struct Corpo {
        rodada: Rodada,
    }
    match gravar_rodada(pool, &corpo).await {
        Ok(rodada) => json(StatusCode::OK, &Corpo { rodada }),
        Err(f) => resposta_falha(f),
    }
}

pub async fn post_itens(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match corpo_json(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    #[derive(Serialize)]
    struct Corpo {
        itens: Vec<Item>,
    }
    match gravar_itens(pool, &corpo).await {
        Ok(itens) => json(StatusCode::OK, &Corpo { itens }),
        Err(f) => resposta_falha(f),
    }
}

pub async fn post_evento(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match corpo_json(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    #[derive(Serialize)]
    struct Corpo {
        evento: Evento,
    }
    match gravar_evento(pool, &corpo).await {
        Ok(evento) => json(StatusCode::OK, &Corpo { evento }),
        Err(f) => resposta_falha(f),
    }
}

pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let rodada = query.and_then(|q| {
        form_urlencoded::parse(q.as_bytes()).find(|(k, _)| k == "rodada").map(|(_, v)| v.into_owned())
    });
    match ler_quadro(pool, rodada.as_deref()).await {
        Ok(mut q) => {
            // Leitura de arquivo fora do runtime.
            let pronto = tokio::task::spawn_blocking(move || {
                let agora = chrono::Utc::now().timestamp_millis() as f64;
                enriquecer(&mut q, &ao_vivo::fontes_do_ambiente(), agora);
                q
            })
            .await;
            match pronto {
                Ok(q) => json(StatusCode::OK, &q),
                Err(e) => erro_interno(&e.to_string()),
            }
        }
        Err(f) => resposta_falha(f),
    }
}

pub async fn get_rodadas(pool: &SqlitePool) -> Response {
    match listar_rodadas(pool).await {
        Ok(rodadas) => json(StatusCode::OK, &CorpoRodadas { rodadas }),
        Err(f) => resposta_falha(f),
    }
}

/// O corpo das rotas de resposta: pequeno por desenho.
#[allow(clippy::result_large_err)]
async fn corpo_pequeno(req: Request) -> Result<Value, Response> {
    let (partes, corpo) = req.into_parts();
    let bytes = to_bytes(corpo, LIMITE_CORPO_ACAO).await.map_err(|_| erro400("corpo grande demais"))?;
    corpo_json(Request::from_parts(partes, Body::from(bytes))).await
}

#[derive(Serialize)]
struct CorpoAcao {
    acao: Acao,
}

pub async fn post_acao(pool: &SqlitePool, req: Request) -> Response {
    let corpo = match corpo_pequeno(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    match gravar_acao(pool, &corpo).await {
        Ok(acao) => json(StatusCode::OK, &CorpoAcao { acao }),
        Err(f) => resposta_falha(f),
    }
}

pub async fn post_acao_lida(pool: &SqlitePool, id: &str, req: Request) -> Response {
    let corpo = match corpo_pequeno(req).await {
        Ok(v) => v,
        Err(r) => return r,
    };
    match ler_acao(pool, id, &corpo).await {
        Ok(acao) => json(StatusCode::OK, &CorpoAcao { acao }),
        Err(f) => resposta_falha(f),
    }
}

pub async fn get_acoes(pool: &SqlitePool, query: Option<&str>) -> Response {
    #[derive(Serialize)]
    struct Corpo {
        acoes: Vec<AcaoComItem>,
    }
    match listar_acoes(pool, query).await {
        Ok(acoes) => json(StatusCode::OK, &Corpo { acoes }),
        Err(f) => resposta_falha(f),
    }
}
