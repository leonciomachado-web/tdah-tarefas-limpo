//! `GET /api/agora` e `POST /api/agora/comecar`, em banco temporário e sem rede.

use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::response::Response;
use serde_json::{Map, Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::timeentries::{self, TimeEntryNova};
use tarefas_dados::{SqlitePool, ocorrencias};

use crate::{agora, atualizar_tarefa_json, criar_tarefa_json};

const HOJE: &str = "2026-09-16"; // quarta-feira
const ONTEM: &str = "2026-09-15";
const AMANHA: &str = "2026-09-17";

pub(crate) async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-agora-{nome}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&caminho);
    std::fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        sqlx::raw_sql(&std::fs::read_to_string(p.join("migration.sql")).unwrap()).execute(&pool).await.unwrap();
    }
    pool
}

/// Cria com `workspace` pessoal e aplica `status` depois (o POST não aceita).
pub(crate) async fn criar(pool: &SqlitePool, titulo: &str, campos: Value) -> String {
    let mut corpo: Map<String, Value> = campos.as_object().unwrap().clone();
    let status = corpo.remove("status");
    corpo.insert("title".into(), titulo.into());
    corpo.insert("workspace".into(), "pessoal".into());
    let t = criar_tarefa_json(pool, &Value::Object(corpo), "ui").await.unwrap();
    let id = serde_json::from_str::<Value>(&t).unwrap()["id"].as_str().unwrap().to_string();
    if let Some(s) = status {
        mudar(pool, &id, json!({ "status": s })).await;
    }
    id
}

async fn mudar(pool: &SqlitePool, id: &str, campos: Value) {
    atualizar_tarefa_json(pool, id, campos.as_object().unwrap(), "ui").await.unwrap();
}

async fn ver(pool: &SqlitePool) -> Value {
    agora::montar(pool, HOJE, Ms::agora()).await.unwrap()
}

