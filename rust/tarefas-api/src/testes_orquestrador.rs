//! Quadro do orquestrador (Fatia 1): upsert de rodada e de itens, evento por mudança de coluna,
//! validação, junção com `Task` e GET sem escrita. Banco temporário com todas as migrações; dados
//! fictícios; sem rede.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::StatusCode;
use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::orquestrador::{
    gravar_evento, gravar_itens, gravar_rodada, ler_quadro, listar_rodadas, post_itens, post_rodada,
};

async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-orq-{nome}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    std::fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> =
        std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        // Sem as linhas de comentário: o `raw_sql` do sqlx descarta o ALTER que vem depois delas.
        let sql: String = std::fs::read_to_string(p.join("migration.sql"))
            .unwrap()
            .lines()
            .filter(|l| !l.trim_start().starts_with("--"))
            .collect::<Vec<_>>()
            .join("\n");
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }
    // Pool novo: as conexões que rodaram as migrações guardam o schema antigo.
    pool.close().await;
    tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap()
}

async fn nova_rodada(pool: &SqlitePool) -> String {
    let r = gravar_rodada(pool, &json!({"sessionId": "sessao-ficticia-1", "dia": "2026-12-18"})).await.unwrap();
    r.id
}

async fn contar(pool: &SqlitePool, tabela: &str) -> i64 {
    let sql = format!(r#"SELECT COUNT(*) FROM "{tabela}""#);
    sqlx::query_scalar::<_, i64>(&sql).fetch_one(pool).await.unwrap()
}

fn como_json<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

fn texto_400(r: Result<impl std::fmt::Debug, (StatusCode, String)>) -> String {
    let (status, msg) = r.unwrap_err();
    assert_eq!(status, StatusCode::BAD_REQUEST, "{msg}");
    msg
}

#[tokio::test]
async fn upsert_de_rodada_cria_e_atualiza_pelo_par_sessao_dia() {
    let pool = banco("rodada").await;
    let a = gravar_rodada(
        &pool,
        &json!({"sessionId": "sessao-ficticia-1", "dia": "2026-12-18", "versaoPrompt": "v-teste", "fase": "triagem"}),
    )
    .await
    .unwrap();
    assert_eq!(a.fase, "triagem");
    assert_eq!(a.onda_atual, 0);

    // Mesmo par: atualiza a mesma linha; o que não veio fica como estava.
    let b = gravar_rodada(
        &pool,
        &json!({"sessionId": "sessao-ficticia-1", "dia": "2026-12-18", "fase": "executando", "ondaAtual": 2}),
    )
    .await
    .unwrap();
    assert_eq!(b.id, a.id);
    assert_eq!(b.fase, "executando");
    assert_eq!(b.onda_atual, 2);
    assert_eq!(b.versao_prompt.as_deref(), Some("v-teste"), "campo ausente não apaga");
    assert_eq!(b.iniciada_em, a.iniciada_em);
    assert_eq!(contar(&pool, "OrqRodada").await, 1);

    // Outro dia, mesma sessão: rodada nova.
    let c = gravar_rodada(&pool, &json!({"sessionId": "sessao-ficticia-1", "dia": "2026-12-19"})).await.unwrap();
    assert_ne!(c.id, a.id);
    assert_eq!(contar(&pool, "OrqRodada").await, 2);

    // A mudança de fase vira evento da rodada (sem item).
    let q = como_json(&ler_quadro(&pool, Some(&a.id)).await.unwrap());
    let textos: Vec<&str> =
        q["eventosRecentes"].as_array().unwrap().iter().map(|e| e["texto"].as_str().unwrap()).collect();
    assert!(textos.iter().any(|t| t.contains("triagem para executando")), "{textos:?}");
}

#[tokio::test]
async fn upsert_de_itens_nao_apaga_campo_ausente() {
    let pool = banco("itens").await;
    let rodada = nova_rodada(&pool).await;
    gravar_itens(
        &pool,
        &json!({"rodadaId": rodada, "itens": [{
            "chave": "T-1", "titulo": "Tarefa fictícia", "grupo": 1, "coluna": "rodando",
            "agente": "subagente de teste", "modelo": "sonnet", "passo": "lendo o pedido",
            "arquivo": "C:\\pasta-ficticia\\saida.md", "acao": "enviar nada a ninguém", "horaMarcada": "14:30"
        }]}),
    )
    .await
    .unwrap();

    // Segundo lote: só `chave` e `coluna`. Tudo o mais permanece.
    let itens =
        gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "verificando"}]}))
            .await
            .unwrap();
    assert_eq!(itens.len(), 1);
    let i = &itens[0];
    assert_eq!(i.coluna, "verificando");
    assert_eq!(i.titulo, "Tarefa fictícia");
    assert_eq!(i.grupo, "1", "grupo numérico vira texto");
    assert_eq!(i.agente.as_deref(), Some("subagente de teste"));
    assert_eq!(i.modelo.as_deref(), Some("sonnet"));
    assert_eq!(i.passo.as_deref(), Some("lendo o pedido"));
    assert_eq!(i.arquivo.as_deref(), Some("C:\\pasta-ficticia\\saida.md"));
    assert_eq!(i.acao.as_deref(), Some("enviar nada a ninguém"));
    assert_eq!(i.hora_marcada.as_deref(), Some("14:30"));
    assert_eq!(contar(&pool, "OrqItem").await, 1, "upsert por chave, sem duplicar");

    // Texto vazio apaga o campo; `null` conta como ausente.
    let itens = gravar_itens(
        &pool,
        &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "passo": "", "modelo": null}]}),
    )
    .await
    .unwrap();
    assert_eq!(itens[0].passo, None);
    assert_eq!(itens[0].modelo.as_deref(), Some("sonnet"));
}

