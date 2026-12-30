//! As tools que escrevem: tarefas e `propose_*` (`mcp-server/tools.ts`).
//! Nenhum `propose_*` mexe em Task: só grava a sugestão pendente.

use serde::Serialize;
use serde_json::{Map, Value};
use tarefas_dados::suggestions::{self, SuggestionNova};
use tarefas_dados::texto::js_trim;
use tarefas_dados::{SqlitePool, email, tasks};

use crate::leituras::{self, data, erro, json};

/// Toda tarefa deve ter resumo (regra do usuário, 28/12/2026). Sem ele a tarefa entra assim mesmo, para o
/// radar e as rotinas não perderem nada, e a resposta pede a correção.
fn com_aviso_de_resumo(criada: String) -> String {
    match serde_json::from_str::<Value>(&criada) {
        Ok(Value::Object(mut t)) => {
            t.insert(
                "aviso".into(),
                "Tarefa sem resumo. Preencha description com update_task: uma ou duas frases sobre do que se trata e em que pé está.".into(),
            );
            Value::Object(t).to_string()
        }
        _ => criada,
    }
}

pub async fn chamar(pool: &SqlitePool, nome: &str, mut args: Map<String, Value>) -> Result<String, String> {
    match nome {
        "create_task" => {
            // A rotina revisar-goals marca o que cria (`TAREFAS_ORIGEM_AUTO=1`).
            let auto = std::env::var("TAREFAS_ORIGEM_AUTO").is_ok_and(|v| v == "1");
            let origem = if auto { "auto" } else { "mcp" };
            validar_prazo_criacao(pool, &args).await?;
            let sem_resumo = js_trim(args.get("description").and_then(Value::as_str).unwrap_or_default()).is_empty();
            let criada = tarefas_api::criar_tarefa_json(pool, &Value::Object(args), origem).await?;
            Ok(if sem_resumo { com_aviso_de_resumo(criada) } else { criada })
        }
        "update_task" => {
            let id = texto(&args, "id");
            args.shift_remove("id");
            validar_prazo_edicao(pool, &id, &args).await?;
            tarefas_api::atualizar_tarefa_json(pool, &id, &args, "mcp").await
        }
        "complete_task" => tarefas_api::concluir_tarefa_json(pool, &texto(&args, "id"), "mcp").await,
        "propose_planned_for" => propor_sobre_tarefa(pool, &args, "plannedFor", texto(&args, "plannedFor")).await,
        "propose_deadline" => propor_sobre_tarefa(pool, &args, "deadline", texto(&args, "deadline")).await,
        "propose_dependency" => propor_sobre_tarefa(pool, &args, "dependsOn", texto(&args, "dependsOnId")).await,
        "propose_parent" => propor_sobre_tarefa(pool, &args, "parent", texto(&args, "parentId")).await,
        "propose_link_goal" => propor_sobre_tarefa(pool, &args, "linkGoal", texto(&args, "goalId")).await,
        "propose_breakdown" => {
            let titulos = json(&args.get("titles"))?;
            propor_sobre_tarefa(pool, &args, "breakdown", titulos).await
        }
        "propose_plan" => {
            let lote = uuid_v4()?;
            let mut criadas = Vec::new();
            // Sem transação, como o TS: uma falha no meio deixa os anteriores.
            for item in args.get("items").and_then(Value::as_array).into_iter().flatten() {
                let item = item.as_object().ok_or("item inválido")?;
                let nova = SuggestionNova {
                    task_id: item.get("taskId").and_then(Value::as_str).map(str::to_string),
                    kind: texto(item, "kind"),
                    value: texto(item, "value"),
                    rationale: texto(item, "rationale"),
                    batch_id: Some(lote.clone()),
                };
                criadas.push(sugerir(pool, nova).await?);
            }
            json(&criadas)
        }
        // O `value` é o resto dos argumentos, na ordem do schema.
        "propose_new_task" | "propose_new_goal" => {
            let rationale = texto(&args, "rationale");
            args.shift_remove("rationale");
            let kind = if nome == "propose_new_task" { "newTask" } else { "newGoal" };
            let nova = SuggestionNova {
                task_id: None,
                kind: kind.into(),
                value: json(&args)?,
                rationale,
                batch_id: None,
            };
            json(&sugerir(pool, nova).await?)
        }
        "propose_email_digest_item" => {
            let resumo = js_trim(&texto(&args, "resumo")).to_string();
            if resumo.is_empty() {
                return Err("resumo não pode ser vazio".into());
            }
            let message_id = js_trim(&texto(&args, "messageId")).to_string();
            if message_id.is_empty() {
                return Err("messageId não pode ser vazio".into());
            }
            let item = email::ItemNovo {
                account: texto(&args, "account"),
                message_id,
                remetente: texto(&args, "remetente"),
                assunto: texto(&args, "assunto"),
                recebido_em: data(&texto(&args, "recebidoEm")).ok_or("recebidoEm inválido")?,
                classificacao: texto(&args, "classificacao"),
                resumo,
                rascunho_id: args.get("rascunhoId").and_then(Value::as_str).map(str::to_string),
            };
            json(&email::propor(pool, item).await.map_err(erro)?)
        }
        "mark_session_dirty" => crate::diario::marcar_suja(),
        "log_work" => crate::diario::log_work(pool, &args).await,
        "contexto_da_pasta" => crate::rotinas::contexto_da_pasta(pool, &tarefas_jobs::pasta::raiz(), &texto(&args, "caminho")).await,
        "registrar_parada" => crate::rotinas::registrar_parada(pool, &args).await,
        "atualizar_foco" => crate::rotinas::atualizar_foco(pool, args).await,
        "list_capturas" => crate::rotinas::list_capturas(pool, crate::rotinas::so_caixa()).await,
        "resolver_captura" => crate::rotinas::resolver_captura(pool, &args, crate::rotinas::so_caixa()).await,
        _ => leituras::chamar(pool, nome, &args).await,
    }
}

