//! `GET /api/pastas`, em banco e raiz temporários. A medição contra pastas de verdade é `#[ignore]`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::pastas::{montar, nome_legivel};
use crate::testes_agora::{banco, criar};

const HOJE: &str = "2026-12-28";

fn raiz(nome: &str) -> PathBuf {
    let r = std::env::temp_dir().join(format!("tarefas-pastas-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(&r).unwrap();
    r
}

/// Cria a pasta; com `handoff`, grava o `_HANDOFF.md`.
fn pasta(raiz: &Path, caminho: &str, handoff: Option<&str>) -> String {
    let d = caminho.split('/').fold(raiz.to_path_buf(), |d, p| d.join(p));
    std::fs::create_dir_all(&d).unwrap();
    if let Some(h) = handoff {
        std::fs::write(d.join("_HANDOFF.md"), h).unwrap();
    }
    d.to_string_lossy().into_owned()
}

/// O caminho como o Claude Code o grava: o nome inteiro (o `TEMP` pode vir no formato curto).
fn real(caminho: &str) -> String {
    let r = std::fs::canonicalize(caminho).unwrap().to_string_lossy().into_owned();
    r.trim_start_matches(r"\\?\").to_string()
}

async fn ver(pool: &SqlitePool, raiz: &Path) -> Value {
    montar(pool, raiz.to_path_buf(), HOJE).await.unwrap()
}

fn nomes(v: &Value, secao: &str) -> Vec<String> {
    v[secao].as_array().unwrap().iter().map(|p| p["nome"].as_str().unwrap().to_string()).collect()
}

fn achar<'a>(v: &'a Value, nome: &str) -> &'a Value {
    ["atencao", "emDia", "semHandoff"]
        .iter()
        .flat_map(|s| v[*s].as_array().unwrap())
        .find(|p| p["nome"] == nome)
        .unwrap_or_else(|| panic!("{nome} não veio: {v}"))
}

const PASSO: &str = "PRÓXIMO: abrir o portal | 2026-12-27\n";

#[test]
fn nome_da_pasta() {
    let n = |c: &str| nome_legivel(Path::new(c));
    assert_eq!(n("x/2026-12-03-carta-da-reunião"), "Carta da reunião");
    assert_eq!(n("x/2026-12 compra_x"), "Compra_x");
    assert_eq!(n("x/_segundo-cerebro"), "Segundo cerebro");
    assert_eq!(n("x/2026-12-03"), "2026-12-03", "só data: fica como está");
    assert_eq!(n("x/pedido-90012-2026"), "Pedido 90012 2026");
}

#[tokio::test]
async fn vazio() {
    let pool = banco("pastas-vazio").await;
    let v = ver(&pool, &raiz("vazio")).await;
    assert_eq!(v, json!({ "hoje": HOJE, "atencao": [], "emDia": [], "semHandoff": [], "areas": [] }));
}

#[tokio::test]
async fn um_motivo_por_pasta_e_o_mais_grave_primeiro() {
    let pool = banco("pastas-motivos").await;
    let r = raiz("motivos");
    let com = |prazo: &str| format!("# x\n{PASSO}PRAZO: {prazo} | entregar\n");
    let vencida = pasta(&r, "financas/vencida", Some(&com("2026-12-20")));
    let segue = pasta(&r, "musica/segue", Some(&format!("{}PRAZO: 2026-12-30 | b\n", com("2026-12-20"))));
    pasta(&r, "musica/sem-tarefa", Some(&com("2026-12-28 10:00")));
    let diverge = pasta(&r, "atelier/diverge", Some(&com("2026-12-30")));
    let bate = pasta(&r, "produtos/bate", Some(&com("2026-12-30")));
    let meta = pasta(&r, "produtos/meta", Some(&com("2026-12-30")));
    let etapa = pasta(&r, "produtos/etapa", Some(&com("2026-12-30")));
    let sem_passo = pasta(&r, "comercial/sem-passo", Some("# só o título\n"));
    let fim = pasta(&r, "comercial/fim", Some("**Status:** encerrado\nPRAZO: 2026-12-01 | velho\n"));
    pasta(&r, "comercial/passada", Some(&com("2026-12-01")));

    criar(&pool, "v", json!({ "sourcePath": vencida })).await;
    criar(&pool, "g", json!({ "sourcePath": segue, "deadline": "2026-12-30" })).await;
    let atrasada = criar(&pool, "d", json!({ "sourcePath": diverge, "deadline": "2027-01-05" })).await;
    criar(&pool, "preparar", json!({ "sourcePath": diverge, "deadline": "2026-12-29" })).await;
    criar(&pool, "b1", json!({ "sourcePath": bate, "deadline": "2027-01-05" })).await;
    criar(&pool, "b2", json!({ "sourcePath": bate, "deadline": "2026-12-30" })).await;
    let m = criar(&pool, "m", json!({ "sourcePath": meta, "deadline": "2027-01-05" })).await;
    let campos = crate::foco::ler(json!({ "prazoTipo": "meta" }).as_object().unwrap()).unwrap();
    crate::foco::gravar(&pool, &m, campos, "ui").await.unwrap();
    criar(&pool, "e", json!({ "sourcePath": etapa, "deadline": "2026-12-29" })).await;
    criar(&pool, "s", json!({ "sourcePath": sem_passo })).await;
    criar(&pool, "f", json!({ "sourcePath": fim })).await;

    let v = ver(&pool, &r).await;
    assert_eq!(nomes(&v, "atencao"), ["Vencida", "Sem tarefa", "Diverge", "Meta", "Sem passo"], "{v}");
    let ids: Vec<&str> = v["atencao"].as_array().unwrap().iter().map(|p| p["selo"]["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["prazo-vencido", "prazo-sem-tarefa", "prazo-diferente", "prazo-diferente", "sem-passo"]);
    assert_eq!(achar(&v, "Vencida")["selo"]["frase"], "The handoff has a deadline of Dec 20, which has passed.");
    assert_eq!(achar(&v, "Segue")["prazos"], json!([{ "data": "2026-12-30", "hora": null, "texto": "b" }]));
    let d = achar(&v, "Diverge");
    assert_eq!(d["selo"]["frase"], "The handoff says Dec 30 and the task says Jan 5.");
    assert_eq!(d["divergencias"], json!([{ "prazoDoHandoff": "2026-12-30",
        "tarefa": { "id": atrasada, "title": "d", "deadline": "2027-01-05" } }]));
    for nome in ["Bate", "Etapa", "Fim", "Segue"] {
        assert_eq!(achar(&v, nome)["selo"], Value::Null, "{nome}");
        assert_eq!(achar(&v, nome)["divergencias"], json!([]), "{nome}");
    }
    assert!(nomes(&v, "emDia").contains(&"Fim".to_string()) && achar(&v, "Fim")["encerrado"] == true);
    assert!(!v.to_string().contains("Passada"), "prazo só no passado e sem tarefa não entra");
    assert_eq!(
        v["areas"],
        json!([{ "id": "financas", "n": 1 }, { "id": "musica", "n": 2 }, { "id": "atelier", "n": 1 },
               { "id": "produtos", "n": 3 }, { "id": "comercial", "n": 2 }])
    );
}

#[tokio::test]
async fn uma_linha_por_pasta_conversa_e_sem_handoff() {
    let pool = banco("pastas-juntas").await;
    let r = raiz("juntas");
    let caso = pasta(&r, "financas/2026-11-01-caso-ação-😀", Some(&format!("# x\n{PASSO}")));
    std::fs::write(Path::new(&caso).join("CONTEXT.md"), "# c\n## O que o humano checa\n- o valor\n").unwrap();
    let anexos = pasta(&r, "financas/2026-11-01-caso-ação-😀/anexos", None);
    let solta = pasta(&r, "produtos/solta", None);
    let feita = pasta(&r, "produtos/feita", Some("# x\n"));
    let fora = raiz("juntas-fora");
    let fora = pasta(&fora, "financas/outra", Some("# x\n"));

    let a = criar(&pool, "a", json!({ "sourcePath": caso, "deadline": "2027-01-09" })).await;
    criar(&pool, "b", json!({ "sourcePath": caso.to_uppercase(), "deadline": "2027-01-03" })).await;
    criar(&pool, "c", json!({ "sourcePath": anexos })).await;
    criar(&pool, "relativa", json!({ "sourcePath": "financas/2026-11-01-caso-ação-😀" })).await;
    criar(&pool, "s", json!({ "sourcePath": solta })).await;
    criar(&pool, "pronta", json!({ "sourcePath": feita, "status": "done" })).await;
    criar(&pool, "fora", json!({ "sourcePath": fora })).await;
    criar(&pool, "sumiu", json!({ "sourcePath": r.join("financas").join("nao-existe") })).await;
    criar(&pool, "na raiz", json!({ "sourcePath": r })).await;

    let aqui = real(&caso);
    for (sessao, task, cwd, resumo, quando) in [
        ("s1", Some(a.as_str()), "C:\\outro", "conversa da tarefa", 1_000_i64),
        ("s2", None, aqui.as_str(), "aberta na pasta", 2_000),
    ] {
        sqlx::query(r#"INSERT INTO "SessaoClaude" ("id","claudeSessionId","taskId","tituloJanela","cwd","spawnedAt") VALUES (?,?,?,'t',?,0)"#)
            .bind(sessao).bind(sessao).bind(task).bind(cwd).execute(&pool).await.unwrap();
        sqlx::query(r#"INSERT INTO "WorkLog" ("id","sessionId","cwd","summary","createdAt") VALUES (?,?,?,?,?)"#)
            .bind(sessao).bind(sessao).bind(cwd).bind(resumo).bind(quando).execute(&pool).await.unwrap();
    }

    let v = ver(&pool, &r).await;
    assert_eq!((nomes(&v, "emDia"), nomes(&v, "semHandoff")), (vec!["Caso ação 😀".into()], vec!["Solta".into()]), "{v}");
    assert!(nomes(&v, "atencao").is_empty());
    let p = achar(&v, "Caso ação 😀");
    let tarefas: Vec<&str> = p["tarefas"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap()).collect();
    assert_eq!(tarefas, ["b", "a", "c", "relativa"], "prazo mais perto primeiro");
    assert_eq!((&p["passo"], &p["passoData"], &p["subiu"]), (&json!("abrir o portal"), &json!("2026-12-27"), &json!(0)));
    assert_eq!(p["ultimaConversa"]["resumo"], "aberta na pasta", "a mais nova, por tarefa ou pela pasta");
    assert_eq!(p["humanoCheca"], json!(["o valor"]));
    assert_eq!(achar(&v, "Solta")["passo"], Value::Null);
}

#[tokio::test]
async fn handoff_velho() {
    let pool = banco("pastas-velho").await;
    let r = raiz("velho");
    let c = pasta(&r, "financas/caso", Some(&format!("# x\n{PASSO}")));
    criar(&pool, "a", json!({ "sourcePath": c })).await;
    let depois = chrono::Utc::now().timestamp_millis() + 2 * 86_400_000;
    sqlx::query(r#"INSERT INTO "WorkLog" ("id","sessionId","cwd","createdAt") VALUES ('w','w',?,?)"#)
        .bind(real(&c)).bind(depois).execute(&pool).await.unwrap();
    let v = ver(&pool, &r).await;
    assert_eq!(v["atencao"][0]["selo"]["id"], "velho", "{v}");
}

/// Só leitura, contra pastas de verdade e uma CÓPIA do banco. Não imprime conteúdo, só contagens e tempo.
/// `MEDIR_DB=<cópia.db> MEDIR_RAIZ=E:\work cargo test -- --ignored medir --nocapture`.
#[tokio::test]
#[ignore]
async fn medir() {
    let db = std::env::var("MEDIR_DB").expect("MEDIR_DB");
    let r = PathBuf::from(std::env::var("MEDIR_RAIZ").expect("MEDIR_RAIZ"));
    let pool = tarefas_dados::conectar(&db).await.unwrap();
    let tem: i64 = sqlx::query_scalar("SELECT count(*) FROM sqlite_master WHERE name = 'TaskFoco'").fetch_one(&pool).await.unwrap();
    if tem == 0 {
        let sql = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../prisma/migrations/20261229010000_add_foco_captura_dia/migration.sql");
        sqlx::raw_sql(&std::fs::read_to_string(sql).unwrap()).execute(&pool).await.unwrap();
    }
    let hoje = crate::tasks_get::hoje_sp();
    for vez in ["primeira", "segunda"] {
        let t = std::time::Instant::now();
        let v = montar(&pool, r.clone(), &hoje).await.unwrap();
        let n = |s: &str| v[s].as_array().unwrap().len();
        let bytes = v.to_string().len();
        println!("{vez}: {:?}; atencao {} emDia {} semHandoff {}; {bytes} bytes", t.elapsed(), n("atencao"), n("emDia"), n("semHandoff"));
    }
}