fn titulos(v: &Value) -> Vec<&str> {
    v["fila"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect()
}

async fn corpo(r: Response) -> (u16, Value) {
    let status = r.status().as_u16();
    (status, serde_json::from_slice(&to_bytes(r.into_body(), usize::MAX).await.unwrap()).unwrap())
}

async fn comecar(pool: &SqlitePool, texto: &str) -> (u16, Value) {
    corpo(agora::comecar(pool, Request::new(Body::from(texto.to_string()))).await).await
}

async fn total_contadores(pool: &SqlitePool) -> i64 {
    sqlx::query_scalar(r#"SELECT count(*) FROM "TimeEntry""#).fetch_one(pool).await.unwrap()
}

#[tokio::test]
async fn ordem_dos_grupos_e_das_horas() {
    let pool = banco("ordem").await;
    criar(&pool, "atrasada", json!({"plannedFor": ONTEM})).await;
    criar(&pool, "hoje sem hora", json!({"plannedFor": HOJE})).await;
    criar(&pool, "hoje 9h", json!({"plannedFor": HOJE, "plannedTime": "09:00"})).await;
    criar(&pool, "prazo sem hora", json!({"deadline": HOJE})).await;
    criar(&pool, "prazo 18h a", json!({"deadline": HOJE, "deadlineTime": "18:00"})).await;
    criar(&pool, "prazo 18h b", json!({"deadline": HOJE, "deadlineTime": "18:00"})).await;
    criar(&pool, "prazo 10h", json!({"deadline": HOJE, "deadlineTime": "10:00"})).await;
    criar(&pool, "vencida", json!({"deadline": ONTEM, "deadlineTime": "23:00"})).await;
    let andando = criar(&pool, "andando", json!({"plannedFor": "2026-10-30"})).await;
    timeentries::iniciar(&pool, &andando).await.unwrap();

    let v = ver(&pool).await;
    assert_eq!(
        titulos(&v),
        ["andando", "vencida", "prazo 10h", "prazo 18h a", "prazo 18h b", "prazo sem hora", "hoje 9h", "hoje sem hora", "atrasada"]
    );
    let grupos: Vec<&str> = v["fila"].as_array().unwrap().iter().map(|t| t["grupo"].as_str().unwrap()).collect();
    assert_eq!(grupos, ["andamento", "prazo", "prazo", "prazo", "prazo", "prazo", "hoje", "hoje", "atrasada"]);
    assert_eq!(v["emAndamento"]["taskId"], andando.as_str());
    assert_eq!(v["hoje"], HOJE);
}

#[tokio::test]
async fn quem_fica_de_fora() {
    let pool = banco("fora").await;
    criar(&pool, "em espera", json!({"plannedFor": AMANHA, "status": "waiting"})).await;
    criar(&pool, "em espera sem data", json!({"status": "waiting"})).await;
    criar(&pool, "concluida", json!({"plannedFor": HOJE, "status": "done"})).await;
    criar(&pool, "futura", json!({"plannedFor": AMANHA})).await;
    criar(&pool, "sem data", json!({})).await;
    let dep = criar(&pool, "dependencia", json!({"plannedFor": AMANHA})).await;
    criar(&pool, "bloqueada", json!({"deadline": HOJE, "dependsOnId": dep})).await;
    criar(&pool, "fazendo sem data", json!({"status": "doing"})).await;
    assert_eq!(titulos(&ver(&pool).await), ["fazendo sem data"]);

    mudar(&pool, &dep, json!({"status": "done"})).await;
    assert_eq!(titulos(&ver(&pool).await), ["bloqueada", "fazendo sem data"], "dependência concluída libera");
}

/// Pedido do usuário em 28/12/2026: a conferência marcada aparece no dia, mesmo em espera.
#[tokio::test]
async fn em_espera_aparece_quando_o_dia_chega() {
    let pool = banco("espera-no-dia").await;
    criar(&pool, "conferir hoje", json!({"plannedFor": HOJE, "status": "waiting"})).await;
    criar(&pool, "conferencia perdida", json!({"plannedFor": ONTEM, "status": "waiting"})).await;
    let v = ver(&pool).await;
    assert_eq!(titulos(&v), ["conferir hoje", "conferencia perdida"]);
    assert_eq!(v["fila"][0]["status"], "waiting");
}

#[tokio::test]
async fn prazo_de_hoje_aparece_mesmo_planejada_para_depois() {
    let pool = banco("prazo-hoje").await;
    criar(&pool, "prazo hoje", json!({"deadline": HOJE, "plannedFor": AMANHA})).await;
    assert_eq!(titulos(&ver(&pool).await), ["prazo hoje"]);
}

#[tokio::test]
async fn recorrentes() {
    let pool = banco("recorrentes").await;
    let regra = json!({"frequency": "daily", "everyX": 1, "startDate": "2026-09-01"});
    let diaria = criar(&pool, "diaria", regra.clone()).await;
    let mut com_prazo = regra;
    com_prazo["deadline"] = HOJE.into();
    let pelo_prazo = criar(&pool, "pelo prazo", com_prazo).await;
    criar(&pool, "outro dia", json!({"frequency": "weekly", "everyX": 1, "startDate": "2026-09-01", "repeatDays": "[1]"})).await;

    let v = ver(&pool).await;
    assert_eq!(titulos(&v), ["pelo prazo", "diaria"]);
    assert!(v["fila"].as_array().unwrap().iter().all(|t| t["recorrente"] == true), "inclusive a listada pelo prazo");

    for id in [&diaria, &pelo_prazo] {
        ocorrencias::registrar(&pool, id, HOJE, true, Some(true), None).await.unwrap();
    }
    assert!(titulos(&ver(&pool).await).is_empty(), "concluídas hoje saem");
    ocorrencias::registrar(&pool, &diaria, HOJE, true, Some(false), None).await.unwrap();
    assert_eq!(titulos(&ver(&pool).await), ["diaria"], "desfazer traz de volta");
}

#[tokio::test]
async fn comece_por_e_a_primeira_subtarefa_aberta() {
    let pool = banco("passo").await;
    let mae = criar(&pool, "mae", json!({"plannedFor": HOJE})).await;
    criar(&pool, "sem filhas", json!({"plannedFor": HOJE})).await;
    let passo = |v: &Value| v["fila"].as_array().unwrap().iter().find(|t| t["title"] == "mae").unwrap()["comecePor"].clone();
    let um = criar(&pool, "passo 1", json!({"parentId": mae})).await;
    let dois = criar(&pool, "passo 2", json!({"parentId": mae})).await;
    mudar(&pool, &um, json!({"order": 1})).await;
    mudar(&pool, &dois, json!({"order": 2})).await;
    let v = ver(&pool).await;
    assert_eq!(passo(&v), "passo 1");
    assert_eq!(v["fila"].as_array().unwrap().iter().find(|t| t["title"] == "sem filhas").unwrap()["comecePor"], Value::Null);
    mudar(&pool, &um, json!({"status": "done"})).await;
    assert_eq!(passo(&ver(&pool).await), "passo 2");
}

#[tokio::test]
async fn contador_esquecido_nao_conta_e_nao_e_gravado() {
    let pool = banco("esquecido").await;
    let id = criar(&pool, "t", json!({"plannedFor": HOJE})).await;
    let inicio = Ms(Ms::agora().0 - timeentries::TOLERANCIA_TIMER_MS - 60_000);
    timeentries::criar(&pool, TimeEntryNova { task_id: id, started_at: inicio, ended_at: None, end_reason: None }).await.unwrap();
    let v = ver(&pool).await;
    assert_eq!(v["emAndamento"], Value::Null);
    assert_eq!(v["fila"][0]["grupo"], "hoje");
    assert!(timeentries::aberta(&pool).await.unwrap().is_some(), "o GET não fecha o contador");
}

#[tokio::test]
async fn dia_inteiro_nao_pesa_e_reunioes_sobrepostas_contam_uma_vez() {
    let pool = banco("externo-sobreposto").await;
    tarefas_dados::ics::definir_url(&pool, "http://127.0.0.1:9/c.ics").await.unwrap();
    let cache = json!({"de": HOJE, "ate": HOJE, "eventos": [
        {"inicio": "2026-09-16T00:00", "fim": "2026-09-17T00:00", "titulo": "feriado"},
        {"inicio": "2026-09-16T10:00", "fim": "2026-09-16T11:00", "titulo": "reuniao a"},
        {"inicio": "2026-09-16T10:30", "fim": "2026-09-16T11:30", "titulo": "reuniao b"}]});
    tarefas_dados::ics::gravar_eventos(&pool, &cache.to_string()).await.unwrap();
    let v = ver(&pool).await;
    assert_eq!(v["carga"]["cargaMin"], 0, "o feriado só informa");
    assert_eq!(v["carga"]["capacidadeMin"], 480 - 90, "10:00 às 11:30, uma vez só");
}

#[tokio::test]
async fn externo_aparece_so_na_lista_propria_e_a_carga_vem_da_agenda() {
    let pool = banco("externo").await;
    tarefas_dados::ics::definir_url(&pool, "http://127.0.0.1:9/c.ics").await.unwrap();
    let cache = json!({"de": HOJE, "ate": HOJE,
        "eventos": [{"inicio": "2026-09-16T15:00", "fim": "2026-09-16T16:00", "titulo": "reuniao"}]});
    tarefas_dados::ics::gravar_eventos(&pool, &cache.to_string()).await.unwrap();
    criar(&pool, "t", json!({"plannedFor": HOJE, "estimateMin": 25, "description": "resumo"})).await;
    let v = ver(&pool).await;
    assert_eq!(titulos(&v), ["t"]);
    assert_eq!(v["fila"][0]["descricao"], "resumo");
    assert_eq!(v["externos"], json!([{"title": "reuniao", "plannedTime": "15:00"}]));
    assert_eq!(v["carga"]["cargaMin"], 25);
}

#[tokio::test]
async fn pasta_vinculada_ausente_ou_sumida() {
    let pool = banco("pasta").await;
    let id = criar(&pool, "t", json!({"plannedFor": HOJE})).await;
    assert_eq!(ver(&pool).await["fila"][0]["pasta"], "falta");
    mudar(&pool, &id, json!({"sourcePath": env!("CARGO_MANIFEST_DIR")})).await;
    let v = ver(&pool).await;
    assert_eq!((&v["fila"][0]["pasta"], &v["fila"][0]["caminho"]), (&json!("ok"), &json!(env!("CARGO_MANIFEST_DIR"))));
    mudar(&pool, &id, json!({"sourcePath": "E:\\pasta-que-nao-existe-123"})).await;
    assert_eq!(ver(&pool).await["fila"][0]["pasta"], "sumiu");
}

#[tokio::test]
async fn botao_comecar() {
    let pool = banco("comecar").await;
    let a = criar(&pool, "a", json!({"plannedFor": HOJE})).await;
    let b = criar(&pool, "b", json!({"plannedFor": HOJE})).await;
    let (status, v) = comecar(&pool, &json!({"taskId": a}).to_string()).await;
    assert_eq!((status, &v["emAndamento"]["taskId"]), (200, &json!(a)));
    let (_, de_novo) = comecar(&pool, &json!({"taskId": a}).to_string()).await;
    assert_eq!(de_novo, v, "repetir reaproveita o contador");
    assert_eq!(total_contadores(&pool).await, 1);

    comecar(&pool, &json!({"taskId": b}).to_string()).await;
    assert_eq!(timeentries::aberta(&pool).await.unwrap().unwrap().task_id, b, "só um aberto por vez");

    mudar(&pool, &a, json!({"status": "done"})).await;
    for ruim in [json!({"taskId": "nao-existe"}).to_string(), json!({"taskId": a}).to_string(), "{}".into(), "lixo".into()] {
        assert_eq!(comecar(&pool, &ruim).await.0, 400, "{ruim}");
    }
    assert_eq!(total_contadores(&pool).await, 2, "pedido recusado não grava");
}

#[tokio::test]
async fn parar_fecha_so_o_contador_da_tarefa() {
    let pool = banco("parar").await;
    let a = criar(&pool, "a", json!({"plannedFor": HOJE})).await;
    let b = criar(&pool, "b", json!({"plannedFor": HOJE})).await;
    let parar = async |texto: String| corpo(agora::parar(&pool, Request::new(Body::from(texto))).await).await;
    comecar(&pool, &json!({ "taskId": a }).to_string()).await;

    assert_eq!(parar("{}".into()).await.0, 400);
    assert_eq!(parar(json!({ "taskId": b }).to_string()).await, (200, json!({"parou": false})), "o contador é de outra");
    assert!(timeentries::aberta(&pool).await.unwrap().is_some());

    assert_eq!(parar(json!({ "taskId": a }).to_string()).await, (200, json!({"parou": true})));
    assert!(timeentries::aberta(&pool).await.unwrap().is_none());
    let motivo: String = sqlx::query_scalar(r#"SELECT "endReason" FROM "TimeEntry""#).fetch_one(&pool).await.unwrap();
    assert_eq!(motivo, "pausada");
    let v = ver(&pool).await;
    assert_eq!((titulos(&v).len(), &v["emAndamento"]), (2, &Value::Null), "a tarefa continua na fila");
}

/// Grava foco direto, como a ficha faria.
async fn focar(pool: &SqlitePool, id: &str, campos: Value) {
    let p = serde_json::from_value(campos).unwrap();
    tarefas_dados::foco::gravar(pool, id, p, Ms::agora()).await.unwrap();
}

async fn escolher(pool: &SqlitePool, ids: &[&str], comecou: bool) {
    let mut d = tarefas_dados::dia::Dia::vazio(HOJE);
    d.escolhidas = ids.iter().map(|s| s.to_string()).collect();
    d.comecou_em = comecou.then(Ms::agora);
    d.atualizado_em = Ms::agora();
    tarefas_dados::dia::por(pool, &d).await.unwrap();
}

#[tokio::test]
async fn ordem_com_fatal_real_escolhidas_e_meta() {
    let pool = banco("escolhidas").await;
    criar(&pool, "prazo comum", json!({"deadline": ONTEM})).await;
    let real = criar(&pool, "de fora", json!({"deadline": HOJE})).await;
    criar(&pool, "fatal", json!({"deadline": HOJE, "deadlineTime": "23:00", "description": "#fatal"})).await;
    let segunda = criar(&pool, "escolhida dois", json!({"plannedFor": HOJE})).await;
    let primeira = criar(&pool, "escolhida um", json!({"plannedFor": AMANHA})).await;
    criar(&pool, "de hoje", json!({"plannedFor": HOJE, "plannedTime": "08:00"})).await;
    let meta_depois = criar(&pool, "meta planejada depois", json!({"deadline": HOJE, "plannedFor": AMANHA})).await;
    let meta_solta = criar(&pool, "meta sem dia", json!({"deadline": ONTEM})).await;
    focar(&pool, &real, json!({"prazoTipo": "real"})).await;
    focar(&pool, &meta_depois, json!({"prazoTipo": "meta"})).await;
    focar(&pool, &meta_solta, json!({"prazoTipo": "meta"})).await;
    escolher(&pool, &[&primeira, &segunda], true).await;

    let v = ver(&pool).await;
    assert_eq!(
        titulos(&v),
        ["fatal", "de fora", "escolhida um", "escolhida dois", "prazo comum", "de hoje", "meta sem dia"]
    );
    let f = v["fila"].as_array().unwrap();
    assert_eq!((&f[2]["escolhida"], &f[3]["escolhida"], &f[0]["escolhida"]), (&json!(1), &json!(2), &Value::Null));
    assert_eq!((&f[2]["grupo"], &f[6]["grupo"]), (&json!("escolhida"), &json!("atrasada")));
    assert_eq!((&f[1]["foco"]["prazoTipo"], &f[0]["foco"]["fatal"], &f[0]["workspace"]), (&json!("real"), &json!(true), &json!("pessoal")));
    assert_eq!((&v["dia"]["comecou"], &v["dia"]["fechou"], &v["dia"]["modo"]), (&json!(true), &json!(false), &json!("normal")));
    assert_eq!(v["dia"]["escolhidas"], json!([primeira, segunda]));
}

#[tokio::test]
async fn hoje_o_fatal_de_amanha_vem_antes_do_que_nao_tem_urgencia() {
    let pool = banco("fatal-amanha").await;
    criar(&pool, "regar", json!({"frequency": "daily", "everyX": 1, "startDate": ONTEM})).await;
    criar(&pool, "comum", json!({"plannedFor": HOJE, "deadline": AMANHA})).await;
    criar(&pool, "fatal longe", json!({"plannedFor": HOJE, "deadline": "2099-01-01", "description": "#fatal"})).await;
    let real = criar(&pool, "de fora amanhã", json!({"plannedFor": HOJE, "deadline": AMANHA})).await;
    focar(&pool, &real, json!({"prazoTipo": "real"})).await;
    criar(&pool, "fatal amanhã", json!({"plannedFor": HOJE, "deadline": AMANHA, "description": "#fatal"})).await;
    criar(&pool, "às dez", json!({"plannedFor": HOJE, "plannedTime": "10:00"})).await;
    let v = ver(&pool).await;
    assert_eq!(titulos(&v), ["às dez", "de fora amanhã", "fatal amanhã", "regar", "comum", "fatal longe"]);
}

#[tokio::test]
async fn o_que_o_claude_faz_sai_da_fila() {
    let pool = banco("claude").await;
    let comum = criar(&pool, "do claude", json!({"deadline": HOJE})).await;
    let fatal = criar(&pool, "fatal hoje", json!({"deadline": HOJE, "description": "#fatal"})).await;
    let longe = criar(&pool, "claude para depois", json!({"plannedFor": AMANHA})).await;
    let andando = criar(&pool, "andando", json!({"plannedFor": HOJE})).await;
    for id in [&comum, &fatal, &longe, &andando] {
        focar(&pool, id, json!({"quemFaz": "claude"})).await;
    }
    timeentries::iniciar(&pool, &andando).await.unwrap();
    let v = ver(&pool).await;
    assert_eq!(titulos(&v), ["andando", "fatal hoje"]);
    let dele: Vec<&str> = v["doClaude"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert_eq!(dele, ["do claude"], "só o que seria de hoje");
    assert_eq!(v["doClaude"][0]["foco"]["quemFaz"], "claude");
}

#[tokio::test]
async fn banco_sem_as_linhas_novas() {
    let pool = banco("vazio-novo").await;
    let v = ver(&pool).await;
    assert_eq!(
        v["dia"],
        json!({"modo": "normal", "escolhidas": [], "comecou": false, "fechou": false, "primeiroPasso": null, "primeiraHora": null})
    );
    assert_eq!((&v["capturas"], &v["diasFora"], &v["doClaude"]), (&json!(0), &json!(0), &json!([])));
    assert_eq!((&v["proximoCompromisso"], &v["contadorParou"]), (&Value::Null, &Value::Null));
}

#[tokio::test]
async fn capturas_e_dias_fora() {
    let pool = banco("dias-fora").await;
    // 16/09 às 23h30 em São Paulo (já é dia 17 em UTC).
    let visto = Ms::de_iso("2026-09-17T02:30:00.000Z").unwrap();
    tarefas_dados::capturas::criar(&pool, "ideia ção 💡", "tela", None, visto).await.unwrap();
    let v = agora::montar(&pool, "2026-09-19", Ms::agora()).await.unwrap();
    assert_eq!((&v["capturas"], &v["diasFora"]), (&json!(1), &json!(3)));
    assert_eq!(ver(&pool).await["diasFora"], 0);
}

#[tokio::test]
async fn proximo_compromisso_pela_hora_de_sao_paulo() {
    let pool = banco("compromisso").await;
    tarefas_dados::ics::definir_url(&pool, "http://127.0.0.1:9/c.ics").await.unwrap();
    let ev = |h: &str, t: &str| json!({"inicio": format!("2026-09-16T{h}"), "fim": "2026-09-16T23:00", "titulo": t});
    let cache = json!({"de": HOJE, "ate": HOJE, "eventos": [ev("18:00", "depois"), ev("15:00", "reunião"), ev("09:00", "já foi")]});
    tarefas_dados::ics::gravar_eventos(&pool, &cache.to_string()).await.unwrap();
    let as_14h25 = Ms::de_iso("2026-09-16T17:25:00.000Z").unwrap();
    let v = agora::montar(&pool, HOJE, as_14h25).await.unwrap();
    assert_eq!(v["proximoCompromisso"], json!({"title": "reunião", "hora": "15:00", "faltamMin": 35}));
}

#[tokio::test]
async fn handoff_so_nas_primeiras_da_fila() {
    let pool = banco("handoff").await;
    for n in 0..13 {
        criar(&pool, &format!("t{n}"), json!({"plannedFor": HOJE, "sourcePath": "E:\\pasta-que-nao-existe-123"})).await;
    }
    let v = ver(&pool).await;
    assert_eq!(v["fila"].as_array().unwrap().len(), 13);
    assert_eq!(v["fila"][12]["handoff"], Value::Null);
}

#[tokio::test]
async fn contador_que_parou_com_a_conversa() {
    let pool = banco("sessao").await;
    let id = criar(&pool, "t", json!({"plannedFor": HOJE})).await;
    let agora_ms = Ms::agora();
    let entrada = |inicio: i64, fim: i64, motivo: &str| TimeEntryNova {
        task_id: id.clone(),
        started_at: Ms(inicio),
        ended_at: Some(Ms(fim)),
        end_reason: Some(motivo.into()),
    };
    let fim = agora_ms.0 - 60_000;
    timeentries::criar(&pool, entrada(fim - 60_000, fim, "sessao_encerrada")).await.unwrap();
    let v = agora::montar(&pool, HOJE, agora_ms).await.unwrap();
    assert_eq!(v["contadorParou"], json!({"taskId": id, "em": fim}));
    let tarde = agora::montar(&pool, HOJE, Ms(fim + 13 * 3_600_000)).await.unwrap();
    assert_eq!(tarde["contadorParou"], Value::Null, "velho demais");
    timeentries::criar(&pool, entrada(fim, fim + 1000, "pausada")).await.unwrap();
    assert_eq!(ver(&pool).await["contadorParou"], Value::Null, "depois disso a pessoa parou por conta própria");
}

#[tokio::test]
async fn trocar_de_tarefa_grava_trocou() {
    let pool = banco("trocou").await;
    let a = criar(&pool, "a", json!({})).await;
    let b = criar(&pool, "b", json!({})).await;
    timeentries::iniciar(&pool, &a).await.unwrap();
    timeentries::iniciar(&pool, &b).await.unwrap();
    let motivo: Option<String> = sqlx::query_scalar(r#"SELECT "endReason" FROM "TimeEntry" WHERE "taskId" = ?"#)
        .bind(&a)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(motivo.as_deref(), Some("trocou"));
}

#[tokio::test]
async fn parar_guarda_onde_parei_e_devolve_o_de_antes() {
    let pool = banco("parar-nota").await;
    let a = criar(&pool, "a", json!({"plannedFor": HOJE})).await;
    focar(&pool, &a, json!({"proximoPasso": "abrir o ofício"})).await;
    let parar = async |c: Value| corpo(agora::parar(&pool, Request::new(Body::from(c.to_string()))).await).await;
    timeentries::iniciar(&pool, &a).await.unwrap();

    let longo = "é".repeat(281);
    assert_eq!(parar(json!({"taskId": a, "proximoPasso": longo})).await.0, 400);
    assert!(timeentries::aberta(&pool).await.unwrap().is_some(), "texto recusado não para o contador");

    let pedido = json!({"taskId": a, "ondeParei": "li até a cláusula 4 ✅", "proximoPasso": "revisar a 5"});
    let (status, v) = parar(pedido.clone()).await;
    assert_eq!((status, &v["parou"]), (200, &json!(true)));
    assert_eq!(v["antes"], json!({"ondeParei": null, "proximoPasso": "abrir o ofício"}));
    assert_eq!(ver(&pool).await["fila"][0]["foco"]["ondeParei"], "li até a cláusula 4 ✅");
    assert_eq!(parar(pedido).await.1["parou"], false, "clique repetido");
    assert!(parar(json!({"taskId": "nao-existe", "ondeParei": "x"})).await.0 == 400);
}
