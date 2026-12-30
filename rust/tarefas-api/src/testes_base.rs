//! `GET /api/ficha/{id}`, `POST /api/lote-dia` e a marca `recorrente` da agenda.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::response::Response;
use serde_json::{Value, json};

use crate::testes_agora::{banco, criar};
use crate::{agenda, ficha, lote_dia};

async fn corpo(r: Response) -> (u16, Value) {
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap())
}

#[tokio::test]
async fn ficha_traz_as_ligacoes() {
    let pool = banco("ficha").await;
    let mae = criar(&pool, "mae", json!({})).await;
    let a = criar(&pool, "a", json!({"parentId": mae, "description": "resumo"})).await;
    let b = criar(&pool, "b", json!({"parentId": mae, "dependsOnId": a})).await;
    let (s, v) = corpo(ficha::get(&pool, &b).await).await;
    assert_eq!((s, &v["mae"]["title"], &v["depende"]["title"], &v["bloqueada"]), (200, &json!("mae"), &json!("a"), &json!(true)));
    let (_, v) = corpo(ficha::get(&pool, &mae).await).await;
    assert_eq!(v["filhas"].as_array().unwrap().len(), 2);
    let (_, v) = corpo(ficha::get(&pool, &a).await).await;
    assert_eq!((&v["libera"][0]["title"], &v["tarefa"]["description"], &v["pasta"]), (&json!("b"), &json!("resumo"), &json!("falta")));
    assert_eq!(corpo(ficha::get(&pool, "nada").await).await.0, 404);
}

#[tokio::test]
async fn lote_muda_o_dia_e_devolve_como_desfazer() {
    let pool = banco("lote-dia").await;
    let a = criar(&pool, "a", json!({"plannedFor": "2026-09-10"})).await;
    let b = criar(&pool, "b", json!({})).await;
    let r = criar(&pool, "r", json!({"frequency": "daily"})).await;
    let manda = |v: Value| { let pool = pool.clone(); async move { corpo(lote_dia::post(&pool, Request::new(Body::from(v.to_string()))).await).await } };
    let dia = |id: String| { let pool = pool.clone(); async move { tarefas_dados::tasks::buscar_task(&pool, &id).await.unwrap().unwrap().planned_for } };

    let (s, v) = manda(json!({"mudancas": [{"id": a, "plannedFor": "2026-09-16"}, {"id": b, "plannedFor": "2026-09-16"}]})).await;
    assert_eq!(s, 200);
    assert_eq!((dia(a.clone()).await.as_deref(), dia(b.clone()).await.as_deref()), (Some("2026-09-16"), Some("2026-09-16")));
    manda(json!({"mudancas": v["antes"]})).await;
    assert_eq!((dia(a.clone()).await.as_deref(), dia(b.clone()).await), (Some("2026-09-10"), None), "desfeito");

    for ruim in [json!({}), json!({"mudancas": []}), json!({"mudancas": [{"id": a}]}), json!({"mudancas": [{"id": a, "plannedFor": "2026-02-31"}]}),
        json!({"mudancas": [{"id": a, "plannedFor": "2026-09-20"}, {"id": "nada", "plannedFor": null}]}),
        json!({"mudancas": [{"id": a, "plannedFor": "2026-09-20"}, {"id": r, "plannedFor": "2026-09-20"}]})] {
        assert_eq!(manda(ruim.clone()).await.0, 400, "{ruim}");
    }
    assert_eq!(dia(a).await.as_deref(), Some("2026-09-10"), "lote recusado não grava nada");
}

#[tokio::test]
async fn recorrente_listada_pelo_prazo_vem_marcada() {
    let pool = banco("marca").await;
    criar(&pool, "r", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01", "deadline": "2026-09-16"})).await;
    assert_eq!(agenda::dia(&pool, "2026-09-16").await.unwrap()["tarefas"][0]["recorrente"], true);
}