#[tokio::test]
async fn mudanca_de_coluna_gera_evento_e_repetir_a_coluna_nao() {
    let pool = banco("eventos").await;
    let rodada = nova_rodada(&pool).await;
    gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "fila"}]})).await.unwrap();
    gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "rodando"}]})).await.unwrap();
    // Mesma coluna de novo: sem evento de coluna.
    gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "rodando"}]})).await.unwrap();
    gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "pacote"}]})).await.unwrap();

    let de_coluna: Vec<String> = sqlx::query_scalar(
        r#"SELECT "texto" FROM "OrqEvento" WHERE "tipo" = 'coluna' ORDER BY "criadoEm", rowid"#,
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(de_coluna, vec!["fila para rodando", "rodando para pacote"]);

    // O evento solto, ligado ao item pela chave.
    let e = gravar_evento(
        &pool,
        &json!({"rodadaId": rodada, "chave": "T-1", "tipo": "nota", "texto": "subagente devolveu o rascunho"}),
    )
    .await
    .unwrap();
    assert!(e.item_id.is_some());
    let sem_item = gravar_evento(&pool, &json!({"rodadaId": rodada, "tipo": "nota", "texto": "onda 1 fechada"}))
        .await
        .unwrap();
    assert!(sem_item.item_id.is_none());
}

