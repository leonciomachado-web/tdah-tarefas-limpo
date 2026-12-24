//! As 3 dívidas da auditoria de comentários de 04/12/2026 (agenda e `plannedFor`), sem rede.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Map, Value, json};
use tarefas_dados::SqlitePool;
use tracing::Instrument;

use crate::{agenda, atualizar_tarefa_json, criar_tarefa_json};

/// Consultas do sqlx que citam `TaskOcorrencia`, feitas dentro do span `MEDICAO`.
static CONSULTAS: AtomicUsize = AtomicUsize::new(0);

/// O subscriber é global e os testes correm em paralelo: só conta o que roda dentro deste span.
/// O sqlx leva o span corrente de quem pediu a consulta até a thread do SQLite.
const MEDICAO: &str = "medicao_consultas";
const ID_MEDICAO: u64 = 2;
static META_MEDICAO: OnceLock<&'static tracing::Metadata<'static>> = OnceLock::new();

thread_local! {
    static DENTRO: Cell<usize> = const { Cell::new(0) };
}

struct Conta;

impl tracing::Subscriber for Conta {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, a: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        if a.metadata().name() != MEDICAO {
            return tracing::span::Id::from_u64(1);
        }
        META_MEDICAO.get_or_init(|| a.metadata());
        tracing::span::Id::from_u64(ID_MEDICAO)
    }
    fn current_span(&self) -> tracing_core::span::Current {
        match META_MEDICAO.get() {
            Some(m) if DENTRO.get() > 0 => tracing_core::span::Current::new(tracing::span::Id::from_u64(ID_MEDICAO), m),
            _ => tracing_core::span::Current::none(),
        }
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, evento: &tracing::Event<'_>) {
        struct Texto(String);
        impl tracing::field::Visit for Texto {
            fn record_debug(&mut self, _: &tracing::field::Field, v: &dyn std::fmt::Debug) {
                self.0.push_str(&format!("{v:?}"));
            }
        }
        let mut t = Texto(String::new());
        evento.record(&mut t);
        if DENTRO.get() > 0 && evento.metadata().target() == "sqlx::query" && t.0.contains("TaskOcorrencia") {
            CONSULTAS.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn enter(&self, id: &tracing::span::Id) {
        if id.into_u64() == ID_MEDICAO {
            DENTRO.set(DENTRO.get() + 1);
        }
    }
    fn exit(&self, id: &tracing::span::Id) {
        if id.into_u64() == ID_MEDICAO {
            DENTRO.set(DENTRO.get() - 1);
        }
    }
}

/// Banco temporário com o schema das migrações do Prisma.
async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-dividas-{nome}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    std::fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        let sql = std::fs::read_to_string(p.join("migration.sql")).unwrap();
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }
    pool
}

