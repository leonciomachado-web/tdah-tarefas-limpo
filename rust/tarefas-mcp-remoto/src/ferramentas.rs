//! As 3 ferramentas de leitura de `mcp-remoto/servidor.ts`.
//!
//! Divergência aceita: erro de validação de argumento volta como `isError` com texto curto
//! (o SDK do TS devolvia JSON-RPC -32602). O conteúdo das respostas de sucesso é o mesmo.

use std::collections::HashMap;

use serde_json::{Value, json};
use sqlx::SqlitePool;
use tarefas_dados::remoto::{self, Filtro};
use tarefas_dados::{goals, tempo::Ms};

use crate::config::{
    CORTE_DESCRICAO_LISTA, CORTE_DESCRICAO_VER, LIMITE_LINHAS, LIMITE_MAXIMO, LIMITE_PADRAO, STATUSES,
    TETO_CARACTERES, WORKSPACES,
};
use crate::paginacao::{Chave, Paginacao, listar_com_teto, paginar};
use crate::projecao::projetar_tarefa;

pub const MSG_CURSOR: &str = "Cursor inválido. Peça a primeira página de novo, sem cursor.";
pub const MSG_WORKSPACE: &str = "Workspace não disponível neste conector.";
pub const MSG_NAO_ENCONTRADA: &str = "Tarefa não encontrada.";
pub const MSG_INTERNO: &str = "Erro interno ao consultar as tarefas.";

pub const NOME_SERVIDOR: &str = "tarefas-remoto";
pub const VERSAO_SERVIDOR: &str = "0.1.0";

#[derive(Clone)]
pub struct Contexto {
    pub pool: SqlitePool,
    pub permitidos: Vec<String>,
}

/// `Ok(texto)` = resposta normal. `Err(texto)` = `isError: true`.
pub type Saida = Result<String, String>;

/// JSON Schema das 3 ferramentas, escrito à mão. As descrições são as do TS.
pub fn lista_de_ferramentas() -> Value {
    let workspaces: Vec<&str> = WORKSPACES.to_vec();
    let statuses: Vec<&str> = STATUSES.to_vec();
    json!([
        {
            "name": "listar_tarefas",
            "description": format!("Lista tarefas do usuário (somente leitura), em páginas. Sem `status`, devolve só tarefas NÃO concluídas; para ver concluídas peça status=done. Filtros opcionais: workspace, status, dueBefore (YYYY-MM-DD, filtra a data PLANEJADA plannedFor, não o prazo). Ordem: não concluídas primeiro; dentro delas, data planejada mais cedo primeiro (sem data por último), depois prazo. Cada página traz até `limite` tarefas (padrão {LIMITE_PADRAO}, máximo {LIMITE_MAXIMO}) e no máximo 60.000 caracteres. `total` conta todas as tarefas do filtro. Se `truncado` vier true, peça a próxima página repetindo os mesmos filtros e passando `cursor` = `proximoCursor`. A descrição vem cortada em 500 caracteres (`descriptionTruncada`); use ver_tarefa para ler mais."),
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspace": {"type": "string", "enum": workspaces, "description": "Workspace."},
                    "status": {"type": "string", "enum": statuses, "description": "Status."},
                    "dueBefore": {"type": "string", "pattern": "^\\d{4}-\\d{2}-\\d{2}$", "description": "use o formato YYYY-MM-DD"},
                    "limite": {"type": "integer", "minimum": 1, "maximum": LIMITE_MAXIMO, "description": "Tarefas por página."},
                    "cursor": {"type": "string", "minLength": 1, "maxLength": 400, "description": "Valor de proximoCursor da página anterior."}
                },
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}
        },
        {
            "name": "listar_objetivos",
            "description": "Lista os objetivos (Goals) do usuário em lista plana, em pré-ordem da árvore (somente leitura). Cada item traz id, title, status, parentGoalId e o progresso (totalTasks, tasksConcluidas, somando os subobjetivos). Não traz as tarefas de cada objetivo (use listar_tarefas) nem descrição. Máximo 50 itens.",
            "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false},
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}
        },
        {
            "name": "ver_tarefa",
            "description": "Mostra uma tarefa do usuário pelo id (somente leitura), com os mesmos campos de listar_tarefas. A descrição vem cortada em 4.000 caracteres (`descriptionTruncada`).",
            "inputSchema": {
                "type": "object",
                "properties": {"id": {"type": "string", "minLength": 1, "maxLength": 64, "description": "Id da tarefa."}},
                "required": ["id"],
                "additionalProperties": false
            },
            "annotations": {"readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}
        }
    ])
}