#[tokio::test]
async fn coluna_grupo_e_fase_invalidos_dao_400_e_nada_entra() {
    let pool = banco("validacao").await;
    let rodada = nova_rodada(&pool).await;

    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "coluna": "inexistente"}]})).await);
    assert!(m.contains("itens[0].coluna inválido"), "{m}");
    assert!(m.contains("triagem, fila, rodando"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "grupo": "9"}]})).await);
    assert!(m.contains("grupo inválido"), "{m}");
    let m = texto_400(gravar_rodada(&pool, &json!({"sessionId": "s", "dia": "2026-12-18", "fase": "dormindo"})).await);
    assert!(m.contains("fase inválido"), "{m}");
    let m = texto_400(gravar_rodada(&pool, &json!({"sessionId": "s", "dia": "18/12/2026"})).await);
    assert!(m.contains("dia inválido"), "{m}");

    // Lote atômico: o segundo item é inválido, o primeiro também não entra.
    let m = texto_400(
        gravar_itens(
            &pool,
            &json!({"rodadaId": rodada, "itens": [{"chave": "bom", "coluna": "fila"}, {"chave": "ruim", "coluna": "x"}]}),
        )
        .await,
    );
    assert!(m.contains("itens[1].coluna"), "{m}");
    assert_eq!(contar(&pool, "OrqItem").await, 0);

    // Limites e regra de caminho.
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "passo": "x".repeat(201)}]})).await);
    assert!(m.contains("passo longo demais (máximo 200"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "titulo": "y".repeat(201)}]})).await);
    assert!(m.contains("titulo longo demais"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "acao": "z".repeat(2001)}]})).await);
    assert!(m.contains("acao longo demais"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "arquivo": "C:\\a\\b$c.md"}]})).await);
    assert!(m.contains("arquivo: sourcePath tem caractere inválido"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "A", "horaMarcada": "25:00"}]})).await);
    assert!(m.contains("horaMarcada inválida"), "{m}");
    let m = texto_400(gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": "nao-e-lista"})).await);
    assert!(m.contains("itens deve ser uma lista"), "{m}");
    assert_eq!(contar(&pool, "OrqItem").await, 0, "nenhuma recusa gravou");

    // Rodada inexistente: 404.
    let (status, _) = gravar_itens(&pool, &json!({"rodadaId": "nao-existe", "itens": []})).await.unwrap_err();
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn texto_vem_limpo_de_controle_e_bidi() {
    let pool = banco("limpeza").await;
    let rodada = nova_rodada(&pool).await;
    let itens = gravar_itens(
        &pool,
        &json!({"rodadaId": rodada, "itens": [{
            "chave": "T-1", "titulo": "linha\u{0}um\ndois\u{202e}fim", "passo": "a\tb"
        }]}),
    )
    .await
    .unwrap();
    assert_eq!(itens[0].titulo, "linha um dois fim");
    assert_eq!(itens[0].passo.as_deref(), Some("a b"));
}

#[tokio::test]
async fn get_traz_a_juncao_com_task_e_aceita_taskid_que_nao_existe() {
    let pool = banco("juncao").await;
    sqlx::query(
        r#"INSERT INTO "Task" ("id", "title", "workspace", "status", "order", "createdAt", "updatedAt",
             "plannedFor", "deadline", "sourcePath")
           VALUES ('task-ficticia-1', 'Tarefa fictícia', 'financas', 'todo', 0, 1700000000000, 1700000000000,
             '2026-12-18', '2026-12-19', 'C:\pasta-ficticia\caso')"#,
    )
    .execute(&pool)
    .await
    .unwrap();
    let rodada = nova_rodada(&pool).await;
    gravar_itens(
        &pool,
        &json!({"rodadaId": rodada, "itens": [
            {"chave": "task-ficticia-1", "taskId": "task-ficticia-1", "titulo": "com tarefa", "coluna": "pacote"},
            {"chave": "avulso", "titulo": "sem tarefa", "coluna": "so_dono"},
            {"chave": "orfa", "taskId": "id-que-nao-existe", "titulo": "tarefa apagada", "coluna": "fila"}
        ]}),
    )
    .await
    .unwrap();

    let q = como_json(&ler_quadro(&pool, Some(&rodada)).await.unwrap());
    let itens = q["itens"].as_array().unwrap();
    assert_eq!(itens.len(), 3);
    let por_chave = |c: &str| itens.iter().find(|i| i["chave"] == c).unwrap();

    let com = por_chave("task-ficticia-1");
    assert_eq!(com["status"], "todo");
    assert_eq!(com["deadline"], "2026-12-19");
    assert_eq!(com["plannedFor"], "2026-12-18");
    assert_eq!(com["workspace"], "financas");
    assert_eq!(com["sourcePath"], "C:\\pasta-ficticia\\caso");
    assert_eq!(com["taskId"], "task-ficticia-1");

    for chave in ["avulso", "orfa"] {
        let i = por_chave(chave);
        assert!(i["taskId"].is_null(), "{chave}: {i}");
        for campo in ["status", "deadline", "plannedFor", "workspace", "sourcePath"] {
            assert!(i[campo].is_null(), "{chave}.{campo}: {i}");
        }
    }

    assert_eq!(q["contagem"]["pacote"], 1);
    assert_eq!(q["contagem"]["so_dono"], 1);
    assert_eq!(q["contagem"]["fila"], 1);
    assert_eq!(q["contagem"]["feito"], 0);
    assert_eq!(q["contagem"].as_object().unwrap().len(), 9);
    assert!(q["acoesPendentes"].as_array().unwrap().is_empty());
}

