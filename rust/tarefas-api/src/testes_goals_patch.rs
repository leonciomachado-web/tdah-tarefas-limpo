//! `PATCH /api/goals/{id}` (botão "Concluir objetivo"): mesmo contrato da rota Node, sem rede.

use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::goals::mudar_status;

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
