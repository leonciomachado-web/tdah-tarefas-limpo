//! `GET /api/decidir`, em banco temporário.

use axum::body::to_bytes;
use serde_json::{Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, suggestions};

use crate::decidir;
use crate::testes_agora::{banco, criar};

const HOJE: &str = "2026-09-16";
/// 16/09/2026, 12h em São Paulo.
const AGORA: i64 = 1_789_570_800_000;
const DIA: i64 = 86_400_000;

async fn ver(pool: &SqlitePool) -> Value {
    decidir::montar(pool, HOJE, Ms(AGORA)).await.unwrap()
}

fn itens<'a>(v: &'a Value, tipo: &str) -> Vec<&'a Value> {
    v["itens"].as_array().unwrap().iter().filter(|i| i["tipo"] == tipo).collect()
}

/// Cria já com resumo, para não cair em "sem resumo".
async fn com_resumo(pool: &SqlitePool, titulo: &str, mut campos: Value) -> String {
    campos["description"] = "resumo".into();
    criar(pool, titulo, campos).await
}

async fn sugerir(pool: &SqlitePool, task_id: Option<&str>, kind: &str, value: &str, criada: i64) -> String {
    let s = suggestions::SuggestionNova {
        task_id: task_id.map(str::to_string),
        kind: kind.into(),
        value: value.into(),
        rationale: "porque sim".into(),
        batch_id: None,
    };
    let id = suggestions::criar(pool, s).await.unwrap().id;
    sqlx::query(r#"UPDATE "Suggestion" SET "createdAt" = ? WHERE "id" = ?"#).bind(criada).bind(&id).execute(pool).await.unwrap();
    // Sugestão mais velha que a última mudança da tarefa conta como vencida.
    sqlx::query(r#"UPDATE "Task" SET "updatedAt" = 0"#).execute(pool).await.unwrap();
    id
}

async fn evento(pool: &SqlitePool, task_id: &str, campo: &str, antigo: Option<&str>, novo: Option<&str>, quando: i64) {
    let e = tarefas_dados::tasks::criar_evento(pool, task_id, campo, antigo, novo, "ui").await.unwrap();
    sqlx::query(r#"UPDATE "TaskEvento" SET "createdAt" = ? WHERE "id" = ?"#).bind(quando).bind(&e.id).execute(pool).await.unwrap();
}

async fn adiar_vezes(pool: &SqlitePool, id: &str, n: usize, quando: i64) {
    for i in 0..n {
        let (de, para) = (format!("2026-09-{:02}", i + 1), format!("2026-09-{:02}", i + 2));
        evento(pool, id, "plannedFor", Some(&de), Some(&para), quando).await;
    }
}

#[tokio::test]
async fn sugestoes_com_nomes_valor_atual_e_as_mais_antigas_primeiro() {
    let pool = banco("dec-sugestoes").await;
    let outra = com_resumo(&pool, "outra", json!({})).await;
    let mae = com_resumo(&pool, "mae", json!({})).await;
    let t = com_resumo(&pool, "t", json!({"deadline": "2026-09-20", "parentId": mae})).await;
    let meta = tarefas_dados::goals::listar(&pool).await.unwrap();
    assert!(meta.is_empty());
    sugerir(&pool, Some(&t), "parent", &outra, 30).await;
    sugerir(&pool, Some(&t), "deadline", "2026-09-30", 10).await;
    sugerir(&pool, Some(&t), "breakdown", r#"["um","dois"]"#, 20).await;
    sugerir(&pool, None, "newTask", r#"{"title":"nova","workspace":"pessoal","deadline":"2026-09-30"}"#, 40).await;
    sugerir(&pool, None, "newGoal", "não é json", 50).await;

    let v = ver(&pool).await;
    let s = itens(&v, "sugestao");
    let kinds: Vec<&str> = s.iter().map(|i| i["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["deadline", "breakdown", "parent", "newTask", "newGoal"]);
    assert_eq!((&s[0]["atual"], &s[0]["antigo"], &s[0]["tarefa"]["title"]), (&json!("2026-09-20"), &json!("2026-09-20"), &json!("t")));
    assert_eq!(s[0]["rationale"], "porque sim");
    assert_eq!(s[1]["passos"], json!(["um", "dois"]));
    assert_eq!((&s[2]["nomeValor"], &s[2]["atual"], &s[2]["antigo"]), (&json!("outra"), &json!("mae"), &json!(mae)));
    assert_eq!(s[3]["proposta"]["title"], "nova");
    assert_eq!(s[4]["proposta"], Value::Null);
    let chaves: std::collections::HashSet<&str> = v["itens"].as_array().unwrap().iter().map(|i| i["chave"].as_str().unwrap()).collect();
    assert_eq!(chaves.len(), v["itens"].as_array().unwrap().len());
}

#[tokio::test]
async fn esperando_ha_sete_dias_ou_mais() {
    let pool = banco("dec-esperando").await;
    let velha = com_resumo(&pool, "velha", json!({"status": "waiting"})).await;
    let nova = com_resumo(&pool, "nova", json!({"status": "waiting"})).await;
    let remarcada = com_resumo(&pool, "remarcada", json!({"status": "waiting", "plannedFor": HOJE})).await;
    let sem_evento = com_resumo(&pool, "sem evento", json!({"status": "waiting"})).await;
    sqlx::query(r#"DELETE FROM "TaskEvento""#).execute(&pool).await.unwrap();
    evento(&pool, &velha, "status", Some("todo"), Some("waiting"), AGORA - 30 * DIA).await;
    // A última ida para espera é a que vale.
    evento(&pool, &velha, "status", Some("todo"), Some("waiting"), AGORA - 9 * DIA).await;
    evento(&pool, &nova, "status", Some("todo"), Some("waiting"), AGORA - 6 * DIA).await;
    evento(&pool, &remarcada, "status", Some("todo"), Some("waiting"), AGORA - 20 * DIA).await;
    sqlx::query(r#"UPDATE "Task" SET "updatedAt" = ? WHERE "id" = ?"#).bind(AGORA - 7 * DIA).bind(&sem_evento).execute(&pool).await.unwrap();

    let v = ver(&pool).await;
    let e: Vec<(&str, i64)> = itens(&v, "esperando").iter().map(|i| (i["tarefa"]["title"].as_str().unwrap(), i["dias"].as_i64().unwrap())).collect();
    assert_eq!(e, [("velha", 9), ("sem evento", 7)]);
}

#[tokio::test]
async fn adiada_tres_vezes_em_sessenta_dias() {
    let pool = banco("dec-adiada").await;
    let tres = com_resumo(&pool, "tres", json!({"plannedFor": "2026-09-18"})).await;
    let duas = com_resumo(&pool, "duas", json!({"plannedFor": HOJE})).await;
    let antigas = com_resumo(&pool, "antigas", json!({"plannedFor": HOJE})).await;
    let repete = com_resumo(&pool, "repete", json!({"frequency": "daily"})).await;
    // Remarcar a conferência de quem espera resposta não é adiar.
    let espera = com_resumo(&pool, "espera", json!({"plannedFor": "2026-09-18", "status": "waiting"})).await;
    let feita = com_resumo(&pool, "feita", json!({"plannedFor": HOJE, "status": "done"})).await;
    let fora = com_resumo(&pool, "fora do calendario", json!({})).await;
    sqlx::query(r#"DELETE FROM "TaskEvento""#).execute(&pool).await.unwrap();
    for id in [&tres, &repete, &feita, &fora, &espera] {
        adiar_vezes(&pool, id, 3, AGORA - DIA).await;
    }
    adiar_vezes(&pool, &duas, 2, AGORA - DIA).await;
    // Antecipar, marcar e desmarcar não são adiar.
    evento(&pool, &duas, "plannedFor", Some("2026-09-20"), Some("2026-09-10"), AGORA - DIA).await;
    evento(&pool, &duas, "plannedFor", None, Some("2026-09-10"), AGORA - DIA).await;
    evento(&pool, &duas, "plannedFor", Some("2026-09-10"), None, AGORA - DIA).await;
    evento(&pool, &duas, "deadline", Some("2026-09-01"), Some("2026-09-10"), AGORA - DIA).await;
    adiar_vezes(&pool, &antigas, 4, AGORA - 61 * DIA).await;

    let v = ver(&pool).await;
    let a = itens(&v, "adiada");
    assert_eq!(a.len(), 1, "{a:?}");
    assert_eq!((&a[0]["tarefa"]["title"], &a[0]["vezes"], &a[0]["plannedFor"]), (&json!("tres"), &json!(3), &json!("2026-09-18")));
}

#[tokio::test]
async fn sem_resumo_e_cada_tarefa_uma_vez_so() {
    let pool = banco("dec-resumo").await;
    criar(&pool, "vazia", json!({})).await;
    criar(&pool, "so espaco", json!({"description": "  \n "})).await;
    criar(&pool, "feita", json!({"status": "done"})).await;
    com_resumo(&pool, "completa", json!({})).await;
    let espera = criar(&pool, "espera", json!({"status": "waiting"})).await;
    let adiada = criar(&pool, "adiada", json!({"plannedFor": HOJE})).await;
    sqlx::query(r#"DELETE FROM "TaskEvento""#).execute(&pool).await.unwrap();
    evento(&pool, &espera, "status", Some("todo"), Some("waiting"), AGORA - 8 * DIA).await;
    adiar_vezes(&pool, &espera, 4, AGORA - DIA).await;
    adiar_vezes(&pool, &adiada, 5, AGORA - DIA).await;
    sugerir(&pool, Some(&adiada), "priority", "alta", 1).await;

    let v = ver(&pool).await;
    let lista: Vec<(&str, &str)> = v["itens"].as_array().unwrap().iter()
        .map(|i| (i["tipo"].as_str().unwrap(), i["tarefa"]["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        lista,
        [("sugestao", "adiada"), ("esperando", "espera"), ("adiada", "adiada"), ("semResumo", "vazia"), ("semResumo", "so espaco")]
    );
    assert_eq!(v["hoje"], HOJE);
}

#[tokio::test]
async fn resumo_conta_so_as_propostas_no_total_e_nada_e_gravado() {
    let pool = banco("dec-total").await;
    let t = criar(&pool, "t", json!({})).await;
    sugerir(&pool, Some(&t), "priority", "alta", 1).await;
    let antes: i64 = sqlx::query_scalar(r#"SELECT max("updatedAt") FROM "Task""#).fetch_one(&pool).await.unwrap();

    let r = decidir::get(&pool, Some("resumo=1")).await;
    let v: Value = serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(v, json!({"total": 1, "porTipo": {"sugestao": 1, "esperando": 0, "adiada": 0, "semResumo": 1}}));
    assert_eq!(decidir::get(&pool, None).await.status(), 200);
    let depois: i64 = sqlx::query_scalar(r#"SELECT max("updatedAt") FROM "Task""#).fetch_one(&pool).await.unwrap();
    assert_eq!(antes, depois);
}

/// O pedido feito pelo navegador chega como `resumo=1&`: tem de dar a contagem, não a fila.
#[tokio::test]
async fn resumo_vale_com_outra_coisa_na_consulta() {
    let pool = banco("decidir-resumo").await;
    for q in ["resumo=1", "resumo=1&", "x=2&resumo=1"] {
        let r = crate::decidir::get(&pool, Some(q)).await;
        let corpo = axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap();
        let v: Value = serde_json::from_slice(&corpo).unwrap();
        assert_eq!(v["total"], 0, "{q}");
    }
}

#[tokio::test]
async fn manter_vale_no_servidor_ate_mais_tres_adiamentos() {
    let pool = banco("decidir-manter").await;
    let t = com_resumo(&pool, "t", json!({"plannedFor": "2026-09-18"})).await;
    adiar_vezes(&pool, &t, 10, AGORA - 5 * DIA).await;
    assert_eq!(itens(&ver(&pool).await, "adiada").len(), 1);

    let pedir = |corpo: Value| {
        let req = axum::extract::Request::builder().method("POST").body(axum::body::Body::from(corpo.to_string())).unwrap();
        decidir::manter(&pool, req)
    };
    assert_eq!(pedir(json!({ "manter": t })).await.status().as_u16(), 200);
    assert_eq!(pedir(json!({ "manter": "nao-existe" })).await.status().as_u16(), 400);
    assert_eq!(pedir(json!({})).await.status().as_u16(), 400);
    sqlx::query(r#"UPDATE "TaskEvento" SET "createdAt" = ? WHERE "campo" = 'manter'"#).bind(AGORA - 3 * DIA).execute(&pool).await.unwrap();
    assert!(itens(&ver(&pool).await, "adiada").is_empty());

    adiar_vezes(&pool, &t, 2, AGORA - DIA).await;
    assert!(itens(&ver(&pool).await, "adiada").is_empty());
    adiar_vezes(&pool, &t, 1, AGORA - DIA).await;
    assert_eq!(itens(&ver(&pool).await, "adiada")[0]["vezes"], 3);
}