/// Fotografia de tudo o que o GET poderia mexer: linhas das 4 tabelas e o maior `atualizadaEm`.
async fn fotografia(pool: &SqlitePool) -> (Vec<i64>, i64) {
    let mut linhas = Vec::new();
    for t in ["OrqRodada", "OrqItem", "OrqEvento", "OrqAcao"] {
        linhas.push(contar(pool, t).await);
    }
    let marca: i64 = sqlx::query_scalar(
        r#"SELECT COALESCE(MAX("atualizadaEm"), 0) + (SELECT COALESCE(MAX("atualizadoEm"), 0) FROM "OrqItem") FROM "OrqRodada""#,
    )
    .fetch_one(pool)
    .await
    .unwrap();
    (linhas, marca)
}

#[tokio::test]
async fn get_nao_escreve_nada() {
    let pool = banco("get-puro").await;
    let rodada = nova_rodada(&pool).await;
    gravar_itens(&pool, &json!({"rodadaId": rodada, "itens": [{"chave": "T-1", "coluna": "rodando"}]})).await.unwrap();
    let antes = fotografia(&pool).await;
    assert_eq!(antes.0, vec![1, 1, 2, 0]);

    for _ in 0..3 {
        ler_quadro(&pool, None).await.unwrap();
        ler_quadro(&pool, Some(&rodada)).await.unwrap();
        listar_rodadas(&pool).await.unwrap();
        // A rodada inexistente também não grava nada.
        assert!(ler_quadro(&pool, Some("nao-existe")).await.is_err());
    }
    assert_eq!(fotografia(&pool).await, antes);
}

#[tokio::test]
async fn sem_rodada_o_quadro_vem_vazio_e_a_mais_recente_aberta_ganha() {
    let pool = banco("recente").await;
    let q = como_json(&ler_quadro(&pool, None).await.unwrap());
    assert!(q["rodada"].is_null());
    assert!(q["itens"].as_array().unwrap().is_empty());

    let velha = gravar_rodada(&pool, &json!({"sessionId": "s", "dia": "2026-12-17", "fase": "fechada"})).await.unwrap();
    let q = como_json(&ler_quadro(&pool, None).await.unwrap());
    assert_eq!(q["rodada"]["id"], velha.id, "só há rodada fechada: vale a última");

    let aberta = gravar_rodada(&pool, &json!({"sessionId": "s", "dia": "2026-12-18", "fase": "executando"})).await.unwrap();
    // Mesmo que a fechada seja a mais nova, a aberta tem preferência.
    gravar_rodada(&pool, &json!({"sessionId": "s", "dia": "2026-12-17", "fase": "fechada"})).await.unwrap();
    let q = como_json(&ler_quadro(&pool, None).await.unwrap());
    assert_eq!(q["rodada"]["id"], aberta.id);
    assert_eq!(listar_rodadas(&pool).await.unwrap().len(), 2);
}

#[tokio::test]
async fn rotas_http_respondem_json_e_400() {
    let pool = banco("http").await;
    let pedido = |corpo: Value| {
        Request::builder().method("POST").uri("/api/orquestrador/rodada").body(Body::from(corpo.to_string())).unwrap()
    };
    let r = post_rodada(&pool, pedido(json!({"sessionId": "s", "dia": "2026-12-18"}))).await;
    assert_eq!(r.status(), StatusCode::OK);
    let bytes = to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let corpo: Value = serde_json::from_slice(&bytes).unwrap();
    let rodada_id = corpo["rodada"]["id"].as_str().unwrap().to_string();
    assert_eq!(corpo["rodada"]["fase"], "triagem");

    let r = post_itens(&pool, pedido(json!({"rodadaId": rodada_id, "itens": [{"chave": "A", "coluna": "x"}]}))).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
    let bytes = to_bytes(r.into_body(), 1 << 20).await.unwrap();
    let corpo: Value = serde_json::from_slice(&bytes).unwrap();
    assert!(corpo["error"].as_str().unwrap().contains("coluna inválido"));

    let r = post_rodada(&pool, Request::builder().method("POST").uri("/").body(Body::from("{ nao-json")).unwrap()).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}
