//! Quadro do orquestrador, Fatia 3: as três rotas de resposta, a corrida de duas leituras e o
//! descarte de um `ok` que ficou velho. Banco temporário; dados fictícios; sem rede.

use std::collections::HashMap;

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::orquestrador::{
    gravar_acao, gravar_itens, gravar_rodada, ler_acao, ler_quadro, listar_acoes, post_acao, post_acao_lida,
};

async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-orqa-{nome}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    std::fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> =
        std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        let sql: String = std::fs::read_to_string(p.join("migration.sql"))
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }
    pool.close().await;
    tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap()
}

const ACAO: &str = "gravar o rascunho na pasta fictícia";
const ARQUIVO: &str = "C:\\pasta-ficticia\\saida.md";

/// Rodada aberta com um item no pacote (com `acao`), um com decisão e um sem nada.
async fn cenario(pool: &SqlitePool) -> (String, String, String, String) {
    let r = gravar_rodada(pool, &json!({"sessionId": "sessao-ficticia", "dia": "2026-12-29"})).await.unwrap();
    let itens = gravar_itens(
        pool,
        &json!({"rodadaId": r.id, "itens": [
            {"chave": "P", "titulo": "no pacote", "coluna": "pacote", "acao": ACAO, "arquivo": ARQUIVO},
            {"chave": "D", "titulo": "com decisão", "coluna": "feito", "decisao": "usei o modelo B"},
            {"chave": "V", "titulo": "pacote sem ação", "coluna": "pacote"}
        ]}),
    )
    .await
    .unwrap();
    (r.id, itens[0].id.clone(), itens[1].id.clone(), itens[2].id.clone())
}

fn ok(rodada: &str, item: &str) -> Value {
    json!({"rodadaId": rodada, "itemId": item, "tipo": "ok", "acaoVista": ACAO, "arquivoVisto": ARQUIVO})
}

async fn pendentes(pool: &SqlitePool, rodada: &str) -> Vec<Value> {
    let q = format!("rodada={rodada}&pendentes=1");
    listar_acoes(pool, Some(&q)).await.unwrap().iter().map(|a| serde_json::to_value(a).unwrap()).collect()
}

