//! Rotinas novas em banco temporário. Nada vai para a rede: o envio e a conferência de processos
//! entram por parâmetro, e os check-ins só são testados nos caminhos que pulam antes de enviar.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, arquivo, avisos, capturas, dia, foco, jobrun, perfil, suggestions, tasks};
use tarefas_transcripts::classificacao::Identidade;
use tarefas_transcripts::sistema::CandidatoIdentidade;

use crate::{aviso_contador, checkin_manha_envio, checkin_manha_leitura, checkin_noite_envio, checkin_noite_fechamento};
use crate::{comum, email_limpar, icm_varredura};

const MIN: i64 = 60_000;
/// 29/12/2026, 15:00 em São Paulo.
const T: i64 = 1_798_567_200_000;

async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-{nome}-{}.db", std::process::id()));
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

async fn tarefa(pool: &SqlitePool, extra: tasks::TaskNova) -> String {
    let nova = tasks::TaskNova { title: "Caso secreto".into(), workspace: "produtos".into(), ..extra };
    tasks::criar_task(pool, nova).await.unwrap().id
}

async fn contador(pool: &SqlitePool, id: &str, task: &str, inicio: i64) {
    sqlx::query(r#"INSERT INTO "TimeEntry" ("id", "taskId", "startedAt") VALUES (?, ?, ?)"#)
        .bind(id)
        .bind(task)
        .bind(inicio)
        .execute(pool)
        .await
        .unwrap();
}

async fn conversa(pool: &SqlitePool, id: &str, task: &str, aberta_em: i64, pid: Option<i64>, fim: Option<i64>) {
    sqlx::query(
        r#"INSERT INTO "SessaoClaude" ("id", "claudeSessionId", "taskId", "tituloJanela", "cwd", "spawnedAt", "spawnPid", "bootAt", "encerradaEm")
           VALUES (?1, ?1, ?2, 'j', 'E:\x', ?3, ?4, ?5, ?6)"#,
    )
    .bind(id)
    .bind(task)
    .bind(aberta_em)
    .bind(pid)
    // Boot "no futuro": o PC não reiniciou depois desta conversa.
    .bind(pid.map(|_| i64::MAX / 4))
    .bind(fim)
    .execute(pool)
    .await
    .unwrap();
}

fn sumiu(c: &[CandidatoIdentidade]) -> HashMap<String, Identidade> {
    c.iter().map(|c| (c.claude_session_id.clone(), Identidade::Negada)).collect()
}

fn viva(c: &[CandidatoIdentidade]) -> HashMap<String, Identidade> {
    c.iter().map(|c| (c.claude_session_id.clone(), Identidade::Confirmada)).collect()
}

/// Roda o aviso em `agora` e devolve o que teria saído.
async fn rodar_aviso(pool: &SqlitePool, agora: i64, identificar: aviso_contador::Identificar) -> Vec<String> {
    let saiu = Mutex::new(Vec::new());
    let (ok, linha) = aviso_contador::rodar(pool, Ms(agora), identificar, async |m: String| {
        saiu.lock().unwrap().push(m);
        Ok(())
    })
    .await
    .unwrap();
    assert!(ok, "{linha}");
    saiu.into_inner().unwrap()
}

async fn fim_do_contador(pool: &SqlitePool, id: &str) -> (Option<i64>, Option<String>) {
    sqlx::query_as(r#"SELECT "endedAt", "endReason" FROM "TimeEntry" WHERE "id" = ?"#).bind(id).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn avisa_no_fim_e_uma_hora_depois_sem_repetir() {
    let pool = banco("aviso").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c1", &t, T).await;
    assert!(rodar_aviso(&pool, T + 44 * MIN, viva).await.is_empty());
    let a = rodar_aviso(&pool, T + 45 * MIN, viva).await;
    assert!(a[0].contains("45 min") && !a[0].contains("secreto"), "{a:?}");
    assert!(rodar_aviso(&pool, T + 50 * MIN, viva).await.is_empty());
    let b = rodar_aviso(&pool, T + 105 * MIN, viva).await;
    assert!(b[0].contains("1 h 45 min"), "{b:?}");
    assert_ne!(a[0].replace("45 min", ""), b[0].replace("1 h 45 min", ""));
    assert!(rodar_aviso(&pool, T + 110 * MIN, viva).await.is_empty());
    // Só dois JobRun: rodada sem nada não grava.
    let n: i64 = sqlx::query_scalar(r#"SELECT COUNT(*) FROM "JobRun""#).fetch_one(&pool).await.unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn silencio_fora_de_hora_com_dia_fechado_e_no_teto() {
    let pool = banco("aviso-silencio").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c1", &t, T).await;
    // 22:01 em São Paulo.
    assert!(rodar_aviso(&pool, T + 421 * MIN, viva).await.is_empty());
    let mut d = dia::Dia::vazio("2026-12-29");
    d.fechou_em = Some(Ms(T));
    dia::por(&pool, &d).await.unwrap();
    assert!(rodar_aviso(&pool, T + 60 * MIN, viva).await.is_empty());
    d.fechou_em = None;
    dia::por(&pool, &d).await.unwrap();
    for i in 0..6 {
        avisos::marcar(&pool, &format!("contador:x{i}:fim"), Ms(T)).await.unwrap();
    }
    assert!(rodar_aviso(&pool, T + 60 * MIN, viva).await.is_empty());
}

#[tokio::test]
async fn envio_que_falha_desmarca_e_o_erro_nao_se_repete() {
    let pool = banco("aviso-falha").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c1", &t, T).await;
    for _ in 0..2 {
        let (ok, _) = aviso_contador::rodar(&pool, Ms(T + 45 * MIN), viva, async |_| Err("fetch failed".to_string())).await.unwrap();
        assert!(!ok);
    }
    let n: i64 = sqlx::query_scalar(r#"SELECT COUNT(*) FROM "JobRun""#).fetch_one(&pool).await.unwrap();
    assert_eq!(n, 1);
    assert_eq!(rodar_aviso(&pool, T + 50 * MIN, viva).await.len(), 1);
    let ultimo = jobrun::buscar(&pool, "aviso-contador", "2026-12-29").await.unwrap().unwrap();
    assert_eq!(ultimo.status, "ok");
}

#[tokio::test]
async fn fecha_quando_a_conversa_terminou_ha_mais_de_10_min() {
    let pool = banco("aviso-fecha").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c1", &t, T).await;
    // Uma antiga sem PID (não dá para saber) não prende.
    conversa(&pool, "antiga", &t, T - 500 * MIN, None, None).await;
    conversa(&pool, "s1", &t, T - MIN, Some(4), None).await;

    rodar_aviso(&pool, T + 5 * MIN, viva).await;
    assert_eq!(fim_do_contador(&pool, "c1").await, (None, None));
    // O processo sumiu: grava o fim da conversa e espera 10 minutos.
    rodar_aviso(&pool, T + 10 * MIN, sumiu).await;
    assert_eq!(fim_do_contador(&pool, "c1").await, (None, None));
    rodar_aviso(&pool, T + 15 * MIN, sumiu).await;
    assert_eq!(fim_do_contador(&pool, "c1").await, (None, None));
    rodar_aviso(&pool, T + 21 * MIN, sumiu).await;
    assert_eq!(fim_do_contador(&pool, "c1").await, (Some(T + 10 * MIN), Some("sessao_encerrada".into())));
}

#[tokio::test]
async fn nao_fecha_se_a_pessoa_mexeu_na_tela_ou_a_conversa_e_de_antes() {
    let pool = banco("aviso-mexeu").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c1", &t, T).await;
    conversa(&pool, "velha", &t, T - 3 * MIN, Some(4), Some(T)).await;
    rodar_aviso(&pool, T + 30 * MIN, sumiu).await;
    assert_eq!(fim_do_contador(&pool, "c1").await.0, None);

    conversa(&pool, "s1", &t, T, Some(4), Some(T + 5 * MIN)).await;
    sqlx::query(r#"INSERT INTO "TaskEvento" ("id", "taskId", "campo", "origem", "createdAt") VALUES ('e', ?, 'title', 'ui', ?)"#)
        .bind(&t)
        .bind(T + 6 * MIN)
        .execute(&pool)
        .await
        .unwrap();
    rodar_aviso(&pool, T + 30 * MIN, sumiu).await;
    assert_eq!(fim_do_contador(&pool, "c1").await.0, None);
}

#[tokio::test]
async fn checkins_respeitam_o_dia_do_app() {
    let pool = banco("checkin-dia").await;
    let mut d = dia::Dia::vazio("2026-12-29");
    d.comecou_em = Some(Ms(T));
    d.fechou_em = Some(Ms(T));
    dia::por(&pool, &d).await.unwrap();
    assert_eq!(checkin_manha_envio::rodar(&pool, Ms(T)).await.unwrap(), checkin_manha_envio::Status::Pulado);
    assert_eq!(checkin_manha_leitura::rodar(&pool, Ms(T)).await.unwrap(), checkin_manha_leitura::Status::Pulado);
    let noite = Ms(T + 6 * 60 * MIN);
    assert_eq!(checkin_noite_envio::rodar(&pool, noite).await.unwrap(), checkin_noite_envio::Status::Pulado);
    assert_eq!(checkin_noite_fechamento::rodar(&pool, noite).await.unwrap(), checkin_noite_envio::Status::Pulado);
    assert!(perfil::listar_observacoes(&pool, None, None).await.unwrap().is_empty());

    // Sem `Dia`, mas já com a observação de hoje.
    let pool = banco("checkin-obs").await;
    assert!(!comum::manha_ja_feita(&pool, "2026-12-29").await);
    perfil::criar_observacao(&pool, "check-in de manhã: modo normal", "app").await.unwrap();
    assert!(comum::manha_ja_feita(&pool, &comum::dia_logico(Ms::agora())).await);
}

#[tokio::test]
async fn email_ignorado_velho_vira_revisado_e_nada_some() {
    let pool = banco("email-limpar").await;
    for (id, classificacao, dias) in [("a", "ignorar", 8), ("b", "ignorar", 6), ("c", "responder", 30)] {
        sqlx::query(
            r#"INSERT INTO "EmailDigestItem" ("id", "account", "messageId", "remetente", "assunto", "recebidoEm", "classificacao", "resumo", "status", "createdAt")
               VALUES (?1, 'trabalho', ?1, 'r', 'a', ?2, ?3, 'x', 'pendente', ?2)"#,
        )
        .bind(id)
        .bind(T - dias * 24 * 60 * MIN)
        .bind(classificacao)
        .execute(&pool)
        .await
        .unwrap();
    }
    email_limpar::rodar(&pool, Ms(T)).await.unwrap();
    let v: Vec<(String, String)> = sqlx::query_as(r#"SELECT "id", "status" FROM "EmailDigestItem" ORDER BY "id""#).fetch_all(&pool).await.unwrap();
    assert_eq!(v.iter().map(|x| x.1.as_str()).collect::<Vec<_>>(), ["revisado", "pendente", "pendente"]);
    let run = jobrun::buscar(&pool, "email-limpar", "2026-12-29").await.unwrap().unwrap();
    assert!(run.detail.unwrap().starts_with("1 e-mail"));
}

fn handoff(raiz: &std::path::Path, pasta: &str, prazos: &[&str]) -> PathBuf {
    let dir = raiz.join(pasta);
    std::fs::create_dir_all(&dir).unwrap();
    let linhas: Vec<String> = prazos.iter().map(|p| format!("PRAZO: {p}")).collect();
    std::fs::write(dir.join("_HANDOFF.md"), format!("# H\n\nSEGREDO DO CASO\n\n{}\n", linhas.join("\n"))).unwrap();
    dir
}

async fn propostas(pool: &SqlitePool) -> Vec<(String, Option<String>, String, String)> {
    sqlx::query_as(r#"SELECT "kind", "taskId", "value", "rationale" FROM "Suggestion" ORDER BY "createdAt", "rowid""#)
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn varredura_propoe_sem_copiar_o_handoff_e_sem_repetir() {
    let pool = banco("varredura").await;
    let raiz = std::env::temp_dir().join(format!("tarefas-varredura-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&raiz);
    handoff(&raiz, "financas/com-tarefa", &["2027-01-08 | entregar"]);
    handoff(&raiz, "financas/sem-tarefa", &["2027-01-05 | entregar"]);
    handoff(&raiz, "financas/no-site", &["2027-01-06 10:00 | entrega na PTA"]);
    handoff(&raiz, "financas/longe", &["2027-06-01 | longe", "2020-01-01 | passado"]);
    handoff(&raiz, "musica/quarto", &["2027-01-20 | quarto da fila"]);
    let com = tarefa(&pool, tasks::TaskNova {
        source_path: Some("financas\\com-tarefa".into()),
        deadline: Some("2027-01-12".into()),
        ..Default::default()
    })
    .await;
    // Tarefa antes do PRAZO: é etapa. Propor o da pasta seria adiar.
    handoff(&raiz, "financas/etapa", &["2027-01-04 | entregar"]);
    tarefa(&pool, tasks::TaskNova {
        source_path: Some("financas\\etapa".into()),
        deadline: Some("2027-01-02".into()),
        ..Default::default()
    })
    .await;

    icm_varredura::rodar(&pool, &raiz, Ms(T)).await.unwrap();
    let v = propostas(&pool).await;
    assert_eq!(v.len(), 3, "{v:?}");
    let nova = |i: usize| serde_json::from_str::<serde_json::Value>(&v[i].2).unwrap();
    assert_eq!((v[0].0.as_str(), nova(0)["title"].as_str()), ("newTask", Some("Conferir o prazo de sem-tarefa")));
    assert_eq!(nova(0)["deadline"], "2027-01-05");
    assert_eq!(nova(1)["title"], "Conferir no site o prazo de no-site");
    assert_eq!(nova(1)["deadline"], "2026-12-30");
    assert_eq!((v[2].0.as_str(), v[2].1.as_deref(), v[2].2.as_str()), ("deadline", Some(com.as_str()), "2027-01-08"));
    assert!(v.iter().all(|p| !p.2.contains("SEGREDO") && !p.3.contains("SEGREDO") && !p.3.contains("entregar")));

    // No mesmo dia, o teto de 3 segura a quarta pasta. (A sugestão nasce com o relógio real.)
    sqlx::query(r#"UPDATE "Suggestion" SET "createdAt" = ?"#).bind(T).execute(&pool).await.unwrap();
    icm_varredura::rodar(&pool, &raiz, Ms(T + MIN)).await.unwrap();
    assert_eq!(propostas(&pool).await.len(), 3);
    // Recusadas, não voltam; no dia seguinte só entra a que faltava.
    sqlx::query(r#"UPDATE "Suggestion" SET "status" = 'rejected', "createdAt" = 0"#).execute(&pool).await.unwrap();
    icm_varredura::rodar(&pool, &raiz, Ms(T + 24 * 60 * MIN)).await.unwrap();
    let v = propostas(&pool).await;
    assert_eq!(v.len(), 4, "{v:?}");
    assert!(v.iter().any(|p| p.2.contains("quarto")));
    assert_eq!(suggestions::listar(&pool, None, Some("pending")).await.unwrap().len(), 1);
}

#[tokio::test]
async fn caixa_chama_o_claude_no_maximo_tres_vezes_por_anotacao() {
    let pool = banco("tem-caixa").await;
    let ha = async || crate::ha_para_organizar(&pool, Ms(T)).await.unwrap();
    let a = capturas::criar(&pool, "solta", "tela", None, Ms(T)).await.unwrap().unwrap();
    assert!(!ha().await, "só a marcada conta");
    capturas::mudar(&pool, &a.id, "claude", None, Ms(T)).await.unwrap();
    assert_eq!([ha().await, ha().await, ha().await, ha().await], [true, true, true, false]);
    let b = capturas::criar(&pool, "nova", "tela", None, Ms(T)).await.unwrap().unwrap();
    capturas::mudar(&pool, &b.id, "claude", None, Ms(T)).await.unwrap();
    assert!(ha().await, "a nova tem as tentativas dela");
    avisos::limpar(&pool, avisos::TENTATIVAS_DA_CAIXA).await.unwrap();
    assert!(ha().await, "o pedido da pessoa zera a conta");
}

#[tokio::test]
async fn contador_esquecido_e_cortado_sem_aviso() {
    let pool = banco("aviso-esquecido").await;
    let t = tarefa(&pool, Default::default()).await;
    contador(&pool, "c", &t, T - 14 * 60 * MIN).await;
    assert!(rodar_aviso(&pool, T, sumiu).await.is_empty());
    let (fim, motivo) = fim_do_contador(&pool, "c").await;
    assert_eq!((fim, motivo.as_deref()), (Some(T - 8 * 60 * MIN), Some("corte_automatico")));
}

#[tokio::test]
async fn arquivo_leva_o_foco_e_devolve() {
    let pool = banco("arquivo-foco").await;
    let caminho = std::env::temp_dir().join(format!("tarefas-arquivo-foco-arq-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    let mut arq = arquivo::abrir_arquivo(caminho.to_str().unwrap()).await.unwrap();
    let concluida = || tasks::TaskNova { status: Some("done".into()), ..Default::default() };
    let com = tarefa(&pool, concluida()).await;
    let sem = tarefa(&pool, concluida()).await;
    sqlx::query(r#"UPDATE "Task" SET "status" = 'done', "completedAt" = 1"#).execute(&pool).await.unwrap();
    let p = foco::FocoParcial { onde_parei: Some(Some("parei no anexo 📎".into())), ..Default::default() };
    let (_, antes) = foco::gravar(&pool, &com, p, Ms(T)).await.unwrap();

    for id in [&com, &sem] {
        assert_eq!(arquivo::arquivar_tarefa(&pool, &mut arq, id, Ms(T)).await.unwrap(), "arquivada");
    }
    assert!(foco::mapa(&pool).await.unwrap().is_empty());
    // Payload sem `foco`, como os antigos.
    let payload: String = sqlx::query_scalar("SELECT payload FROM TaskArquivada WHERE id = ?").bind(&sem).fetch_one(&mut arq).await.unwrap();
    assert!(!payload.contains("\"foco\""));
    for id in [&com, &sem] {
        arquivo::restaurar_tarefa(&pool, &mut arq, id).await.unwrap();
    }
    assert_eq!(foco::buscar(&pool, &com).await.unwrap(), antes);
    assert_eq!(foco::mapa(&pool).await.unwrap().len(), 1);

    // Banco sem a tabela: arquiva do mesmo jeito.
    sqlx::query(r#"DROP TABLE "TaskFoco""#).execute(&pool).await.unwrap();
    assert_eq!(arquivo::arquivar_tarefa(&pool, &mut arq, &com, Ms(T)).await.unwrap(), "arquivada");
    arquivo::restaurar_tarefa(&pool, &mut arq, &com).await.unwrap();
}
