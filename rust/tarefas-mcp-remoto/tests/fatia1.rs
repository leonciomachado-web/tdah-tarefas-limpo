//! Fatia 1: ferramentas e HTTP sobre um banco temporário montado das migrações reais do Prisma.
//! Nunca toca o banco real. O verificador de token é um falso que aceita "tok".

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use tarefas_mcp_remoto::config::{STATUSES, WORKSPACES};
use tarefas_mcp_remoto::ferramentas::Contexto;
use tarefas_mcp_remoto::http::{Estado, FuturoBool, VerificadorToken, rotas};

struct Falso;
impl VerificadorToken for Falso {
    fn verificar<'a>(&'a self, token: &'a str) -> FuturoBool<'a> {
        Box::pin(async move { token == "tok" })
    }
}

fn raiz() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

async fn banco_temporario(nome: &str) -> (sqlx::SqlitePool, PathBuf) {
    let mut dirs: Vec<_> = std::fs::read_dir(raiz().join("prisma").join("migrations"))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .map(|e| e.path())
        .collect();
    dirs.sort();
    let mut sql = String::new();
    for d in dirs {
        sql.push_str(&std::fs::read_to_string(d.join("migration.sql")).unwrap());
        sql.push('\n');
    }
    let caminho = std::env::temp_dir().join(format!("tarefas-mcp-remoto-{nome}-{}.db", std::process::id()));
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{ext}", caminho.display()));
    }
    std::fs::File::create(&caminho).unwrap();
    let escrita = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    sqlx::raw_sql(&sql).execute(&escrita).await.unwrap();
    (escrita, caminho)
}

async fn tarefa(p: &sqlx::SqlitePool, id: &str, ws: &str, status: &str, plan: Option<&str>, ordem: i64, criada: i64, desc: Option<&str>) {
    sqlx::query(
        r#"INSERT INTO "Task" ("id","title","description","workspace","status","order","plannedFor","createdAt","updatedAt","googleEventId")
           VALUES (?,?,?,?,?,?,?,?,?,'EVENTO-SECRETO')"#,
    )
    .bind(id)
    .bind(format!("Título {id}"))
    .bind(desc)
    .bind(ws)
    .bind(status)
    .bind(ordem)
    .bind(plan)
    .bind(criada)
    .bind(criada)
    .execute(p)
    .await
    .unwrap();
}

async fn subir(pool: sqlx::SqlitePool, permitidos: &[&str]) -> String {
    let estado = Arc::new(Estado {
        ctx: Contexto { pool, permitidos: permitidos.iter().map(|s| (*s).to_string()).collect() },
        hosts: vec!["localhost".into(), "127.0.0.1".into(), "[::1]".into()],
        url_publica: "https://tarefas.exemplo.test".into(),
        verificador: Arc::new(Falso),
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let porta = l.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(l, rotas(estado)).await.unwrap() });
    format!("http://127.0.0.1:{porta}")
}

async fn rpc(base: &str, corpo: Value) -> Value {
    let r = reqwest::Client::new()
        .post(format!("{base}/mcp"))
        .header("authorization", "Bearer tok")
        .header("content-type", "application/json")
        .body(corpo.to_string())
        .send()
        .await
        .unwrap();
    serde_json::from_str(&r.text().await.unwrap()).unwrap()
}