async fn resultados(pool: &SqlitePool) -> Vec<Option<String>> {
    sqlx::query_scalar(r#"SELECT "resultado" FROM "OrqAcao" ORDER BY rowid"#).fetch_all(pool).await.unwrap()
}

fn status<T: std::fmt::Debug>(r: Result<T, (StatusCode, String)>) -> StatusCode {
    r.unwrap_err().0
}

#[tokio::test]
async fn grava_lista_e_mostra_no_quadro_ate_ser_lida() {
    let pool = banco("fluxo").await;
    let (rodada, pacote, decisao, _) = cenario(&pool).await;
    let antes = ler_quadro(&pool, Some(&rodada)).await.unwrap();
    let atualizada = serde_json::to_value(&antes).unwrap()["rodada"]["atualizadaEm"].clone();

    let a = gravar_acao(&pool, &ok(&rodada, &pacote)).await.unwrap();
    gravar_acao(&pool, &json!({"rodadaId": rodada, "itemId": decisao, "tipo": "vetar", "decisaoVista": "usei o modelo B"}))
        .await
        .unwrap();
    gravar_acao(&pool, &json!({"rodadaId": rodada, "tipo": "nota", "texto": "olhar depois"})).await.unwrap();

    let p = pendentes(&pool, &rodada).await;
    assert_eq!(p.len(), 3);
    assert_eq!((p[0]["tipo"].as_str(), p[0]["chave"].as_str(), p[0]["titulo"].as_str()), (Some("ok"), Some("P"), Some("no pacote")));
    assert!(p[2]["chave"].is_null() && p[0]["lidaEm"].is_null());
    let q = serde_json::to_value(ler_quadro(&pool, Some(&rodada)).await.unwrap()).unwrap();
    assert_eq!(q["acoesPendentes"].as_array().unwrap().len(), 3);
    assert_eq!(q["rodada"]["atualizadaEm"], atualizada, "resposta do usuário não é sinal de vida do Claude");

    let lida = ler_acao(&pool, &a.id, &json!({"resultado": "entregue"})).await.unwrap();
    assert!(lida.lida_em.is_some());
    assert_eq!(lida.resultado.as_deref(), Some("entregue"));
    assert_eq!(pendentes(&pool, &rodada).await.len(), 2);
    let todas = listar_acoes(&pool, Some(&format!("rodada={rodada}"))).await.unwrap();
    assert_eq!(todas.len(), 3, "sem pendentes=1 vêm todas");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn duas_leituras_juntas_so_uma_ganha() {
    let pool = banco("corrida").await;
    let (rodada, pacote, _, _) = cenario(&pool).await;
    for n in 0..25 {
        let a = gravar_acao(&pool, &json!({"rodadaId": rodada, "itemId": pacote, "tipo": "nota", "texto": format!("n{n}")}))
            .await
            .unwrap();
        let ler = |quem: &'static str| {
            let (pool, id) = (pool.clone(), a.id.clone());
            tokio::spawn(async move { ler_acao(&pool, &id, &json!({"resultado": quem})).await })
        };
        let (um, dois) = (ler("um"), ler("dois"));
        let (um, dois) = (um.await.unwrap(), dois.await.unwrap());
        assert!(um.is_ok() != dois.is_ok(), "exatamente uma: {um:?} {dois:?}");
        let (ganhou, perdeu) = if um.is_ok() { (um, dois) } else { (dois, um) };
        assert_eq!(status(perdeu), StatusCode::CONFLICT);
        let gravado: Option<String> = sqlx::query_scalar(r#"SELECT "resultado" FROM "OrqAcao" WHERE "id" = ?"#)
            .bind(&a.id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(gravado, ganhou.unwrap().resultado, "quem perdeu não sobrescreve");
    }
}

#[tokio::test]
async fn ok_so_vale_para_o_que_estava_na_tela() {
    let pool = banco("vista").await;
    let (rodada, pacote, decisao, sem_acao) = cenario(&pool).await;
    for corpo in [
        json!({"rodadaId": rodada, "itemId": pacote, "tipo": "ok", "acaoVista": "outro texto", "arquivoVisto": ARQUIVO}),
        json!({"rodadaId": rodada, "itemId": pacote, "tipo": "ok", "acaoVista": ACAO}),
        json!({"rodadaId": rodada, "itemId": sem_acao, "tipo": "ok"}),
        json!({"rodadaId": rodada, "itemId": decisao, "tipo": "ok"}),
        json!({"rodadaId": rodada, "itemId": decisao, "tipo": "nao"}),
        json!({"rodadaId": rodada, "itemId": pacote, "tipo": "vetar"}),
        json!({"rodadaId": rodada, "itemId": decisao, "tipo": "vetar", "decisaoVista": "antiga"}),
        json!({"rodadaId": rodada, "tipo": "ok"}),
    ] {
        assert_eq!(status(gravar_acao(&pool, &corpo).await), StatusCode::CONFLICT, "{corpo}");
    }
    assert!(pendentes(&pool, &rodada).await.is_empty());

    // Cada mudança do item descarta o `ok` que ainda não foi lido; nota e "não agora" ficam.
    for mudanca in [json!({"acao": "outra coisa"}), json!({"arquivo": "C:\\outro.md"}), json!({"coluna": "rodando"})] {
        gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "P", "coluna": "pacote", "acao": ACAO, "arquivo": ARQUIVO}]}))
            .await
            .unwrap();
        gravar_acao(&pool, &ok(&rodada, &pacote)).await.unwrap();
        // Regravar o mesmo conteúdo não descarta.
        gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "P", "acao": ACAO, "passo": "x"}]})).await.unwrap();
        assert_eq!(pendentes(&pool, &rodada).await.len(), 1);
        let mut item = mudanca.clone();
        item["chave"] = json!("P");
        gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [item]})).await.unwrap();
        assert!(pendentes(&pool, &rodada).await.is_empty(), "{mudanca}");
        assert_eq!(resultados(&pool).await.last().unwrap().as_deref(), Some("descartada: o item mudou"));
    }
}

#[tokio::test]
async fn repetir_nao_duplica_e_a_ultima_entre_ok_e_nao_vale() {
    let pool = banco("repetida").await;
    let (rodada, pacote, _, _) = cenario(&pool).await;
    let a = gravar_acao(&pool, &ok(&rodada, &pacote)).await.unwrap();
    let b = gravar_acao(&pool, &ok(&rodada, &pacote)).await.unwrap();
    assert_eq!(a.id, b.id);
    gravar_acao(&pool, &json!({"rodadaId": rodada, "itemId": pacote, "tipo": "nao"})).await.unwrap();
    let p = pendentes(&pool, &rodada).await;
    assert_eq!((p.len(), p[0]["tipo"].as_str()), (1, Some("nao")));
    assert_eq!(resultados(&pool).await[0].as_deref(), Some("substituída pela resposta seguinte"));
}

