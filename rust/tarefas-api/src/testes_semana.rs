//! `GET /api/semana`, em banco temporário e sem rede. Dia livre padrão: 480 min.

use axum::body::to_bytes;
use serde_json::{Value, json};
use tarefas_dados::{SqlitePool, ocorrencias};

use crate::semana;
use crate::testes_agora::{banco, criar};

const HOJE: &str = "2026-09-16"; // quarta-feira
const ONTEM: &str = "2026-09-15";
const QUI: &str = "2026-09-17";
const SEX: &str = "2026-09-18";
const SAB: &str = "2026-09-19";
const SEG: &str = "2026-09-21";
const TER: &str = "2026-09-22";

async fn ver(pool: &SqlitePool) -> Value {
    semana::montar(pool, HOJE, HOJE).await.unwrap()
}

fn titulos(v: &Value) -> Vec<&str> {
    v.as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect()
}

/// `titulo>dia` de cada mudança proposta.
fn mudancas(v: &Value) -> Vec<String> {
    v["aliviar"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| format!("{}>{}", m["title"].as_str().unwrap(), m["para"].as_str().unwrap()))
        .collect()
}

async fn no_dia(pool: &SqlitePool, titulo: &str, dia: &str, min: i64) -> String {
    criar(pool, titulo, json!({"plannedFor": dia, "estimateMin": min})).await
}

#[tokio::test]
async fn sete_dias_na_ordem_prazo_hora_e_resto() {
    let pool = banco("semana-ordem").await;
    criar(&pool, "solta a", json!({"plannedFor": HOJE})).await;
    criar(&pool, "14h", json!({"plannedFor": HOJE, "plannedTime": "14:00"})).await;
    criar(&pool, "9h", json!({"plannedFor": HOJE, "plannedTime": "09:00"})).await;
    criar(&pool, "solta b", json!({"plannedFor": HOJE})).await;
    criar(&pool, "prazo do dia", json!({"deadline": HOJE, "deadlineTime": "18:00"})).await;

    let v = ver(&pool).await;
    assert_eq!((&v["hoje"], &v["de"], &v["ate"]), (&json!(HOJE), &json!(HOJE), &json!(TER)));
    let dias = v["dias"].as_array().unwrap();
    assert_eq!(dias.len(), 7);
    assert_eq!(dias[6]["data"], TER);
    assert_eq!(titulos(&dias[0]["tarefas"]), ["prazo do dia", "9h", "14h", "solta a", "solta b"]);
    // Com hora sai do dia livre; o resto conta 30 min sem estimativa.
    assert_eq!((&dias[0]["cargaMin"], &dias[0]["capacidadeMin"], &dias[0]["percentual"]), (&json!(90), &json!(420), &json!(21)));
}

#[tokio::test]
async fn prazo_do_dia_marcada_para_outro() {
    let pool = banco("semana-prazos").await;
    criar(&pool, "antes do prazo", json!({"plannedFor": HOJE, "deadline": QUI})).await;
    criar(&pool, "sem dia", json!({"deadline": QUI})).await;
    criar(&pool, "no dia", json!({"plannedFor": QUI, "deadline": QUI})).await;
    criar(&pool, "feita", json!({"plannedFor": HOJE, "deadline": QUI, "status": "done"})).await;
    let v = ver(&pool).await;
    assert_eq!(titulos(&v["dias"][1]["prazos"]), ["antes do prazo"]);
    assert_eq!(titulos(&v["dias"][1]["tarefas"]), ["sem dia", "no dia"]);
}