fn texto_opcional<'a>(args: &'a Value, campo: &str) -> Result<Option<&'a str>, String> {
    match args.get(campo) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(format!("Parâmetro {campo} inválido.")),
    }
}

fn data_ok(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b.iter().enumerate().all(|(i, c)| if i == 4 || i == 7 { *c == b'-' } else { c.is_ascii_digit() })
}

pub async fn executar(ctx: &Contexto, nome: &str, args: &Value) -> Saida {
    let inicio = std::time::Instant::now();
    let (saida, linhas) = match nome {
        "listar_tarefas" => listar_tarefas(ctx, args).await,
        "listar_objetivos" => listar_objetivos(ctx).await,
        "ver_tarefa" => ver_tarefa(ctx, args).await,
        _ => return Err(format!("Ferramenta desconhecida: {nome}")),
    };
    // Só horário, ferramenta, linhas e duração. Nunca conteúdo de tarefa.
    println!("{} ferramenta={nome} linhas={linhas} ms={}", chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true), inicio.elapsed().as_millis());
    saida
}

fn interno(e: impl std::fmt::Display) -> String {
    eprintln!("erro ferramenta: {e}");
    MSG_INTERNO.to_string()
}

async fn listar_tarefas(ctx: &Contexto, args: &Value) -> (Saida, usize) {
    match listar_tarefas_i(ctx, args).await {
        Ok((s, n)) => (Ok(s), n),
        Err(e) => (Err(e), 0),
    }
}

async fn listar_tarefas_i(ctx: &Contexto, args: &Value) -> Result<(String, usize), String> {
    let workspace = texto_opcional(args, "workspace")?;
    let status = texto_opcional(args, "status")?;
    let due_before = texto_opcional(args, "dueBefore")?;
    let cursor = texto_opcional(args, "cursor")?;
    if let Some(w) = workspace {
        if !WORKSPACES.contains(&w) {
            return Err("Parâmetro workspace inválido.".into());
        }
    }
    if let Some(s) = status {
        if !STATUSES.contains(&s) {
            return Err("Parâmetro status inválido.".into());
        }
    }
    if due_before.is_some_and(|d| !data_ok(d)) {
        return Err("Parâmetro dueBefore inválido (use AAAA-MM-DD).".into());
    }
    if cursor.is_some_and(|c| c.is_empty() || c.encode_utf16().count() > 400) {
        return Err("Parâmetro cursor inválido.".into());
    }
    let limite = match args.get("limite") {
        None | Some(Value::Null) => LIMITE_PADRAO,
        Some(v) => v
            .as_f64()
            .filter(|n| n.fract() == 0.0 && *n >= 1.0 && *n <= LIMITE_MAXIMO as f64)
            .map(|n| n as usize)
            .ok_or("Parâmetro limite inválido (inteiro de 1 a 200).")?,
    };
    if workspace.is_some_and(|w| !ctx.permitidos.iter().any(|p| p == w)) {
        return Err(MSG_WORKSPACE.into());
    }

    let filtro = Filtro { workspace, status, due_before };
    let leves = remoto::tarefas_leves(&ctx.pool, &filtro, &ctx.permitidos).await.map_err(interno)?;
    let total = leves.len();
    let chave = |t: &remoto::TarefaLeve| Chave {
        id: t.id.clone(),
        concluida: t.status == "done",
        planned_for: t.planned_for.clone(),
        deadline: t.deadline.clone(),
        order: t.order as f64,
        criada_ms: t.created_at.0 as f64,
    };
    let pagina = paginar(leves, chave, Some(limite as f64), cursor).map_err(|_| MSG_CURSOR.to_string())?;

    let ids: Vec<String> = pagina.itens.iter().map(|t| t.id.clone()).collect();
    let mut brutas: HashMap<String, remoto::TarefaBruta> = remoto::tarefas_por_ids(&ctx.pool, &ids)
        .await
        .map_err(interno)?
        .into_iter()
        .map(|t| (t.id.clone(), t))
        .collect();
    // Mantém a ordem da página; uma tarefa apagada entre as duas consultas some.
    let itens: Vec<Value> =
        ids.iter().filter_map(|id| brutas.remove(id)).map(|t| projetar_tarefa(&t, CORTE_DESCRICAO_LISTA)).collect();
    let _ = LIMITE_LINHAS;
    let p = Paginacao { cursores: &pagina.cursores, restantes: pagina.restantes };
    let json = listar_com_teto(&itens, total, "tarefas", limite, TETO_CARACTERES, Some(&p));
    let retornadas = serde_json::from_str::<Value>(&json)
        .ok()
        .and_then(|v| v.get("retornadas").and_then(Value::as_u64))
        .unwrap_or(0) as usize;
    Ok((json, retornadas))
}