/// Trava de prazo só no MCP (decisão do usuário em 18/12/2026, tarefa 4b): a UI não muda.
/// Rejeita prazo vazio e filha com prazo depois da mãe. Tarefa vencida passa.
fn prazo_ok(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str).map(str::trim).filter(|d| !d.is_empty())
}

fn filha_depois_da_mae(filha: &str, mae: &str) -> Result<(), String> {
    if filha > mae {
        return Err(format!(
            "deadline {filha} é depois do prazo da tarefa-mãe ({mae}); ajuste o prazo da filha ou da mãe"
        ));
    }
    Ok(())
}

async fn prazo_da_mae(pool: &SqlitePool, parent_id: &str) -> Result<Option<String>, String> {
    let mae = tasks::buscar_task(pool, parent_id).await.map_err(erro)?;
    Ok(mae.and_then(|m| m.deadline).filter(|d| !d.trim().is_empty()))
}

async fn validar_prazo_criacao(pool: &SqlitePool, args: &Map<String, Value>) -> Result<(), String> {
    let recorrente = args.get("frequency").is_some_and(|f| !f.is_null());
    let deadline = prazo_ok(args.get("deadline"));
    if deadline.is_none() && !recorrente {
        return Err("deadline obrigatório (AAAA-MM-DD): toda tarefa criada pelo MCP leva prazo".into());
    }
    if let (Some(filha), Some(pai)) = (deadline, prazo_ok(args.get("parentId"))) {
        if let Some(mae) = prazo_da_mae(pool, pai).await? {
            filha_depois_da_mae(filha, &mae)?;
        }
    }
    Ok(())
}

async fn validar_prazo_edicao(pool: &SqlitePool, id: &str, args: &Map<String, Value>) -> Result<(), String> {
    if let Some(d) = args.get("deadline") {
        if prazo_ok(Some(d)).is_none() {
            return Err("deadline não pode ficar vazio: toda tarefa leva prazo".into());
        }
    }
    if !args.contains_key("deadline") && !args.contains_key("parentId") {
        return Ok(());
    }
    if args.get("status").and_then(Value::as_str) == Some("done") {
        return Ok(());
    }
    let atual = tasks::buscar_task(pool, id).await.map_err(erro)?;
    let filha = prazo_ok(args.get("deadline")).map(str::to_string).or_else(|| {
        atual.as_ref().and_then(|t| t.deadline.clone()).filter(|d| !d.trim().is_empty())
    });
    let pai = match args.get("parentId") {
        Some(v) => prazo_ok(Some(v)).map(str::to_string),
        None => atual.as_ref().and_then(|t| t.parent_id.clone()),
    };
    if let (Some(filha), Some(pai)) = (filha, pai) {
        if let Some(mae) = prazo_da_mae(pool, &pai).await? {
            filha_depois_da_mae(&filha, &mae)?;
        }
    }
    Ok(())
}

