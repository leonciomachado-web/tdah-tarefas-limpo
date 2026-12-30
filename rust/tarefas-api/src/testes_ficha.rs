//! `GET /api/ficha/{id}`, `/api/settings/dia` e a repetição ligada e desligada, em banco temporário.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::SqlitePool;
use tarefas_dados::sessoes::{self, SessaoNova};
use tarefas_dados::worklog::{self, WorkLogNovo};

use crate::testes_agora::{banco, criar};
use crate::{atualizar_tarefa_json, ficha, preferencias};

async fn corpo(r: Response) -> (u16, Value) {
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap())
}

async fn registrar(pool: &SqlitePool, sessao: &str, resumo: Option<&str>) {
    let w = WorkLogNovo {
        session_id: sessao.into(),
        prompt_id: None,
        cwd: "x".into(),
        workspace: None,
        summary: resumo.map(Into::into),
        source: None,
    };
    worklog::criar(pool, w).await.unwrap();
    // A ordem é por instante: dois no mesmo milissegundo empatariam.
    tokio::time::sleep(std::time::Duration::from_millis(3)).await;
}

#[tokio::test]
async fn ficha_traz_foco_regra_e_os_tres_ultimos_do_claude() {
    let pool = banco("ficha-foco").await;
    let id = criar(&pool, "a", json!({ "description": "x\n#fatal", "deadline": "2026-12-30" })).await;
    let v = corpo(ficha::get(&pool, &id).await).await.1;
    assert_eq!((&v["foco"]["fatal"], &v["foco"]["quemFaz"], &v["handoff"]), (&json!(true), &json!(null), &json!(null)));
    assert_eq!((&v["doClaude"], &v["regra"]["frequency"]), (&json!([]), &json!(null)));

    let nova = SessaoNova {
        claude_session_id: "s1".into(),
        task_id: Some(id.clone()),
        titulo_janela: "t".into(),
        cwd: "x".into(),
        spawn_pid: None,
        boot_at: None,
    };
    sessoes::criar(&pool, nova).await.unwrap();
    let longo = "ação 😀 ".repeat(100);
    for resumo in [Some("um"), Some("dois"), None, Some("  "), Some("três"), Some(longo.as_str())] {
        registrar(&pool, "s1", resumo).await;
    }
    registrar(&pool, "outra", Some("de outra conversa")).await;
    let v = corpo(ficha::get(&pool, &id).await).await.1;
    let claude = v["doClaude"].as_array().unwrap();
    assert_eq!(claude.len(), 3);
    assert_eq!(claude[0]["resumo"].as_str().unwrap().chars().count(), 280);
    assert_eq!((&claude[1]["resumo"], &claude[2]["resumo"]), (&json!("três"), &json!("dois")));
    assert!(claude[0]["data"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn repeticao_liga_e_desliga_num_pedido_so() {
    let pool = banco("ficha-repete").await;
    let id = criar(&pool, "a", json!({ "plannedFor": "2026-12-28" })).await;
    let mudar = async |campos: Value| {
        let m: Map<String, Value> = campos.as_object().unwrap().clone();
        atualizar_tarefa_json(&pool, &id, &m, "ui").await.map(|t| serde_json::from_str::<Value>(&t).unwrap())
    };
    let liga = json!({ "frequency": "weekly", "everyX": 1, "startDate": "2026-12-28", "repeatDays": "[\"ter\",\"qui\"]", "plannedFor": null });
    let t = mudar(liga.clone()).await.unwrap();
    assert_eq!((&t["frequency"], &t["plannedFor"]), (&json!("weekly"), &json!(null)));
    let desliga = json!({ "frequency": null, "everyX": null, "startDate": null, "repeatDays": null, "plannedFor": "2026-12-28" });
    let t = mudar(desliga).await.unwrap();
    assert_eq!((&t["frequency"], &t["repeatDays"], &t["plannedFor"]), (&json!(null), &json!(null), &json!("2026-12-28")));
    assert!(mudar(liga.clone()).await.is_ok() && mudar(liga).await.is_ok(), "pedido repetido não quebra");
}

#[tokio::test]
async fn horario_do_dia_confere_e_devolve_o_antes() {
    let pool = banco("ficha-horario").await;
    let pedir = async |c: Value| corpo(preferencias::patch(&pool, Request::new(Body::from(c.to_string()))).await).await;
    let original = corpo(preferencias::get(&pool).await).await.1;
    let (s, v) = pedir(json!({ "workStart": "09:15", "workEnd": "17:00", "lunchMin": 0 })).await;
    assert_eq!((s, &v["workStart"], &v["lunchMin"]), (200, &json!("09:15"), &json!(0)));
    assert_eq!(v["antes"], original);
    for ruim in [
        json!({ "workStart": "9:15" }),
        json!({ "workStart": "24:00" }),
        json!({ "workStart": " 9:15" }),
        json!({ "workStart": "17:00" }),
        json!({ "workEnd": "09:15" }),
        json!({ "lunchMin": 241 }),
        json!({ "lunchMin": -1 }),
        json!({ "lunchMin": 1.5 }),
        json!({ "lunchMin": null }),
        json!([]),
    ] {
        assert_eq!(pedir(ruim.clone()).await.0, 400, "{ruim}");
    }
    let (s, _) = pedir(v["antes"].clone()).await;
    assert_eq!((s, corpo(preferencias::get(&pool).await).await.1), (200, original), "desfazer volta tudo");
}