async fn chamar(base: &str, nome: &str, args: Value) -> (bool, String) {
    let r = rpc(base, json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":nome,"arguments":args}})).await;
    let res = &r["result"];
    (res["isError"] == true, res["content"][0]["text"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn listas_conferem_com_o_ts() {
    let config = std::fs::read_to_string(raiz().join("lib").join("config.ts")).unwrap();
    let valid = std::fs::read_to_string(raiz().join("lib").join("validation.ts")).unwrap();
    for w in WORKSPACES {
        assert!(config.contains(&format!("\"{w}\"")) || config.contains(&format!("{w}:")), "workspace {w} sumiu do TS");
    }
    for s in STATUSES {
        assert!(valid.contains(&format!("\"{s}\"")), "status {s} sumiu do TS");
    }
}

#[tokio::test]
async fn ferramentas_e_paginacao() {
    let (p, caminho) = banco_temporario("ferr").await;
    // 7 abertas com datas variadas, 1 concluída, 1 de outro workspace.
    for i in 0..7 {
        let plan = if i == 5 { None } else { Some(format!("2026-12-{:02}", 10 + i)) };
        tarefa(&p, &format!("t{i}"), "produtos", "todo", plan.as_deref(), 0, 1_000 + i, Some("d".repeat(600).as_str())).await;
    }
    tarefa(&p, "feita", "produtos", "done", Some("2026-01-01"), 0, 5, None).await;
    tarefa(&p, "alheia", "financas", "todo", Some("2026-12-01"), 0, 6, None).await;
    drop(p);

    let leitura = tarefas_mcp_remoto::abrir_pool_leitura(caminho.to_str().unwrap()).await.unwrap();
    let base = subir(leitura.clone(), &["produtos"]).await;

    // Padrão: só abertas, do workspace permitido; sem googleEventId nem goalId; descrição cortada em 500.
    let (erro, txt) = chamar(&base, "listar_tarefas", json!({})).await;
    assert!(!erro);
    assert!(!txt.contains("EVENTO-SECRETO") && !txt.contains("goalId") && !txt.contains("googleEventId"));
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["total"], 7);
    assert_eq!(v["truncado"], false);
    let ids: Vec<&str> = v["tarefas"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap()).collect();
    // Datas 10,11,12,13,14,(sem data=t5),16 => t0..t4, t6, t5.
    assert_eq!(ids, ["t0", "t1", "t2", "t3", "t4", "t6", "t5"]);
    assert_eq!(v["tarefas"][0]["description"].as_str().unwrap().len(), 500);
    assert_eq!(v["tarefas"][0]["descriptionTruncada"], true);

    // Cursor: páginas de 3 reconstroem a lista inteira.
    let mut todas: Vec<String> = vec![];
    let mut cursor: Option<String> = None;
    for _ in 0..5 {
        let args = match &cursor {
            Some(c) => json!({"limite": 3, "cursor": c}),
            None => json!({"limite": 3}),
        };
        let (_, txt) = chamar(&base, "listar_tarefas", args).await;
        let v: Value = serde_json::from_str(&txt).unwrap();
        todas.extend(v["tarefas"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()));
        if v["truncado"] == true {
            cursor = Some(v["proximoCursor"].as_str().unwrap().to_string());
        } else {
            break;
        }
    }
    assert_eq!(todas, ids);

    // Status done explícito.
    let (_, txt) = chamar(&base, "listar_tarefas", json!({"status": "done"})).await;
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["tarefas"][0]["id"], "feita");

    // dueBefore filtra plannedFor.
    let (_, txt) = chamar(&base, "listar_tarefas", json!({"dueBefore": "2026-12-11"})).await;
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["total"], 2);

    // Workspace vetado, cursor inválido, argumento inválido.
    assert_eq!(chamar(&base, "listar_tarefas", json!({"workspace": "financas"})).await, (true, "Workspace não disponível neste conector.".into()));
    assert_eq!(chamar(&base, "listar_tarefas", json!({"cursor": "lixo"})).await, (true, "Cursor inválido. Peça a primeira página de novo, sem cursor.".into()));
    assert!(chamar(&base, "listar_tarefas", json!({"limite": 0})).await.0);
    assert!(chamar(&base, "listar_tarefas", json!({"status": "x"})).await.0);

    // ver_tarefa: própria, de outro workspace e inexistente.
    let (erro, txt) = chamar(&base, "ver_tarefa", json!({"id": "t0"})).await;
    assert!(!erro && txt.contains("\"id\":\"t0\""));
    assert_eq!(chamar(&base, "ver_tarefa", json!({"id": "alheia"})).await, (true, "Tarefa não encontrada.".into()));
    assert_eq!(chamar(&base, "ver_tarefa", json!({"id": "nao-existe"})).await, (true, "Tarefa não encontrada.".into()));

    // O pool de leitura recusa escrita.
    let r = sqlx::query(r#"UPDATE "Task" SET "title"='x'"#).execute(&leitura).await;
    assert!(r.is_err(), "pool de leitura aceitou escrita");
}

#[tokio::test]
async fn teto_de_caracteres_corta_e_aponta_cursor() {
    let (p, caminho) = banco_temporario("teto").await;
    let longa = "ç".repeat(4000);
    for i in 0..30 {
        tarefa(&p, &format!("l{i:02}"), "produtos", "todo", Some("2026-12-01"), i, 100 + i, Some(&longa)).await;
    }
    sqlx::query(r#"UPDATE "Task" SET "title"=?"#).bind(&longa).execute(&p).await.unwrap();
    drop(p);
    let leitura = tarefas_mcp_remoto::abrir_pool_leitura(caminho.to_str().unwrap()).await.unwrap();
    let base = subir(leitura, &["produtos"]).await;
    let (_, txt) = chamar(&base, "listar_tarefas", json!({"limite": 50})).await;
    assert!(txt.encode_utf16().count() <= 60_000);
    let v: Value = serde_json::from_str(&txt).unwrap();
    let n = v["retornadas"].as_u64().unwrap();
    assert!(n > 0 && n < 30, "retornadas={n}");
    assert_eq!(v["truncado"], true);
    assert!(v["proximoCursor"].is_string());
    // A próxima página continua exatamente depois.
    let (_, txt2) = chamar(&base, "listar_tarefas", json!({"limite": 50, "cursor": v["proximoCursor"]})).await;
    let v2: Value = serde_json::from_str(&txt2).unwrap();
    assert_eq!(v2["tarefas"][0]["id"], format!("l{n:02}"));
}

#[tokio::test]
async fn objetivos_em_arvore() {
    let (p, caminho) = banco_temporario("obj").await;
    for (id, pai, arq) in [("g1", None, 2), ("g2", Some("g1"), 0), ("g3", None, 0)] {
        sqlx::query(r#"INSERT INTO "Goal" ("id","title","status","parentGoalId","createdAt","updatedAt","concluidasArquivadas") VALUES (?,?,?,?,?,?,?)"#)
            .bind(id).bind(format!("Meta {id}")).bind("ativo").bind(pai).bind(1_i64).bind(1_i64).bind(arq)
            .execute(&p).await.unwrap();
    }
    tarefa(&p, "a", "produtos", "done", None, 0, 1, None).await;
    tarefa(&p, "b", "produtos", "todo", None, 0, 2, None).await;
    tarefa(&p, "c", "financas", "todo", None, 0, 3, None).await;
    for (t, g) in [("a", "g2"), ("b", "g2"), ("c", "g2")] {
        sqlx::query(r#"UPDATE "Task" SET "goalId"=? WHERE "id"=?"#).bind(g).bind(t).execute(&p).await.unwrap();
    }
    drop(p);
    let leitura = tarefas_mcp_remoto::abrir_pool_leitura(caminho.to_str().unwrap()).await.unwrap();
    let base = subir(leitura, &["produtos"]).await;
    let (erro, txt) = chamar(&base, "listar_objetivos", json!({})).await;
    assert!(!erro);
    let v: Value = serde_json::from_str(&txt).unwrap();
    let o = v["objetivos"].as_array().unwrap();
    let ids: Vec<&str> = o.iter().map(|g| g["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["g1", "g2", "g3"], "pré-ordem");
    // g2: 2 tarefas visíveis (a,b), 1 concluída. g1: 2 arquivadas + g2.
    assert_eq!((o[1]["totalTasks"].as_i64(), o[1]["tasksConcluidas"].as_i64()), (Some(2), Some(1)));
    assert_eq!((o[0]["totalTasks"].as_i64(), o[0]["tasksConcluidas"].as_i64()), (Some(4), Some(3)));
}

#[tokio::test]
async fn http_autenticacao_host_e_protocolo() {
    let (p, caminho) = banco_temporario("http").await;
    drop(p);
    let leitura = tarefas_mcp_remoto::abrir_pool_leitura(caminho.to_str().unwrap()).await.unwrap();
    let base = subir(leitura, &["produtos"]).await;
    let c = reqwest::Client::new();

    // Sem token: 401 com resource_metadata.
    let r = c.post(format!("{base}/mcp")).body("{}").send().await.unwrap();
    assert_eq!(r.status(), 401);
    let cab = r.headers()["www-authenticate"].to_str().unwrap().to_string();
    assert!(cab.starts_with("Bearer ") && cab.contains("resource_metadata=\"https://tarefas.exemplo.test/.well-known/oauth-protected-resource/mcp\""), "{cab}");
    // Token errado: invalid_token.
    let r = c.post(format!("{base}/mcp")).header("authorization", "Bearer errado").body("{}").send().await.unwrap();
    assert_eq!(r.status(), 401);
    assert!(r.headers()["www-authenticate"].to_str().unwrap().contains("error=\"invalid_token\""));
    // Host estranho: 403.
    let r = c.post(format!("{base}/mcp")).header("host", "evil.example").header("authorization", "Bearer tok").body("{}").send().await.unwrap();
    assert_eq!(r.status(), 403);
    // GET: 405 com Allow.
    let r = c.get(format!("{base}/mcp")).header("authorization", "Bearer tok").send().await.unwrap();
    assert_eq!(r.status(), 405);
    assert_eq!(r.headers()["allow"], "POST");
    // Outra rota: 404.
    let r = c.get(format!("{base}/x")).send().await.unwrap();
    assert_eq!(r.status(), 404);
    // JSON inválido: 400.
    let r = c.post(format!("{base}/mcp")).header("authorization", "Bearer tok").body("{").send().await.unwrap();
    assert_eq!(r.status(), 400);
    // Notificação: 202.
    let r = c.post(format!("{base}/mcp")).header("authorization", "Bearer tok").body(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).send().await.unwrap();
    assert_eq!(r.status(), 202);

    // initialize ecoa versão conhecida e cai para a padrão.
    let r = rpc(&base, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r["result"]["serverInfo"]["name"], "tarefas-remoto");
    let r = rpc(&base, json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}})).await;
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    // tools/list: 3 ferramentas, todas só de leitura.
    let r = rpc(&base, json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})).await;
    let nomes: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(nomes, ["listar_tarefas", "listar_objetivos", "ver_tarefa"]);
    // Método desconhecido e ferramenta desconhecida.
    let r = rpc(&base, json!({"jsonrpc":"2.0","id":4,"method":"x"})).await;
    assert_eq!(r["error"]["code"], -32601);
    let r = rpc(&base, json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"create_task","arguments":{}}})).await;
    assert_eq!(r["error"]["code"], -32602);
    // Lote.
    let r = rpc(&base, json!([{"jsonrpc":"2.0","id":6,"method":"ping"},{"jsonrpc":"2.0","id":7,"method":"ping"}])).await;
    assert_eq!(r.as_array().unwrap().len(), 2);
}
