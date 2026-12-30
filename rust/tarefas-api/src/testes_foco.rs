//! `PATCH /api/foco/{id}` em banco temporário.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use serde_json::{Value, json};
use tarefas_dados::{SqlitePool, tasks};

use crate::foco;
use crate::testes_agora::{banco, criar};

async fn pedir(pool: &SqlitePool, id: &str, corpo: Value) -> (u16, Value) {
    let r = foco::patch(pool, id, Request::new(Body::from(corpo.to_string()))).await;
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap())
}

#[tokio::test]
async fn grava_devolve_o_antes_e_registra() {
    let pool = banco("foco").await;
    let id = criar(&pool, "a", json!({ "deadline": "2026-12-30", "description": "Ofício." })).await;
    let (s, v) = pedir(&pool, &id, json!({ "proximoPasso": "Abrir o modelo", "quemFaz": "claude", "fatal": true })).await;
    assert_eq!((s, &v["foco"]["proximoPasso"], &v["foco"]["fatal"]), (200, &json!("Abrir o modelo"), &json!(true)));
    assert_eq!(v["antes"], json!({ "proximoPasso": null, "quemFaz": null, "fatal": false }));
    let t = tasks::buscar_task(&pool, &id).await.unwrap().unwrap();
    assert_eq!(t.description.as_deref(), Some("Ofício.\n#fatal"));
    let campos: Vec<String> = tasks::listar_eventos(&pool, &id).await.unwrap().into_iter().map(|e| e.campo).collect();
    assert!(campos.contains(&"proximoPasso".into()) && campos.contains(&"quemFaz".into()), "{campos:?}");

    let (_, v) = pedir(&pool, &id, v["antes"].clone()).await;
    assert_eq!((&v["foco"]["proximoPasso"], &v["foco"]["fatal"]), (&json!(null), &json!(false)), "desfazer volta tudo");
    assert_eq!(tasks::buscar_task(&pool, &id).await.unwrap().unwrap().description.as_deref(), Some("Ofício."));
}

#[tokio::test]
async fn recusas() {
    let pool = banco("foco-recusa").await;
    let id = criar(&pool, "a", json!({})).await;
    assert_eq!(pedir(&pool, "nada", json!({ "quemFaz": "eu" })).await.0, 400);
    assert_eq!(pedir(&pool, &id, json!({ "fatal": true })).await.0, 400, "fatal pede prazo");
    assert_eq!(pedir(&pool, &id, json!([1])).await.0, 400);
}
