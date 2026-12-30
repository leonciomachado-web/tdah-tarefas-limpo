//! A caixa de entrada e o lote de e-mail, em banco temporário.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::response::Response;
use serde_json::{Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, email, suggestions, tasks};

use crate::testes_agora::banco;
use crate::{capturas, email_digest, suggestions_patch};

const HOJE: &str = "2026-12-29";

fn req(v: &Value) -> Request {
    Request::new(Body::from(v.to_string()))
}

async fn corpo(r: Response) -> (u16, Value) {
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap())
}

async fn guardar(pool: &SqlitePool, v: Value) -> (u16, Value) {
    corpo(capturas::post(pool, req(&v)).await).await
}

async fn anotar(pool: &SqlitePool, texto: &str) -> String {
    let (status, v) = guardar(pool, json!({ "texto": texto })).await;
    assert_eq!(status, 201, "{v}");
    v["capturas"][0]["id"].as_str().unwrap().to_string()
}

async fn mudar(pool: &SqlitePool, id: &str, v: Value) -> (u16, Value) {
    corpo(capturas::patch(pool, id, req(&v)).await).await
}

async fn lista(pool: &SqlitePool) -> Value {
    capturas::montar(pool, HOJE).await.unwrap()
}

async fn total_tarefas(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar(r#"SELECT count(*) FROM "Task""#).fetch_one(pool).await.unwrap()
}

fn tarefa(titulo: &str) -> Value {
    json!({ "title": titulo, "workspace": "musica", "description": "texto", "deadline": "2027-01-05" })
}

/// A proposta feita a partir de uma anotação, como o `resolver_captura` do MCP deixa.
async fn propor(pool: &SqlitePool, texto: &str, motivo: &str, valor: Value) -> (String, String) {
    let id = anotar(pool, texto).await;
    let nova = suggestions::SuggestionNova {
        task_id: None,
        kind: "newTask".into(),
        value: valor.to_string(),
        rationale: motivo.into(),
        batch_id: None,
    };
    let s = suggestions::criar(pool, nova).await.unwrap().id;
    tarefas_dados::capturas::propor(pool, &id, &s, Ms::agora()).await.unwrap();
    (id, s)
}

#[tokio::test]
async fn a_anotacao_acompanha_a_decisao_da_proposta() {
    let pool = banco("capturas-proposta").await;
    let decidir = async |s: &str, aceita: bool| corpo(suggestions_patch::patch(&pool, s, req(&json!({ "accept": aceita }))).await).await;
    let ver = async |id: &str| tarefas_dados::capturas::buscar(&pool, id).await.unwrap().unwrap();

    let (a, s) = propor(&pool, "ligar para a gráfica", "r", tarefa("Ligar")).await;
    assert_eq!(lista(&pool).await["total"], 0);
    assert_eq!(decidir(&s, false).await.0, 200);
    let c = ver(&a).await;
    assert_eq!((c.estado.as_str(), c.resolvida_em), ("aberta", None), "recusada, volta para a caixa");

    let (b, s) = propor(&pool, "pagar", "r", tarefa("Pagar")).await;
    let (status, v) = decidir(&s, true).await;
    assert_eq!(status, 200, "{v}");
    let c = ver(&b).await;
    assert_eq!((c.estado.as_str(), c.task_id.as_deref()), ("tarefa", v["resultado"]["id"].as_str()));

    // Pasta que o motivo não mostra por extenso não entra na tarefa.
    let mut com_pasta = tarefa("Com pasta");
    com_pasta["sourcePath"] = json!("E:\\work\\produtos");
    let (_, s) = propor(&pool, "x", "motivo sem a pasta", com_pasta).await;
    assert_eq!(decidir(&s, true).await.1["resultado"]["sourcePath"], Value::Null);
}

#[tokio::test]
async fn guardar_uma_ou_varias() {
    let pool = banco("capturas-guardar").await;
    anotar(&pool, "  primeira linha é 📌\nsegunda  ").await;
    let (status, v) =
        guardar(&pool, json!({ "texto": "- um\n\n* dois\n1. três\n[ ] quatro\n- [ ] cinco\n-\n2026 é o ano", "separar": true })).await;
    assert_eq!(status, 201);
    let textos: Vec<&str> = v["capturas"].as_array().unwrap().iter().map(|c| c["texto"].as_str().unwrap()).collect();
    assert_eq!(textos, ["um", "dois", "três", "quatro", "cinco", "2026 é o ano"]);
    let l = lista(&pool).await;
    assert_eq!((&l["total"], &l["capturas"][0]["texto"]), (&json!(7), &json!("primeira linha é 📌\nsegunda")));
    assert_eq!(l["capturas"][6]["texto"], "2026 é o ano", "a ordem escrita fica");
}

#[tokio::test]
async fn recusas_ao_guardar() {
    let pool = banco("capturas-recusas").await;
    for ruim in [
        json!({}),
        json!({ "texto": "  \n " }),
        json!({ "texto": "- \n* ", "separar": true }),
        json!({ "texto": "x", "origem": "gato" }),
        json!({ "texto": "é".repeat(2001) }),
        json!({ "texto": "a\n".repeat(51), "separar": true }),
    ] {
        assert_eq!(guardar(&pool, ruim.clone()).await.0, 400, "{ruim}");
    }
    assert_eq!(lista(&pool).await, json!({ "total": 0, "capturas": [] }));
    assert_eq!(guardar(&pool, json!({ "texto": "é".repeat(2000) })).await.0, 201);
}

#[tokio::test]
async fn sugestao_sem_ia() {
    let pool = banco("capturas-sugestao").await;
    let id = anotar(&pool, "Renovar certidão federal da empresa").await;
    let mut t = tarefa("Renovar");
    t["workspace"] = json!("comercial");
    assert_eq!(mudar(&pool, &id, json!({ "tarefa": t })).await.0, 200);
    anotar(&pool, "renovar a CERTIDAO estadual").await;
    anotar(&pool, "Ligar #financas ~1h sobre o relatório\noutra linha").await;
    anotar(&pool, "comprar pão").await;
    anotar(&pool, &"palavra ".repeat(30)).await;
    let l = lista(&pool).await;
    let s = |n: usize| l["capturas"][n]["sugestao"].clone();
    assert_eq!(s(0)["area"], "comercial", "parecida com a que virou tarefa");
    assert_eq!(s(1), json!({ "titulo": "Ligar sobre o relatório", "area": "financas", "dia": null, "prazo": "2027-01-05", "minutos": 60 }));
    assert_eq!(s(2)["area"], Value::Null);
    let titulo = s(3)["titulo"].as_str().unwrap().to_string();
    assert!(titulo.chars().count() <= 120 && titulo.ends_with("palavra"), "{titulo}");
}

#[tokio::test]
async fn virar_tarefa_uma_vez_e_desfazer() {
    let pool = banco("capturas-virar").await;
    let id = anotar(&pool, "ligar para o contador").await;
    let mut t = tarefa("Ligar para o contador");
    t["foco"] = json!({ "proximoPasso": "achar o telefone", "prazoTipo": "meta" });
    let (status, v) = mudar(&pool, &id, json!({ "tarefa": t })).await;
    assert_eq!(status, 200, "{v}");
    assert_eq!((&v["captura"]["estado"], &v["aviso"]), (&json!("tarefa"), &Value::Null));
    let task = v["task"]["id"].as_str().unwrap().to_string();
    assert_eq!(v["captura"]["taskId"], task.as_str());
    let f = tarefas_dados::foco::buscar(&pool, &task).await.unwrap();
    assert_eq!((f.proximo_passo.as_deref(), f.prazo_tipo.as_deref()), (Some("achar o telefone"), Some("meta")));

    let (status, v) = mudar(&pool, &id, json!({ "tarefa": t })).await;
    assert_eq!(status, 400, "clique duplo: {v}");
    assert_eq!(mudar(&pool, &id, json!({ "estado": "descartada" })).await.0, 400);
    assert_eq!(total_tarefas(&pool).await, 1);

    let (status, v) = mudar(&pool, &id, json!({ "estado": "aberta" })).await;
    assert_eq!((status, &v["captura"]["estado"], &v["captura"]["taskId"]), (200, &json!("aberta"), &Value::Null));
    assert_eq!(tasks::buscar_task(&pool, &task).await.unwrap().unwrap().status, "done");
    let desistiu: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "TaskEvento" WHERE "campo" = 'desistiu'"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(desistiu, 1);
    assert_eq!(lista(&pool).await["total"], 1);
}

#[tokio::test]
async fn desfazer_com_a_tarefa_ja_concluida_por_fora() {
    let pool = banco("capturas-concluida").await;
    let id = anotar(&pool, "x").await;
    let (_, v) = mudar(&pool, &id, json!({ "tarefa": tarefa("x") })).await;
    let task = v["task"]["id"].as_str().unwrap().to_string();
    crate::concluir_tarefa_json(&pool, &task, "ui").await.unwrap();
    assert_eq!(mudar(&pool, &id, json!({ "estado": "aberta" })).await.0, 200);
    let desistiu: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "TaskEvento" WHERE "campo" = 'desistiu'"#)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(desistiu, 0, "o que foi feito continua feito");
}

#[tokio::test]
async fn estados_e_pedidos_ruins() {
    let pool = banco("capturas-estados").await;
    let id = anotar(&pool, "x").await;
    let (_, v) = mudar(&pool, &id, json!({ "estado": "claude" })).await;
    assert_eq!((&v["captura"]["estado"], &v["antes"]), (&json!("claude"), &json!("aberta")));
    assert_eq!(lista(&pool).await["total"], 1, "com o Claude continua pendente");
    assert_eq!(mudar(&pool, &id, json!({ "estado": "descartada" })).await.0, 200);
    assert_eq!(lista(&pool).await["total"], 0);
    assert_eq!(mudar(&pool, &id, json!({ "tarefa": tarefa("x") })).await.0, 400, "descartada não vira tarefa");
    assert_eq!(mudar(&pool, &id, json!({ "estado": "claude" })).await.0, 200);
    for ruim in [
        json!({}),
        json!({ "estado": "tarefa" }),
        json!({ "tarefa": { "title": "", "workspace": "musica" } }),
        json!({ "tarefa": { "title": "x", "workspace": "gato" } }),
        json!({ "tarefa": { "title": "x", "workspace": "musica", "foco": { "prazoTipo": "gato" } } }),
    ] {
        assert_eq!(mudar(&pool, &id, ruim.clone()).await.0, 400, "{ruim}");
    }
    assert_eq!(mudar(&pool, "nao-existe", json!({ "estado": "aberta" })).await.0, 400);
    assert_eq!(total_tarefas(&pool).await, 0);
}

#[tokio::test]
async fn tarefa_criada_e_marcacao_que_falha() {
    let pool = banco("capturas-falha").await;
    let id = anotar(&pool, "x").await;
    sqlx::raw_sql(r#"CREATE TRIGGER t BEFORE UPDATE ON "Captura" BEGIN SELECT RAISE(ABORT, 'não'); END"#)
        .execute(&pool)
        .await
        .unwrap();
    let (status, v) = mudar(&pool, &id, json!({ "tarefa": tarefa("Nova") })).await;
    assert_eq!(status, 400);
    assert!(v["error"].as_str().unwrap().contains("was created"), "{v}");
    assert!(v["task"]["id"].is_string());
}

#[tokio::test]
async fn lote_de_email_devolve_so_o_que_mudou() {
    let pool = banco("capturas-lote").await;
    let mut ids = Vec::new();
    for n in 0..1100 {
        let item = email::ItemNovo {
            account: "pessoal".into(),
            message_id: format!("m{n}"),
            remetente: "r".into(),
            assunto: "a".into(),
            recebido_em: Ms(n),
            classificacao: "ignorar".into(),
            resumo: "s".into(),
            rascunho_id: None,
        };
        ids.push(email::propor(&pool, item).await.unwrap().id);
    }
    email::marcar_revisado(&pool, &ids[0]).await.unwrap();
    let lote = async |v: Value| corpo(email_digest::lote(&pool, req(&v)).await).await;
    let mut pedido = ids.clone();
    pedido.push("nao-existe".into());
    let (status, v) = lote(json!({ "ids": pedido, "status": "revisado" })).await;
    assert_eq!((status, v["mudados"].as_array().unwrap().len()), (200, 1099), "o já visto fica de fora");
    assert_eq!(lote(json!({ "ids": pedido, "status": "revisado" })).await.1, json!({ "mudados": [] }));
    let (_, volta) = lote(json!({ "ids": v["mudados"], "status": "pendente" })).await;
    assert_eq!(volta["mudados"].as_array().unwrap().len(), 1099);
    assert_eq!(email::listar(&pool, Some("pendente"), None).await.unwrap().len(), 1099);
    assert_eq!(lote(json!({ "ids": [], "status": "revisado" })).await.1, json!({ "mudados": [] }));
    for ruim in [
        json!({ "ids": ids, "status": "apagado" }),
        json!({ "ids": [1], "status": "revisado" }),
        json!({ "ids": vec!["x"; 3001], "status": "revisado" }),
    ] {
        assert_eq!(lote(ruim).await.0, 400);
    }
}

/// Texto de e-mail não liga o alarme, não vira atalho e deixa a origem no histórico (o Claude abre com cautela).
#[tokio::test]
async fn texto_de_fora_guarda_a_origem() {
    let pool = banco("capturas-de-fora").await;
    for (origem, evento, fatal) in [("email", "sugestao", false), ("celular", "sugestao", false), ("tela", "ui", true)] {
        let (_, v) = guardar(&pool, json!({ "texto": "Oferta #musica ~2h #fatal", "origem": origem })).await;
        let id = v["capturas"][0]["id"].as_str().unwrap().to_string();
        let l = lista(&pool).await;
        let s = &l["capturas"][0]["sugestao"];
        assert_eq!((s["area"].is_null(), s["minutos"].is_null()), (origem == "email", origem == "email"), "{origem}");
        let mut t = tarefa("Responder");
        t["description"] = json!("Oferta #fatal");
        let (status, v) = mudar(&pool, &id, json!({ "tarefa": t })).await;
        assert_eq!(status, 200, "{v}");
        let eventos = tasks::listar_eventos(&pool, v["task"]["id"].as_str().unwrap()).await.unwrap();
        assert_eq!(eventos.iter().find(|e| e.campo == "criada").unwrap().origem, evento, "{origem}");
        assert_eq!(v["task"]["description"].as_str().unwrap().contains("#fatal"), fatal, "{origem}");
    }
}