async fn ver_tarefa(ctx: &Contexto, args: &Value) -> (Saida, usize) {
    let id = match args.get("id") {
        Some(Value::String(s)) if (1..=64).contains(&s.encode_utf16().count()) => s.as_str(),
        _ => return (Err("Parâmetro id inválido (texto de 1 a 64 caracteres).".into()), 0),
    };
    match remoto::ver_tarefa(&ctx.pool, id, &ctx.permitidos).await {
        Err(e) => (Err(interno(e)), 0),
        // Mesma mensagem para inexistente e para workspace vetado.
        Ok(None) => (Err(MSG_NAO_ENCONTRADA.into()), 0),
        Ok(Some(t)) => (Ok(projetar_tarefa(&t, CORTE_DESCRICAO_VER).to_string()), 1),
    }
}

struct No {
    id: String,
    titulo: String,
    status: String,
    pai: Option<String>,
    tarefas: i64,
    concluidas: i64,
}

async fn listar_objetivos(ctx: &Contexto) -> (Saida, usize) {
    let r: Result<(String, usize), String> = async {
        let metas = goals::listar(&ctx.pool).await.map_err(interno)?;
        let tasks = remoto::tasks_de_objetivos(&ctx.pool, &ctx.permitidos).await.map_err(interno)?;
        let _ = Ms(0);
        let mut diretos: HashMap<&str, (i64, i64)> = HashMap::new();
        for t in &tasks {
            if let Some(g) = t.goal_id.as_deref() {
                let e = diretos.entry(g).or_default();
                e.0 += 1;
                if t.status == "done" {
                    e.1 += 1;
                }
            }
        }
        let nos: Vec<No> = metas
            .iter()
            .map(|g| {
                let (n, c) = diretos.get(g.id.as_str()).copied().unwrap_or_default();
                No {
                    id: g.id.clone(),
                    titulo: g.title.clone(),
                    status: g.status.clone(),
                    pai: g.parent_goal_id.clone(),
                    tarefas: n + g.concluidas_arquivadas,
                    concluidas: c + g.concluidas_arquivadas,
                }
            })
            .collect();
        let mut filhos: HashMap<Option<&str>, Vec<usize>> = HashMap::new();
        for (i, n) in nos.iter().enumerate() {
            filhos.entry(n.pai.as_deref()).or_default().push(i);
        }
        // Pré-ordem a partir das raízes (pai nulo). Órfãos (pai inexistente) somem, como no TS.
        let mut saida: Vec<(usize, i64, i64)> = vec![];
        fn visitar(i: usize, nos: &[No], filhos: &HashMap<Option<&str>, Vec<usize>>, saida: &mut Vec<(usize, i64, i64)>) -> (i64, i64) {
            let pos = saida.len();
            saida.push((i, 0, 0));
            let (mut t, mut c) = (nos[i].tarefas, nos[i].concluidas);
            if let Some(fs) = filhos.get(&Some(nos[i].id.as_str())) {
                for f in fs {
                    let (ft, fc) = visitar(*f, nos, filhos, saida);
                    t += ft;
                    c += fc;
                }
            }
            saida[pos] = (i, t, c);
            (t, c)
        }
        for r in filhos.get(&None).cloned().unwrap_or_default() {
            visitar(r, &nos, &filhos, &mut saida);
        }
        let itens: Vec<Value> = saida
            .iter()
            .map(|(i, t, c)| {
                let n = &nos[*i];
                json!({
                    "id": n.id, "title": n.titulo, "status": n.status, "parentGoalId": n.pai,
                    "totalTasks": t, "tasksConcluidas": c
                })
            })
            .collect();
        let n = itens.len();
        let json = listar_com_teto(&itens, n, "objetivos", LIMITE_LINHAS, TETO_CARACTERES, None);
        let ret = serde_json::from_str::<Value>(&json)
            .ok()
            .and_then(|v| v.get("retornadas").and_then(Value::as_u64))
            .unwrap_or(0) as usize;
        Ok((json, ret))
    }
    .await;
    match r {
        Ok((s, n)) => (Ok(s), n),
        Err(e) => (Err(e), 0),
    }
}
