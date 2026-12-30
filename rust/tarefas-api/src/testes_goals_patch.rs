//! `PATCH /api/goals/{id}` (botão "Concluir objetivo"): mesmo contrato da rota Node, sem rede.

use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::goals::{editar, mudar_status};

async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-goals-patch-{nome}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    std::fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        // Sem as linhas de comentário: o `raw_sql` do sqlx descarta o ALTER que vem depois delas.
        let sql: String = std::fs::read_to_string(p.join("migration.sql"))
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("
");
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }
    // Pool novo: as conexões que rodaram as migrações guardam o schema antigo da tabela Goal.
    pool.close().await;
    tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap()
}

async fn novo_goal(pool: &SqlitePool) -> String {
    tarefas_dados::goals::criar(pool, "objetivo de teste", None, None).await.unwrap().id
}

fn json_do(goal: &tarefas_dados::modelos::Goal) -> Value {
    serde_json::to_value(goal).unwrap()
}

#[tokio::test]
async fn concluir_grava_completed_at_e_reabrir_zera() {
    let pool = banco("ciclo").await;
    let id = novo_goal(&pool).await;
    let antes = json_do(&tarefas_dados::goals::buscar(&pool, &id).await.unwrap().unwrap());
    assert_eq!(antes["status"], "ativo");
    assert!(antes["completedAt"].is_null());

    let g = json_do(&mudar_status(&pool, &id, &json!({"status": "concluido"})).await.unwrap());
    assert_eq!(g["status"], "concluido");
    assert!(g["completedAt"].is_number() || g["completedAt"].is_string(), "completedAt gravado: {g}");

    let lido = json_do(&tarefas_dados::goals::buscar(&pool, &id).await.unwrap().unwrap());
    assert_eq!(lido["status"], "concluido");
    assert!(!lido["completedAt"].is_null());

    let g = json_do(&mudar_status(&pool, &id, &json!({"status": "ativo"})).await.unwrap());
    assert_eq!(g["status"], "ativo");
    assert!(g["completedAt"].is_null(), "reabrir zera completedAt: {g}");
}

#[tokio::test]
async fn pausar_e_arquivar_nao_marcam_concluido() {
    let pool = banco("outros").await;
    let id = novo_goal(&pool).await;
    for s in ["pausado", "arquivado"] {
        let g = json_do(&mudar_status(&pool, &id, &json!({"status": s})).await.unwrap());
        assert_eq!(g["status"], s);
        assert!(g["completedAt"].is_null());
    }
}

#[tokio::test]
async fn status_invalido_corpo_vazio_e_id_inexistente_dao_erro() {
    let pool = banco("erros").await;
    let id = novo_goal(&pool).await;

    let e = mudar_status(&pool, &id, &json!({"status": "feito"})).await.unwrap_err();
    assert!(e.contains("status de Goal inválido: \"feito\""), "{e}");
    assert!(e.contains("ativo, pausado, concluido, arquivado"), "{e}");

    for corpo in [json!({}), json!(null), json!({"status": 3}), json!({"title": "x"})] {
        let e = mudar_status(&pool, &id, &corpo).await.unwrap_err();
        assert_eq!(e, "status e obrigatorio", "corpo {corpo}");
    }

    let e = mudar_status(&pool, "nao-existe", &json!({"status": "concluido"})).await.unwrap_err();
    assert!(e.contains("Record to update not found"), "{e}");

    let intacto = json_do(&tarefas_dados::goals::buscar(&pool, &id).await.unwrap().unwrap());
    assert_eq!(intacto["status"], "ativo", "erros não gravam");
}

#[tokio::test]
async fn editar_muda_titulo_e_descricao_e_nao_o_estado() {
    let pool = banco("editar").await;
    let id = novo_goal(&pool).await;
    mudar_status(&pool, &id, &json!({"status": "pausado"})).await.unwrap();
    let g = json_do(&editar(&pool, &id, &json!({"title": " novo ", "description": " texto "})).await.unwrap());
    assert_eq!((&g["title"], &g["description"], &g["status"]), (&json!("novo"), &json!("texto"), &json!("pausado")));
    let g = json_do(&editar(&pool, &id, &json!({"title": "novo", "description": null})).await.unwrap());
    assert!(g["description"].is_null());
    assert!(editar(&pool, &id, &json!({"title": "  ", "description": null})).await.is_err());
    assert!(editar(&pool, "nao-existe", &json!({"title": "x", "description": null})).await.is_err());
}

#[tokio::test]
async fn email_visto_volta_a_pendente() {
    use tarefas_dados::email;
    let pool = banco("email-volta").await;
    let novo = email::ItemNovo {
        account: "trabalho".into(),
        message_id: "m1".into(),
        remetente: "r".into(),
        assunto: "a".into(),
        recebido_em: tarefas_dados::tempo::Ms::agora(),
        classificacao: "responder".into(),
        resumo: "x".into(),
        rascunho_id: None,
    };
    let id = email::propor(&pool, novo).await.unwrap().id;
    for (status, espera) in [("revisado", 200), ("pendente", 200), ("outro", 400)] {
        let req = axum::extract::Request::builder()
            .method("PATCH")
            .header("host", "localhost:3010")
            .header("origin", "http://localhost:3010")
            .body(axum::body::Body::from(json!({ "status": status }).to_string()))
            .unwrap();
        assert_eq!(crate::email_digest::patch(&pool, &id, req).await.status().as_u16(), espera, "{status}");
    }
    assert_eq!(email::listar(&pool, Some("pendente"), None).await.unwrap().len(), 1);
}