fn objeto(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

async fn criar(pool: &SqlitePool, corpo: Value) -> Result<String, String> {
    criar_tarefa_json(pool, &corpo, "ui").await.map(|t| {
        serde_json::from_str::<Value>(&t).unwrap()["id"].as_str().unwrap().to_string()
    })
}

async fn mudar(pool: &SqlitePool, id: &str, corpo: Value) -> Result<String, String> {
    atualizar_tarefa_json(pool, id, &objeto(corpo), "ui").await
}

async fn dias(pool: &SqlitePool, de: &str, ate: &str) -> Vec<Value> {
    let r = agenda::get(pool, Some(&format!("view=agenda&from={de}&to={ate}"))).await;
    let bytes = axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice::<Value>(&bytes).unwrap()["dias"].as_array().unwrap().clone()
}

fn titulos(dia: &Value) -> Vec<&str> {
    dia["tarefas"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn recorrente_nao_aceita_planned_for() {
    let pool = banco("trava").await;
    let ruim = criar(&pool, json!({"title": "a", "workspace": "pessoal", "frequency": "daily", "plannedFor": "2026-10-01"})).await;
    assert!(ruim.unwrap_err().contains("recorrente"), "POST com os dois");
    let total: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "Task""#).fetch_one(&pool).await.unwrap();
    assert_eq!(total, 0, "POST recusado não grava");

    let rec = criar(&pool, json!({"title": "r", "workspace": "pessoal", "frequency": "daily"})).await.unwrap();
    assert!(mudar(&pool, &rec, json!({"plannedFor": "2026-10-01"})).await.unwrap_err().contains("recorrente"));
    mudar(&pool, &rec, json!({"plannedFor": null, "title": "r2"})).await.unwrap();

    let avulsa = criar(&pool, json!({"title": "b", "workspace": "pessoal", "plannedFor": "2026-10-02"})).await.unwrap();
    assert!(mudar(&pool, &avulsa, json!({"frequency": "daily"})).await.is_err(), "virar recorrente com data");
    mudar(&pool, &avulsa, json!({"frequency": "daily", "plannedFor": null})).await.unwrap();

    // Linha antiga que já quebra a regra: editável e consertável.
    sqlx::query(r#"UPDATE "Task" SET "plannedFor" = '2026-10-03' WHERE "id" = ?"#).bind(&rec).execute(&pool).await.unwrap();
    mudar(&pool, &rec, json!({"title": "legada"})).await.unwrap();
    mudar(&pool, &rec, json!({"plannedFor": null})).await.unwrap();
}

#[tokio::test]
async fn ocorrencias_da_janela_em_uma_consulta() {
    tracing::subscriber::set_global_default(Conta).unwrap();
    let pool = banco("lote").await;
    let mut ids = Vec::new();
    for t in ["x", "y", "z"] {
        let corpo = json!({"title": t, "workspace": "pessoal", "frequency": "daily", "everyX": 1, "startDate": "2026-09-01"});
        ids.push(criar(&pool, corpo).await.unwrap());
    }
    tarefas_dados::ocorrencias::registrar(&pool, &ids[0], "2026-09-03", true, Some(true), None).await.unwrap();

    let semana = dias(&pool, "2026-09-01", "2026-09-07").instrument(tracing::info_span!(MEDICAO)).await;
    assert_eq!(CONSULTAS.load(Ordering::SeqCst), 1, "3 recorrentes x 7 dias");
    assert_eq!(semana.len(), 7);
    for d in &semana {
        let esperado: &[&str] = if d["data"] == "2026-09-03" { &["y", "z"] } else { &["x", "y", "z"] };
        assert_eq!(titulos(d), esperado, "{}", d["data"]);
    }
}

#[tokio::test]
async fn cache_ics_so_serve_a_janela_coberta() {
    let pool = banco("ics").await;
    // Endereço recusado pela busca: quando o cache não serve, o dia sai sem eventos externos.
    tarefas_dados::ics::definir_url(&pool, "http://127.0.0.1:9/c.ics").await.unwrap();
    let agosto = json!({"de": "2026-08-01", "ate": "2026-08-31",
        "eventos": [{"inicio": "2026-08-10T12:00", "fim": "2026-08-10T13:00", "titulo": "agosto"}]});
    tarefas_dados::ics::gravar_eventos(&pool, &agosto.to_string()).await.unwrap();
    assert_eq!(titulos(&dias(&pool, "2026-08-10", "2026-08-10").await[0]), ["agosto"], "janela contida");

    let outra = json!({"de": "2026-08-01", "ate": "2026-08-31",
        "eventos": [{"inicio": "2026-09-10T12:00", "fim": "2026-09-10T13:00", "titulo": "de outra janela"}]});
    tarefas_dados::ics::gravar_eventos(&pool, &outra.to_string()).await.unwrap();
    assert!(titulos(&dias(&pool, "2026-09-10", "2026-09-10").await[0]).is_empty(), "janela fora não usa o cache");

    let antigo = json!([{"inicio": "2026-08-10T12:00", "fim": "2026-08-10T13:00", "titulo": "antigo"}]);
    tarefas_dados::ics::gravar_eventos(&pool, &antigo.to_string()).await.unwrap();
    assert_eq!(titulos(&dias(&pool, "2026-08-10", "2026-08-10").await[0]), ["antigo"], "lista solta vale até o TTL");
}
