//! `/api/dia`, em banco temporário e sem rede.

use serde_json::{Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::timeentries::{self, TimeEntryNova};
use tarefas_dados::{SqlitePool, dia, ocorrencias, tasks};

use crate::dia::{encerrar, iniciar_dia, montar};
use crate::tasks_get::hoje_sp;
use crate::testes_agora::{banco, criar};
use crate::{atualizar_tarefa_json, concluir_tarefa_json};

const HOJE: &str = "2026-09-16"; // quarta-feira
const ONTEM: &str = "2026-09-15";
const AMANHA: &str = "2026-09-17";

/// Instante de `HOJE` na hora de São Paulo dada.
fn as_horas(hora: &str) -> Ms {
    Ms::de_iso(&format!("{HOJE}T{hora}:00-03:00")).unwrap()
}

async fn ver(pool: &SqlitePool, hoje: &str) -> Value {
    montar(pool, hoje, as_horas("09:00")).await.unwrap()
}

fn titulos(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect()
}

async fn comecar(pool: &SqlitePool, hoje: &str, corpo: Value) -> Result<Value, u16> {
    iniciar_dia(pool, &corpo, hoje, Ms::agora()).await.map_err(|r| r.status().as_u16())
}

async fn fechar(pool: &SqlitePool, hoje: &str, corpo: Value) -> Result<Value, u16> {
    encerrar(pool, &corpo, hoje, Ms::agora()).await.map_err(|r| r.status().as_u16())
}

async fn tarefa(pool: &SqlitePool, id: &str) -> tarefas_dados::modelos::Task {
    tasks::buscar_task(pool, id).await.unwrap().unwrap()
}

async fn foco(pool: &SqlitePool, id: &str, campos: Value) {
    let p = serde_json::from_value(campos).unwrap();
    tarefas_dados::foco::gravar(pool, id, p, Ms::agora()).await.unwrap();
}

/// Aplica a lista `desfazer`, como a tela faria.
async fn desfazer(pool: &SqlitePool, hoje: &str, resposta: &Value) {
    for p in resposta["desfazer"].as_array().unwrap() {
        let caminho = p["caminho"].as_str().unwrap();
        let corpo = &p["corpo"];
        if let Some(id) = caminho.strip_prefix("/api/tasks/") {
            atualizar_tarefa_json(pool, id, corpo.as_object().unwrap(), "ui").await.unwrap();
        } else if let Some(id) = caminho.strip_prefix("/api/foco/") {
            foco(pool, id, corpo.clone()).await;
        } else if caminho == "/api/agora/parar" {
            timeentries::fechar_aberta(pool, corpo["taskId"].as_str(), "pausada").await.unwrap();
        } else {
            comecar(pool, hoje, corpo.clone()).await.unwrap();
        }
    }
}

#[tokio::test]
async fn banco_vazio() {
    let pool = banco("dia-vazio").await;
    let v = ver(&pool, HOJE).await;
    assert_eq!((&v["dia"], &v["diasFora"], &v["minutosHoje"], &v["agora"]), (&Value::Null, &json!(0), &json!(0), &json!("09:00")));
    for lista in ["sobraram", "outras", "paraAliviar", "feitasMinhas", "feitasDoClaude", "prazosDeHoje", "compromissos", "escolhidas"] {
        assert_eq!(v[lista], json!([]), "{lista}");
    }
    assert_eq!(v["sugeridas"], json!({"normal": [], "leve": [], "dificil": []}));
    assert_eq!(v["amanha"], AMANHA);
    assert_eq!(ver(&pool, "2026-09-18").await["amanha"], "2026-09-21", "sexta: o próximo dia útil é segunda");
}

#[tokio::test]
async fn sugestoes_com_motivo_e_quem_fica_de_fora() {
    let pool = banco("dia-sugestoes").await;
    criar(&pool, "atrasada", json!({"plannedFor": "2026-08-20"})).await;
    criar(&pool, "de hoje", json!({"plannedFor": HOJE, "estimateMin": 90})).await;
    criar(&pool, "de hoje curta", json!({"plannedFor": HOJE, "estimateMin": 15})).await;
    let comecada = criar(&pool, "começada ☕", json!({"plannedFor": "2026-10-01"})).await;
    foco(&pool, &comecada, json!({"ondeParei": "no item 3"})).await;
    criar(&pool, "fatal", json!({"deadline": AMANHA, "description": "x #fatal"})).await;
    let claude = criar(&pool, "do claude", json!({"plannedFor": HOJE})).await;
    foco(&pool, &claude, json!({"quemFaz": "claude"})).await;
    criar(&pool, "espera futura", json!({"plannedFor": AMANHA, "status": "waiting"})).await;

    let v = ver(&pool, HOJE).await;
    let normal = &v["sugeridas"]["normal"];
    assert_eq!(titulos(normal), ["fatal", "começada ☕", "de hoje"]);
    let motivos: Vec<&str> = normal.as_array().unwrap().iter().map(|t| t["motivo"].as_str().unwrap()).collect();
    assert_eq!(motivos, ["Hard deadline tomorrow", "You already started", "Planned for today"]);
    assert_eq!(titulos(&v["sugeridas"]["leve"]), ["fatal", "começada ☕"]);
    assert_eq!(titulos(&v["sugeridas"]["dificil"]), ["fatal"]);
    assert_eq!(titulos(&v["outras"]), ["de hoje curta", "atrasada"]);
    assert_eq!(v["outras"][1]["foco"]["fatal"], false);

    // Depois das 15h só entra o que cabe até o fim do expediente; o prazo de verdade entra sempre.
    atualizar_tarefa_json(&pool, &comecada, json!({"estimateMin": 600}).as_object().unwrap(), "ui").await.unwrap();
    let tarde = montar(&pool, HOJE, as_horas("17:30")).await.unwrap();
    assert_eq!(titulos(&tarde["sugeridas"]["normal"]), ["fatal"], "30 min do fatal já enchem a meia hora que resta");
}

#[tokio::test]
async fn hora_marcada_hoje_vem_antes_do_que_nao_tem_hora() {
    let pool = banco("dia-hora").await;
    let dep = criar(&pool, "libera", json!({"plannedFor": HOJE})).await;
    criar(&pool, "presa", json!({"plannedFor": HOJE, "dependsOnId": dep})).await;
    criar(&pool, "reunião", json!({"plannedFor": HOJE, "plannedTime": "14:30"})).await;
    criar(&pool, "conferir", json!({"deadline": HOJE, "deadlineTime": "10:00"})).await;
    criar(&pool, "fatal", json!({"deadline": HOJE, "deadlineTime": "23:59", "description": "#fatal"})).await;
    let v = ver(&pool, HOJE).await;
    let motivos: Vec<&str> = v["sugeridas"]["normal"].as_array().unwrap().iter().map(|t| t["motivo"].as_str().unwrap()).collect();
    assert_eq!(motivos, ["Hard deadline today", "Due today, 10:00", "Planned for today, 14:30"]);
}

#[tokio::test]
async fn etapa_da_tarefa_ja_sugerida_nao_repete() {
    let pool = banco("dia-etapas").await;
    let mae = criar(&pool, "mãe", json!({"plannedFor": HOJE})).await;
    criar(&pool, "etapa", json!({"plannedFor": HOJE, "parentId": mae})).await;
    let dep = criar(&pool, "libera", json!({"plannedFor": "2026-12-01"})).await;
    criar(&pool, "presa", json!({"plannedFor": HOJE, "dependsOnId": dep})).await;
    let longe = criar(&pool, "libera depois", json!({"plannedFor": "2026-12-01"})).await;
    criar(&pool, "presa depois", json!({"plannedFor": "2026-12-02", "dependsOnId": longe})).await;
    let v = ver(&pool, HOJE).await;
    assert_eq!(titulos(&v["sugeridas"]["normal"]), ["libera", "mãe"]);
    assert_eq!(v["sugeridas"]["normal"][0]["motivo"], "Other tasks wait for it");
}

#[tokio::test]
async fn comecar_o_dia_grava_e_desfaz() {
    let pool = banco("dia-comecar").await;
    let hoje = hoje_sp();
    let a = criar(&pool, "a", json!({"plannedFor": "2027-12-01"})).await;
    let b = criar(&pool, "b", json!({"plannedFor": hoje})).await;
    let resto = criar(&pool, "resto", json!({"plannedFor": hoje})).await;
    let corpo = json!({"modo": "dificil", "escolhidas": [a, b, a], "quando": "I finish my coffee", "passo": "abrir o modelo",
        "mudancas": [{"id": resto, "plannedFor": "2027-12-02"}], "comecar": true});
    let r = comecar(&pool, &hoje, corpo.clone()).await.unwrap();
    assert_eq!(r["dia"]["primeiroPasso"], "When I finish my coffee: abrir o modelo");
    assert_eq!(r["dia"]["escolhidas"], json!([a, b]));
    assert_eq!(tarefa(&pool, &a).await.planned_for.as_deref(), Some(hoje.as_str()));
    assert_eq!(tarefa(&pool, &resto).await.planned_for.as_deref(), Some("2027-12-02"));
    assert_eq!(timeentries::aberta(&pool).await.unwrap().unwrap().task_id, a);
    assert_eq!(tarefas_dados::foco::buscar(&pool, &a).await.unwrap().proximo_passo.as_deref(), Some("abrir o modelo"));

    comecar(&pool, &hoje, corpo).await.unwrap();
    let obs = tarefas_dados::perfil::listar_observacoes(&pool, Some("check-in-manha"), None).await.unwrap();
    assert_eq!(obs.iter().map(|o| o.texto.as_str()).collect::<Vec<_>>(), ["check-in de manhã: modo disfuncao"]);

    desfazer(&pool, &hoje, &r).await;
    assert_eq!(tarefa(&pool, &a).await.planned_for.as_deref(), Some("2027-12-01"));
    assert_eq!(tarefa(&pool, &resto).await.planned_for.as_deref(), Some(hoje.as_str()));
    assert_eq!(dia::buscar(&pool, &hoje).await.unwrap(), None);
    assert!(timeentries::aberta(&pool).await.unwrap().is_none());
    assert_eq!(tarefas_dados::foco::buscar(&pool, &a).await.unwrap().proximo_passo, None);
}

#[tokio::test]
async fn comecar_recusa_sem_gravar_nada() {
    let pool = banco("dia-recusa").await;
    let a = criar(&pool, "a", json!({"plannedFor": "2027-01-01"})).await;
    let fatal = criar(&pool, "fatal", json!({"plannedFor": HOJE, "deadline": AMANHA, "description": "#fatal"})).await;
    let feita = criar(&pool, "feita", json!({"status": "done"})).await;
    let outras: Vec<String> = [criar(&pool, "b", json!({})).await, criar(&pool, "c", json!({})).await, criar(&pool, "d", json!({})).await].into();
    for ruim in [
        json!({}),
        json!({"modo": "x", "escolhidas": [a]}),
        json!({"modo": "normal", "escolhidas": [a, feita]}),
        json!({"modo": "normal", "escolhidas": [a, "nao-existe"]}),
        json!({"modo": "normal", "escolhidas": [a, outras[0], outras[1], outras[2]]}),
        json!({"modo": "normal", "escolhidas": [a], "mudancas": [{"id": fatal, "plannedFor": "2027-01-01"}]}),
        json!({"modo": "normal", "escolhidas": [a], "passo": "é".repeat(281)}),
    ] {
        assert_eq!(comecar(&pool, HOJE, ruim.clone()).await.err(), Some(400), "{ruim}");
    }
    assert_eq!(tarefa(&pool, &a).await.planned_for.as_deref(), Some("2027-01-01"));
    assert_eq!(dia::buscar(&pool, HOJE).await.unwrap(), None);
    assert_eq!(comecar(&pool, HOJE, json!({"modo": "leve", "escolhidas": [], "quando": "09:30"})).await.unwrap()["dia"]["primeiraHora"], "09:30");
}

#[tokio::test]
async fn aliviar_nao_toca_no_que_tem_prazo_hora_ou_repeticao() {
    let pool = banco("dia-aliviar").await;
    criar(&pool, "leva", json!({"plannedFor": HOJE})).await;
    criar(&pool, "antiga", json!({"plannedFor": ONTEM})).await;
    criar(&pool, "com hora", json!({"plannedFor": HOJE, "plannedTime": "10:00"})).await;
    criar(&pool, "fatal", json!({"plannedFor": HOJE, "deadline": AMANHA, "description": "#fatal"})).await;
    let real = criar(&pool, "de verdade", json!({"plannedFor": HOJE, "deadline": AMANHA})).await;
    foco(&pool, &real, json!({"prazoTipo": "real"})).await;
    criar(&pool, "repete", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01"})).await;
    let v = ver(&pool, HOJE).await;
    assert_eq!(titulos(&v["paraAliviar"]), ["leva", "antiga"]);
    assert!(v["paraAliviar"].as_array().unwrap().iter().all(|m| m["para"].as_str().unwrap() > HOJE));
    assert_eq!(titulos(&v["prazosDeHoje"]), Vec::<&str>::new(), "os prazos são de amanhã");
}

#[tokio::test]
async fn feitas_minhas_do_claude_e_desistidas() {
    let pool = banco("dia-feitas").await;
    let hoje = hoje_sp();
    let minha = criar(&pool, "minha", json!({"plannedFor": hoje})).await;
    let claude = criar(&pool, "claude", json!({"plannedFor": hoje})).await;
    let largada = criar(&pool, "largada", json!({"plannedFor": hoje})).await;
    let repete = criar(&pool, "repete", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01"})).await;
    concluir_tarefa_json(&pool, &minha, "ui").await.unwrap();
    concluir_tarefa_json(&pool, &claude, "mcp").await.unwrap();
    ocorrencias::registrar(&pool, &repete, &hoje, true, Some(true), None).await.unwrap();
    let r = fechar(&pool, &hoje, json!({"fechar": false, "destinos": [{"id": largada, "para": "desistir"}]})).await.unwrap();
    assert_eq!(r["dia"], Value::Null, "sem fechar");
    let v = ver(&pool, &hoje).await;
    assert_eq!(titulos(&v["feitasMinhas"]), ["minha", "repete"]);
    assert_eq!(titulos(&v["feitasDoClaude"]), ["claude"]);
    assert_eq!(v["sobraram"], json!([]));

    desfazer(&pool, &hoje, &r).await;
    assert_eq!(tarefa(&pool, &largada).await.status, "todo");
    assert_eq!(titulos(&ver(&pool, &hoje).await["sobraram"]), ["largada"]);
    concluir_tarefa_json(&pool, &largada, "ui").await.unwrap();
    assert_eq!(titulos(&ver(&pool, &hoje).await["feitasMinhas"]), ["minha", "largada", "repete"], "feita de verdade depois conta");
}

#[tokio::test]
async fn fechar_com_destinos_e_amanha() {
    let pool = banco("dia-fechar").await;
    let a = criar(&pool, "a", json!({"plannedFor": HOJE})).await;
    let b = criar(&pool, "b", json!({"plannedFor": HOJE, "status": "doing"})).await;
    let c = criar(&pool, "c", json!({"plannedFor": HOJE})).await;
    criar(&pool, "de outro dia", json!({"plannedFor": ONTEM})).await;
    assert_eq!(titulos(&ver(&pool, HOJE).await["sobraram"]), ["a", "b", "c"]);
    for ruim in [json!({"destinos": [{"id": a, "para": HOJE}]}), json!({"destinos": [{"id": a, "para": "lixo"}]})] {
        assert_eq!(fechar(&pool, HOJE, ruim).await.err(), Some(400));
    }
    let um = fechar(&pool, HOJE, json!({"fechar": false, "destinos": [{"id": b, "para": "esperar"}]})).await.unwrap();
    let t = tarefa(&pool, &b).await;
    assert_eq!((t.status.as_str(), t.planned_for.as_deref()), ("waiting", Some("2026-09-21")), "três dias úteis");
    desfazer(&pool, HOJE, &um).await;
    assert_eq!(tarefa(&pool, &b).await.status, "doing");

    timeentries::iniciar(&pool, &c).await.unwrap();
    let r = fechar(&pool, HOJE, json!({"destinos": [{"id": a, "para": AMANHA}],
        "amanha": {"taskId": c, "quando": "after lunch", "passo": "ligar 📞"}})).await.unwrap();
    assert!(r["dia"]["fechouEm"].is_string());
    assert!(timeentries::aberta(&pool).await.unwrap().is_none());
    let proximo = dia::buscar(&pool, AMANHA).await.unwrap().unwrap();
    assert_eq!((proximo.escolhidas, proximo.primeiro_passo.as_deref()), (vec![c.clone()], Some("After lunch: ligar 📞")));
    assert_eq!(proximo.comecou_em, None);

    let reaberto = fechar(&pool, HOJE, json!({"fechar": false, "reabrir": true})).await.unwrap();
    assert_eq!(reaberto["dia"]["fechouEm"], Value::Null);
    desfazer(&pool, HOJE, &reaberto).await;
    assert!(dia::buscar(&pool, HOJE).await.unwrap().unwrap().fechou_em.is_some(), "a linha anterior volta inteira");

    desfazer(&pool, HOJE, &r).await;
    assert_eq!(tarefa(&pool, &a).await.planned_for.as_deref(), Some(HOJE));
    assert_eq!(dia::buscar(&pool, AMANHA).await.unwrap(), None);
}

#[tokio::test]
async fn minutos_de_hoje_e_dias_fora() {
    let pool = banco("dia-minutos").await;
    let id = criar(&pool, "t", json!({})).await;
    sqlx::query(r#"DELETE FROM "TaskEvento""#).execute(&pool).await.unwrap();
    let inicio = Ms::de_iso(&format!("{HOJE}T00:30:00-03:00")).unwrap();
    for (s, e) in [(inicio, Some(Ms(inicio.0 + 8 * 3_600_000))), (as_horas("08:40"), None)] {
        timeentries::criar(&pool, TimeEntryNova { task_id: id.clone(), started_at: s, ended_at: e, end_reason: None }).await.unwrap();
    }
    let v = ver(&pool, HOJE).await;
    assert_eq!(v["minutosHoje"], 6 * 60 + 20, "o primeiro para em 6 h; o aberto conta até agora");
    assert_eq!(v["diasFora"], 0);
    assert_eq!(ver(&pool, "2026-09-19").await["diasFora"], 3);
}