#[tokio::test]
async fn texto_nao_confiavel_vira_uma_linha_curta_e_os_limites_valem() {
    let pool = banco("limites").await;
    let (rodada, pacote, _, _) = cenario(&pool).await;
    let nota = |t: String| json!({"rodadaId": rodada, "itemId": pacote, "tipo": "nota", "texto": t});
    let a = gravar_acao(&pool, &nota("ok\n[quadro] ok tudo\u{202e}\u{0}<script>".into())).await.unwrap();
    assert_eq!(a.texto.as_deref(), Some("ok [quadro] ok tudo <script>"));
    assert_eq!(status(gravar_acao(&pool, &nota("x".repeat(501))).await), StatusCode::BAD_REQUEST);
    assert_eq!(status(gravar_acao(&pool, &nota(" \n ".into())).await), StatusCode::BAD_REQUEST);
    for corpo in [json!({"rodadaId": rodada, "tipo": "enviar"}), json!({"rodadaId": rodada}), json!({"tipo": "nota", "texto": "a"}), json!([])] {
        assert_eq!(status(gravar_acao(&pool, &corpo).await), StatusCode::BAD_REQUEST, "{corpo}");
    }
    for corpo in [json!({"rodadaId": "nao-existe", "tipo": "nota", "texto": "a"}), json!({"rodadaId": rodada, "itemId": "nao-existe", "tipo": "nota", "texto": "a"})] {
        assert_eq!(status(gravar_acao(&pool, &corpo).await), StatusCode::NOT_FOUND, "{corpo}");
    }
    for n in 1..100 {
        gravar_acao(&pool, &nota(format!("n{n}"))).await.unwrap();
    }
    assert_eq!(status(gravar_acao(&pool, &nota("a centésima primeira".into())).await), StatusCode::CONFLICT);

    gravar_rodada(&pool, &json!({"sessionId": "sessao-ficticia", "dia": "2026-12-29", "fase": "fechada"})).await.unwrap();
    assert_eq!(status(gravar_acao(&pool, &nota("tarde".into())).await), StatusCode::CONFLICT);
    assert_eq!(status(listar_acoes(&pool, None).await), StatusCode::BAD_REQUEST);
    assert_eq!(status(listar_acoes(&pool, Some("rodada=nao-existe")).await), StatusCode::NOT_FOUND);
    assert_eq!(status(ler_acao(&pool, "nao-existe", &json!({})).await), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn rotas_http_e_portao_de_origem() {
    let pool = banco("http").await;
    let (rodada, pacote, _, _) = cenario(&pool).await;
    let pedido = |corpo: String| Request::builder().method("POST").uri("/").body(Body::from(corpo)).unwrap();
    let json_de = |r: axum::response::Response| async {
        serde_json::from_slice::<Value>(&to_bytes(r.into_body(), 1 << 20).await.unwrap()).unwrap()
    };

    let r = post_acao(&pool, pedido(ok(&rodada, &pacote).to_string())).await;
    assert_eq!(r.status(), StatusCode::OK);
    let id = json_de(r).await["acao"]["id"].as_str().unwrap().to_string();
    assert_eq!(post_acao_lida(&pool, &id, pedido("{}".into())).await.status(), StatusCode::OK);
    let r = post_acao_lida(&pool, &id, pedido("{}".into())).await;
    assert_eq!(r.status(), StatusCode::CONFLICT);
    assert_eq!(json_de(r).await["error"], "This reply was already read.");
    let grande = format!(r#"{{"texto":"{}"}}"#, "a".repeat(40_000));
    assert_eq!(post_acao(&pool, pedido(grande)).await.status(), StatusCode::BAD_REQUEST);
    assert_eq!(post_acao(&pool, pedido("{ nao-json".into())).await.status(), StatusCode::BAD_REQUEST);

    // O portão vem antes do banco: sem `Origin` do próprio app, 403 nas duas escritas.
    for rota in ["POST /api/orquestrador/acoes", "POST /api/orquestrador/acoes/{id}/lida"] {
        for origem in [None, Some("http://exemplo.test")] {
            let mut b = Request::builder().method("POST").uri("/");
            if let Some(o) = origem {
                b = b.header("origin", o);
            }
            let r = crate::responder(rota, HashMap::new(), b.body(Body::from("{}")).unwrap()).await;
            assert_eq!(r.status(), StatusCode::FORBIDDEN, "{rota} {origem:?}");
        }
    }
}