#[tokio::test]
async fn recorrente_concluida_no_dia_sai_so_daquele_dia() {
    let pool = banco("semana-recorrente").await;
    let id = criar(&pool, "r", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01", "deadline": HOJE, "estimateMin": 60})).await;
    ocorrencias::registrar(&pool, &id, HOJE, true, Some(true), None).await.unwrap();
    let v = ver(&pool).await;
    assert_eq!((titulos(&v["dias"][0]["tarefas"]).len(), &v["dias"][0]["cargaMin"]), (0, &json!(0)));
    assert_eq!(titulos(&v["dias"][1]["tarefas"]), ["r"]);
}

#[tokio::test]
async fn repeticao_feita_e_sobreposta_nao_devolve_tempo_ocupado() {
    let pool = banco("semana-sobreposta").await;
    let id = criar(&pool, "r", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01", "deadline": HOJE, "plannedTime": "10:00", "estimateMin": 60})).await;
    criar(&pool, "reuniao", json!({"plannedFor": HOJE, "plannedTime": "10:00", "estimateMin": 60})).await;
    assert_eq!(ver(&pool).await["dias"][0]["capacidadeMin"], 420, "as duas ocupam a mesma hora");
    ocorrencias::registrar(&pool, &id, HOJE, true, Some(true), None).await.unwrap();
    let v = ver(&pool).await;
    assert_eq!(titulos(&v["dias"][0]["tarefas"]), ["reuniao"]);
    assert_eq!(v["dias"][0]["capacidadeMin"], 420, "a reunião segue ocupando a hora");
}

#[tokio::test]
async fn atrasadas_sem_data_e_esperando() {
    let pool = banco("semana-blocos").await;
    criar(&pool, "atrasada", json!({"plannedFor": ONTEM})).await;
    criar(&pool, "prazo vencido", json!({"deadline": "2026-09-01"})).await;
    criar(&pool, "replanejada", json!({"plannedFor": QUI, "deadline": ONTEM})).await;
    criar(&pool, "repete", json!({"frequency": "daily", "deadline": ONTEM})).await;
    criar(&pool, "espera", json!({"plannedFor": ONTEM, "status": "waiting"})).await;
    let dep = criar(&pool, "dependencia", json!({"plannedFor": QUI})).await;
    criar(&pool, "bloqueada", json!({"dependsOnId": dep})).await;
    criar(&pool, "solta", json!({})).await;
    criar(&pool, "feita", json!({"plannedFor": ONTEM, "status": "done"})).await;
    let v = ver(&pool).await;
    assert_eq!(titulos(&v["atrasadas"]), ["prazo vencido", "atrasada"]);
    assert_eq!(titulos(&v["semData"]), ["solta"]);
    assert_eq!(titulos(&v["esperando"]), ["espera", "bloqueada"]);
}

#[tokio::test]
async fn aliviar_tira_do_fim_para_o_primeiro_dia_util_com_folga() {
    let pool = banco("semana-aliviar").await;
    no_dia(&pool, "a", HOJE, 300).await;
    no_dia(&pool, "b", HOJE, 120).await;
    no_dia(&pool, "c", HOJE, 120).await;
    no_dia(&pool, "cheia", QUI, 400).await;
    let v = ver(&pool).await;
    assert_eq!(mudancas(&v), [format!("c>{SEX}")], "quinta não tem folga; para quando couber");
    assert_eq!((&v["aliviar"][0]["de"], v["aliviar"][0]["id"].is_string()), (&json!(HOJE), true));
}

#[tokio::test]
async fn aliviar_pula_fim_de_semana_e_nao_enche_o_destino() {
    let pool = banco("semana-fds").await;
    no_dia(&pool, "a", SEX, 480).await;
    no_dia(&pool, "b", SEX, 300).await;
    no_dia(&pool, "c", SEX, 300).await;
    let v = ver(&pool).await;
    assert_eq!(mudancas(&v), [format!("c>{SEG}"), format!("b>{TER}")]);
    assert!(!mudancas(&v).iter().any(|m| m.ends_with(SAB)));
}

#[tokio::test]
async fn aliviar_nao_mexe_em_quem_nao_pode() {
    let pool = banco("semana-fixas").await;
    criar(&pool, "prazo no dia", json!({"plannedFor": HOJE, "deadline": HOJE, "estimateMin": 100})).await;
    criar(&pool, "prazo vencido", json!({"plannedFor": HOJE, "deadline": ONTEM, "estimateMin": 100})).await;
    criar(&pool, "com hora", json!({"plannedFor": HOJE, "plannedTime": "10:00", "estimateMin": 100})).await;
    criar(&pool, "repete", json!({"frequency": "daily", "everyX": 100, "startDate": HOJE, "estimateMin": 100})).await;
    criar(&pool, "fazendo", json!({"plannedFor": HOJE, "status": "doing", "estimateMin": 100})).await;
    criar(&pool, "espera", json!({"plannedFor": HOJE, "status": "waiting", "estimateMin": 100})).await;
    tarefas_dados::ics::definir_url(&pool, "http://127.0.0.1:9/c.ics").await.unwrap();
    let cache = json!({"de": HOJE, "ate": TER,
        "eventos": [{"inicio": "2026-09-16T00:00", "fim": "2026-09-17T00:00", "titulo": "feriado"}]});
    tarefas_dados::ics::gravar_eventos(&pool, &cache.to_string()).await.unwrap();
    no_dia(&pool, "grande", HOJE, 300).await;
    criar(&pool, "prazo na quinta", json!({"plannedFor": HOJE, "deadline": QUI, "estimateMin": 60})).await;
    criar(&pool, "fatal", json!({"plannedFor": HOJE, "deadline": SEX, "description": "x\n#fatal", "estimateMin": 60})).await;
    let real = criar(&pool, "prazo de fora", json!({"plannedFor": HOJE, "deadline": SEX, "estimateMin": 60})).await;
    let campos = crate::foco::ler(json!({ "prazoTipo": "real" }).as_object().unwrap()).unwrap();
    crate::foco::gravar(&pool, &real, campos, "ui").await.unwrap();
    let v = ver(&pool).await;
    assert_eq!(mudancas(&v), [format!("prazo na quinta>{QUI}"), format!("grande>{QUI}")], "no dia do prazo pode");
}

#[tokio::test]
async fn aliviar_sem_lugar_dentro_do_prazo_fica_onde_esta() {
    let pool = banco("semana-sem-lugar").await;
    no_dia(&pool, "a", HOJE, 450).await;
    criar(&pool, "com prazo", json!({"plannedFor": HOJE, "deadline": QUI, "estimateMin": 60})).await;
    no_dia(&pool, "cheia", QUI, 480).await;
    let v = ver(&pool).await;
    assert_eq!(mudancas(&v), [format!("a>{SEX}")], "a do fim não cabe no prazo; sai a anterior");
}

#[tokio::test]
async fn aliviar_ignora_dias_antes_de_hoje_e_data_ruim_e_recusada() {
    let pool = banco("semana-passado").await;
    no_dia(&pool, "a", ONTEM, 900).await;
    let v = semana::montar(&pool, ONTEM, HOJE).await.unwrap();
    assert!(mudancas(&v).is_empty());
    for ruim in ["", "2026-13-01", "ontem", "2026-9-1"] {
        let r = semana::get(&pool, Some(&format!("de={ruim}"))).await;
        assert_eq!(r.status().as_u16(), 400, "{ruim}");
        to_bytes(r.into_body(), usize::MAX).await.unwrap();
    }
    assert_eq!(semana::get(&pool, None).await.status().as_u16(), 200);
}

#[tokio::test]
async fn horizonte_em_seis_semanas_de_segunda_a_domingo() {
    let pool = banco("semana-horizonte").await;
    no_dia(&pool, "passada", "2026-09-14", 900).await;
    no_dia(&pool, "cheia", HOJE, 500).await;
    no_dia(&pool, "outra semana", SEG, 120).await;
    criar(&pool, "sem estimativa", json!({"plannedFor": SEG})).await;
    criar(&pool, "diária", json!({"frequency": "daily", "everyX": 1, "startDate": "2026-10-24", "estimateMin": 10})).await;
    criar(&pool, "vence sem marca", json!({"deadline": "2026-09-23"})).await;
    criar(&pool, "fatal", json!({"deadline": "2026-09-24", "description": "#fatal"})).await;
    criar(&pool, "fatal feita", json!({"deadline": "2026-09-24", "description": "#fatal", "status": "done"})).await;
    criar(&pool, "fatal longe", json!({"deadline": "2026-10-26", "description": "#fatal"})).await;

    // Olhar outra semana não muda o horizonte.
    let v = semana::montar(&pool, "2027-03-01", HOJE).await.unwrap();
    let h = v["horizonte"].as_array().unwrap();
    assert_eq!(h.len(), 6);
    assert_eq!((&h[0]["de"], &h[0]["ate"], &h[5]["ate"]), (&json!("2026-09-14"), &json!("2026-09-20"), &json!("2026-10-25")));
    assert_eq!(h[0]["cargaMin"], 500, "o dia que passou não conta");
    assert_eq!(h[0]["acima"], json!([{"data": HOJE, "min": 20}]));
    assert_eq!((&h[1]["cargaMin"], &h[1]["acima"]), (&json!(210), &json!([])), "120 + 30 + 30 da tarefa só com prazo + 30 da fatal");
    assert_eq!(titulos(&h[1]["fatais"]), ["fatal"]);
    assert_eq!(h[5]["cargaMin"], 20, "a diária começa no sábado da última semana");
    assert_eq!(h[2]["fatais"], json!([]));
}

#[tokio::test]
async fn horizonte_tira_a_repeticao_ja_feita() {
    let pool = banco("semana-horizonte-feita").await;
    let id = criar(&pool, "r", json!({"frequency": "daily", "everyX": 1, "startDate": HOJE, "estimateMin": 60})).await;
    ocorrencias::registrar(&pool, &id, QUI, true, Some(true), None).await.unwrap();
    assert_eq!(ver(&pool).await["horizonte"][0]["cargaMin"], 4 * 60, "de quarta a domingo, menos a quinta");
}