/// Um texto que o schema já garantiu.
fn texto(m: &Map<String, Value>, k: &str) -> String {
    m.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

async fn propor_sobre_tarefa(
    pool: &SqlitePool,
    args: &Map<String, Value>,
    kind: &str,
    value: String,
) -> Result<String, String> {
    let nova = SuggestionNova {
        task_id: Some(texto(args, "taskId")),
        kind: kind.into(),
        value,
        rationale: texto(args, "rationale"),
        batch_id: None,
    };
    json(&sugerir(pool, nova).await?)
}

/// `createSuggestion`: `newTask`/`newGoal` não têm `taskId`, os outros exigem;
/// `value` e `rationale` passam por `limparTexto`. O `kind` o schema já validou.
async fn sugerir(pool: &SqlitePool, mut s: SuggestionNova) -> Result<impl Serialize + use<>, String> {
    let sem_task = matches!(s.kind.as_str(), "newTask" | "newGoal");
    if sem_task && s.task_id.is_some() {
        return Err(format!(
            "kind \"{}\" não deve referenciar taskId — use plannedFor/deadline/.../linkGoal para sugestões sobre uma tarefa existente",
            s.kind
        ));
    }
    if !sem_task && s.task_id.is_none() {
        return Err(format!("taskId é obrigatório para kind \"{}\"", s.kind));
    }
    s.value = tarefas_api::texto_limpo(&s.value);
    s.rationale = tarefas_api::texto_limpo(&s.rationale);
    // Aceitar falharia sempre; recusa já na criação.
    if s.kind == "plannedFor"
        && let Some(id) = s.task_id.as_deref()
        && tasks::buscar_task(pool, id).await.map_err(erro)?.is_some_and(|t| t.frequency.is_some())
    {
        return Err(tasks::ERRO_RECORRENTE_COM_PLANNED_FOR.to_string());
    }
    suggestions::criar(pool, s).await.map_err(erro)
}

/// `crypto.randomUUID()`.
fn uuid_v4() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(erro)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = format!("{:032x}", u128::from_be_bytes(b));
    Ok(format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..]))
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Banco temporário com o schema das migrações do Prisma.
    async fn banco(nome: &str) -> SqlitePool {
        let caminho = std::env::temp_dir().join(format!("tarefas-{nome}-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&caminho);
        std::fs::File::create(&caminho).unwrap();
        let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
        let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
        let mut pastas: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
        pastas.sort();
        for p in pastas {
            let sql = std::fs::read_to_string(p.join("migration.sql")).unwrap();
            sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
        }
        pool
    }

    async fn recorrente_com_data(pool: &SqlitePool, dia: &str) -> String {
        let nova = tasks::TaskNova {
            title: "recorrente legada".into(),
            workspace: "pessoal".into(),
            frequency: Some("daily".into()),
            planned_for: Some(dia.into()),
            ..Default::default()
        };
        tasks::criar_task(pool, nova).await.unwrap().id
    }

    #[tokio::test]
    async fn nao_propoe_planned_for_em_recorrente() {
        let pool = banco("mcp-propor").await;
        let id = recorrente_com_data(&pool, "2026-08-31").await;
        let Value::Object(args) = serde_json::json!({"taskId": id, "plannedFor": "2026-09-01", "rationale": "teste"}) else {
            unreachable!()
        };
        let erro = chamar(&pool, "propose_planned_for", args).await.unwrap_err();
        assert!(erro.contains("recorrente"), "{erro}");
        assert!(suggestions::listar(&pool, None, None).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn trava_de_prazo_do_mcp() {
        let pool = banco("mcp-trava-prazo").await;
        let obj = |v: Value| match v {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        // sem prazo: recusa
        let e = chamar(&pool, "create_task", obj(serde_json::json!({"title": "a", "workspace": "pessoal"}))).await.unwrap_err();
        assert!(e.contains("deadline obrigatório"), "{e}");
        // mãe com prazo
        let com = chamar(&pool, "create_task", obj(serde_json::json!({"title": "c", "description": "r", "workspace": "pessoal", "deadline": "2026-12-20"}))).await.unwrap();
        assert!(!com.contains("\"aviso\""));
        let mae = chamar(&pool, "create_task", obj(serde_json::json!({"title": "mae", "workspace": "pessoal", "deadline": "2026-12-20"}))).await.unwrap();
        assert!(mae.contains("Tarefa sem resumo"));
        let mae_id = serde_json::from_str::<Value>(&mae).unwrap()["id"].as_str().unwrap().to_string();
        // filha depois da mãe: recusa
        let e = chamar(&pool, "create_task", obj(serde_json::json!({"title": "f", "workspace": "pessoal", "deadline": "2026-12-21", "parentId": mae_id}))).await.unwrap_err();
        assert!(e.contains("depois do prazo da tarefa-mãe"), "{e}");
        // filha no mesmo dia: passa
        let f = chamar(&pool, "create_task", obj(serde_json::json!({"title": "f", "workspace": "pessoal", "deadline": "2026-12-20", "parentId": mae_id}))).await.unwrap();
        let f_id = serde_json::from_str::<Value>(&f).unwrap()["id"].as_str().unwrap().to_string();
        // limpar prazo: recusa; adiar filha: recusa; vencida/planejar sem mexer no prazo: passa
        let e = chamar(&pool, "update_task", obj(serde_json::json!({"id": f_id, "deadline": null}))).await.unwrap_err();
        assert!(e.contains("não pode ficar vazio"), "{e}");
        let e = chamar(&pool, "update_task", obj(serde_json::json!({"id": f_id, "deadline": "2026-12-25"}))).await.unwrap_err();
        assert!(e.contains("depois do prazo da tarefa-mãe"), "{e}");
        chamar(&pool, "update_task", obj(serde_json::json!({"id": f_id, "plannedFor": "2026-12-30"}))).await.unwrap();
        chamar(&pool, "update_task", obj(serde_json::json!({"id": f_id, "deadline": "2026-12-10"}))).await.unwrap();
    }
}
