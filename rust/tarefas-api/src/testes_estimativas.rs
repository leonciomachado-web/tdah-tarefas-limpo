//! `GET /api/estimativas`, em banco temporário.

use serde_json::{Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::timeentries::{self, TimeEntryNova};
use tarefas_dados::{SqlitePool, tasks};

use crate::estimativas;
use crate::testes_agora::{banco, criar};

async fn contador(pool: &SqlitePool, id: &str, min: i64, motivo: Option<&str>) {
    let e = TimeEntryNova {
        task_id: id.into(),
        started_at: Ms(1_000_000),
        ended_at: motivo.map(|_| Ms(1_000_000 + min * 60_000)),
        end_reason: motivo.map(Into::into),
    };
    timeentries::criar(pool, e).await.unwrap();
}

async fn feita(pool: &SqlitePool, area: &str, previsto: i64, real: i64) -> String {
    let id = criar(pool, "t", json!({ "estimateMin": previsto, "status": "done" })).await;
    sqlx::query(r#"UPDATE "Task" SET "workspace" = ? WHERE "id" = ?"#).bind(area).bind(&id).execute(pool).await.unwrap();
    contador(pool, &id, real, Some("executada")).await;
    id
}

async fn ver(pool: &SqlitePool) -> Value {
    estimativas::montar(pool).await.unwrap()
}

#[tokio::test]
async fn banco_vazio_e_poucas_medidas_nao_dizem_nada() {
    let pool = banco("estimativas-vazio").await;
    let v = ver(&pool).await;
    assert_eq!((&v["geral"]["medidas"], &v["geral"]["razao"], &v["tarefas"]), (&json!(0), &json!(null), &json!([])));
    for _ in 0..4 {
        feita(&pool, "financas", 30, 60).await;
    }
    let v = ver(&pool).await;
    assert_eq!((&v["geral"]["medidas"], &v["geral"]["razao"], &v["areas"][0]["razao"]), (&json!(4), &json!(null), &json!(null)));
}

#[tokio::test]
async fn mediana_por_area_so_com_o_que_foi_medido() {
    let pool = banco("estimativas-mediana").await;
    for real in [30, 45, 50, 60, 600] {
        feita(&pool, "financas", 30, real).await;
    }
    let outra = feita(&pool, "pessoal", 60, 20).await;
    // Fora da conta: corte, fim de conversa, adiada e contador aberto.
    contador(&pool, &outra, 360, Some("corte_automatico")).await;
    contador(&pool, &outra, 90, Some("sessao_encerrada")).await;
    contador(&pool, &outra, 90, Some("adiada")).await;
    contador(&pool, &outra, 0, None).await;
    contador(&pool, &outra, 5, Some("pausada")).await;
    contador(&pool, &outra, 5, Some("trocou")).await;

    // Também fora: sem previsão, sem concluir, só presumido, repetida e "Não vou fazer".
    for campos in [json!({ "status": "done" }), json!({ "estimateMin": 30 })] {
        let id = criar(&pool, "fora", campos).await;
        contador(&pool, &id, 30, Some("executada")).await;
    }
    let id = criar(&pool, "esquecida", json!({ "estimateMin": 30, "status": "done" })).await;
    contador(&pool, &id, 360, Some("corte_automatico")).await;
    let campos = json!({ "estimateMin": 30, "status": "done", "frequency": "daily", "everyX": 1, "startDate": "2026-09-01" });
    let id = criar(&pool, "repete", campos).await;
    contador(&pool, &id, 30, Some("executada")).await;
    let id = feita(&pool, "financas", 30, 1).await;
    tasks::criar_evento(&pool, &id, "desistiu", None, Some("done"), "ui").await.unwrap();

    // Desistiu, desfez e depois concluiu de verdade: volta a medir.
    sqlx::query(r#"UPDATE "Task" SET "completedAt" = (SELECT max("createdAt") + 1 FROM "TaskEvento") WHERE "id" = ?"#)
        .bind(&outra)
        .execute(&pool)
        .await
        .unwrap();
    tasks::criar_evento(&pool, &outra, "desistiu", None, None, "ui").await.unwrap();
    sqlx::query(r#"UPDATE "TaskEvento" SET "createdAt" = 5 WHERE "taskId" = ? AND "campo" = 'desistiu'"#).bind(&outra).execute(&pool).await.unwrap();

    let v = ver(&pool).await;
    assert_eq!(v["geral"]["medidas"], 6);
    assert_eq!((&v["areas"][0]["area"], &v["areas"][0]["medidas"], &v["areas"][0]["razao"]), (&json!("financas"), &json!(5), &json!(50.0 / 30.0)));
    assert_eq!((&v["areas"][1]["medidas"], &v["areas"][1]["razao"]), (&json!(1), &json!(null)));
    let t = v["tarefas"].as_array().unwrap().iter().find(|t| t["workspace"] == "pessoal").unwrap();
    assert_eq!((&t["previstoMin"], &t["realMin"]), (&json!(60), &json!(30)), "20 + 5 + 5");
}
