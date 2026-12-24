//! Fatia 2: atividade dos subagentes a partir de transcripts sintéticos em pasta temporária.
//! Nenhum arquivo real do Claude Code é lido; nada de `set_var`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

use crate::orquestrador::{enriquecer, gravar_itens, gravar_rodada, ler_quadro};
use crate::orquestrador_ao_vivo::{Fontes, aguardando_aprovacao, ler_subagentes};

const SESSAO: &str = "00000000-1111-2222-3333-444444444444";
const AGORA: f64 = 1_790_000_000_000.0;
const SEGREDO: &str = "CONTEUDO-FICTICIO-DE-CASO";

fn fontes(nome: &str) -> Fontes {
    let raiz = std::env::temp_dir().join(format!("tarefas-vivo-{nome}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&raiz);
    let aprov = raiz.join("aprovacao");
    fs::create_dir_all(&aprov).unwrap();
    fs::create_dir_all(subagentes(&raiz.join("projects"))).unwrap();
    Fontes { raiz_projetos: raiz.join("projects"), dir_aprovacao: aprov.to_string_lossy().into_owned() }
}

fn subagentes(projetos: &Path) -> PathBuf {
    projetos.join("pasta-ficticia").join(SESSAO).join("subagents")
}

fn marcar_mtime(caminho: &Path, idade_s: u64) {
    let quando = UNIX_EPOCH + Duration::from_millis(AGORA as u64) - Duration::from_secs(idade_s);
    fs::File::options().write(true).open(caminho).unwrap().set_modified(quando).unwrap();
}

fn uso(ferramenta: &str, hora: &str) -> String {
    json!({"type": "assistant", "timestamp": hora, "message": {"model": "modelo-ficticio", "content": [
        {"type": "text", "text": SEGREDO},
        {"type": "tool_use", "name": ferramenta, "input": {"command": SEGREDO}}
    ]}})
    .to_string()
}

fn agente(f: &Fontes, id: &str, descricao: &str, conteudo: &str, idade_s: u64) {
    let pasta = subagentes(&f.raiz_projetos);
    let jsonl = pasta.join(format!("agent-{id}.jsonl"));
    fs::write(&jsonl, conteudo).unwrap();
    marcar_mtime(&jsonl, idade_s);
    let meta = json!({"description": descricao, "model": "sonnet", "toolUseId": "toolu_ficticio"});
    fs::write(pasta.join(format!("agent-{id}.meta.json")), meta.to_string()).unwrap();
}

#[test]
fn estados_ativo_ocioso_parado_e_totais_so_no_parado() {
    let f = fontes("estados");
    let duas = format!("{}\n{}\n", uso("Read", "2026-12-18T10:00:00.000Z"), uso("Bash", "2026-12-18T10:01:30.000Z"));
    agente(&f, "a1", "ativo", &duas, 5);
    agente(&f, "a2", "ocioso", &duas, 60);
    agente(&f, "a3", "parado", &duas, 600);

    let v = ler_subagentes(&f, SESSAO, AGORA);
    let estados: Vec<_> = v.iter().map(|a| (a.agente_id.as_str(), a.estado)).collect();
    assert_eq!(estados, vec![("a1", "ativo"), ("a2", "ocioso"), ("a3", "parado")]);
    assert_eq!(v[0].ultima_ferramenta.as_deref(), Some("Bash"));
    assert_eq!(v[0].ultima_ferramenta_em.as_deref(), Some("2026-12-18T10:01:30.000Z"));
    assert_eq!(v[0].descricao.as_deref(), Some("ativo"));
    assert_eq!(v[0].modelo.as_deref(), Some("sonnet"));
    assert_eq!((v[0].duracao_ms, v[0].ferramentas), (None, None));
    assert_eq!((v[2].duracao_ms, v[2].ferramentas), (Some(90_000), Some(2)));
    assert!(!serde_json::to_string(&v).unwrap().contains(SEGREDO), "conteúdo não sai");
}

#[test]
fn linha_truncada_cauda_grande_e_arquivo_acima_do_teto() {
    let f = fontes("cauda");
    // Última linha ainda sendo escrita, com bytes que nem são UTF-8.
    let mut cortado = format!("{}\n", uso("Grep", "2026-12-18T10:00:00.000Z")).into_bytes();
    cortado.extend_from_slice(b"{\"type\":\"assist\xff");
    agente(&f, "cortado", "cortado", "", 1);
    let caminho = subagentes(&f.raiz_projetos).join("agent-cortado.jsonl");
    fs::write(&caminho, &cortado).unwrap();
    marcar_mtime(&caminho, 1);
    // A ferramenta fica antes dos primeiros 32 KB do fim: a janela dobra até achar.
    let enchimento = json!({"type": "user", "message": {"content": "x".repeat(100_000)}}).to_string();
    let longe = format!("{}\n{enchimento}\n", uso("Edit", "2026-12-18T10:00:00.000Z"));
    agente(&f, "longe", "longe", &longe, 2);
    // Acima de 1 MB: não acha ferramenta fora da cauda e não totaliza.
    let grande = format!("{}\n{}", uso("Write", "2026-12-18T10:00:00.000Z"), format!("{enchimento}\n").repeat(12));
    agente(&f, "grande", "grande", &grande, 600);

    let v = ler_subagentes(&f, SESSAO, AGORA);
    let de = |id: &str| v.iter().find(|a| a.agente_id == id).unwrap();
    assert_eq!(de("cortado").ultima_ferramenta.as_deref(), Some("Grep"));
    assert_eq!(de("longe").ultima_ferramenta.as_deref(), Some("Edit"));
    assert_eq!(de("grande").ultima_ferramenta, None);
    assert_eq!((de("grande").estado, de("grande").ferramentas), ("parado", None));
}

#[test]
fn sessao_invalida_ou_sem_pasta_da_lista_vazia() {
    let f = fontes("invalida");
    agente(&f, "a1", "d", "{}\n", 1);
    for id in ["..", "sessao-ficticia-1", "../../00000000-1111-2222-3333-4444444444", "99999999-1111-2222-3333-444444444444"] {
        assert!(ler_subagentes(&f, id, AGORA).is_empty(), "{id}");
    }
}

#[test]
fn escrita_posterior_no_transcript_ou_em_subagente_apaga_o_selo() {
    let f = fontes("selo");
    let principal = f.raiz_projetos.join("pasta-ficticia").join(format!("{SESSAO}.jsonl"));
    fs::write(&principal, "{}\n").unwrap();
    let aprov = Path::new(&f.dir_aprovacao).join(format!("{SESSAO}.json"));
    let corpo = json!({"at": "2026-12-18T10:00:00.000Z", "transcript_path": principal.to_string_lossy()});
    fs::write(&aprov, corpo.to_string()).unwrap();
    marcar_mtime(&aprov, 100);

    marcar_mtime(&principal, 200);
    assert!(aguardando_aprovacao(&f, SESSAO, &[], AGORA).is_some(), "nada depois do pedido");
    marcar_mtime(&principal, 50);
    assert_eq!(aguardando_aprovacao(&f, SESSAO, &[], AGORA), None, "transcript andou");

    marcar_mtime(&principal, 200);
    agente(&f, "a1", "d", "{}\n", 50);
    let v = ler_subagentes(&f, SESSAO, AGORA);
    assert_eq!(aguardando_aprovacao(&f, SESSAO, &v, AGORA), None, "subagente andou");
}

async fn banco(nome: &str) -> SqlitePool {
    let caminho = std::env::temp_dir().join(format!("tarefas-vivo-{nome}-{}.db", std::process::id()));
    let _ = fs::remove_file(&caminho);
    fs::File::create(&caminho).unwrap();
    let pool = tarefas_dados::conectar(caminho.to_str().unwrap()).await.unwrap();
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut pastas: Vec<_> = fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    pastas.sort();
    for p in pastas {
        let sql: String = fs::read_to_string(p.join("migration.sql"))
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

#[tokio::test]
async fn quadro_liga_por_id_e_por_descricao_e_separa_os_sem_card() {
    let f = fontes("quadro");
    let linha = format!("{}\n", uso("Read", "2026-12-18T10:00:00.000Z"));
    agente(&f, "porid", "descrição qualquer", &linha, 3);
    agente(&f, "novo", "triar caso fictício", &linha, 4);
    agente(&f, "velho", "triar caso fictício", &linha, 300);
    agente(&f, "solto", "sem item", &linha, 5);
    agente(&f, "feito", "já terminou", &linha, 500);
    let aprov = Path::new(&f.dir_aprovacao).join(format!("{SESSAO}.json"));
    fs::write(&aprov, json!({"at": "2026-12-18T10:00:00.000Z", "message": SEGREDO}).to_string()).unwrap();
    marcar_mtime(&aprov, 1);

    let pool = banco("quadro").await;
    let r = gravar_rodada(&pool, &json!({"sessionId": SESSAO, "dia": "2026-12-18"})).await.unwrap();
    gravar_itens(
        &pool,
        &json!({"rodadaId": r.id, "itens": [
            {"chave": "A", "coluna": "rodando", "agenteId": "porid", "agente": "outro nome"},
            {"chave": "B", "coluna": "rodando", "agente": "triar caso fictício"},
            {"chave": "C", "coluna": "feito", "agente": "já terminou"},
            {"chave": "D", "coluna": "rodando"}
        ]}),
    )
    .await
    .unwrap();

    let mut quadro = ler_quadro(&pool, Some(&r.id)).await.unwrap();
    enriquecer(&mut quadro, &f, AGORA);
    let texto = serde_json::to_string(&quadro).unwrap();
    assert!(!texto.contains(SEGREDO), "{texto}");
    let q: Value = serde_json::from_str(&texto).unwrap();
    let item = |c: &str| q["itens"].as_array().unwrap().iter().find(|i| i["chave"] == c).unwrap().clone();
    assert_eq!(item("A")["atividade"]["agenteId"], "porid");
    assert_eq!(item("B")["atividade"]["agenteId"], "novo", "o mais recente");
    assert!(item("C")["atividade"].is_null(), "fora de rodando");
    assert!(item("D")["atividade"].is_null());
    let soltos: Vec<_> = q["subagentesSemCard"].as_array().unwrap().iter().map(|a| a["agenteId"].clone()).collect();
    assert_eq!(soltos, vec![json!("solto")]);
    assert_eq!(q["aguardandoAprovacao"]["desde"], "2026-12-18T10:00:00.000Z");

    // Rodada fechada: nada é lido.
    gravar_rodada(&pool, &json!({"sessionId": SESSAO, "dia": "2026-12-18", "fase": "fechada"})).await.unwrap();
    let mut quadro = ler_quadro(&pool, Some(&r.id)).await.unwrap();
    enriquecer(&mut quadro, &f, AGORA);
    let q = serde_json::to_value(&quadro).unwrap();
    assert!(q["aguardandoAprovacao"].is_null());
    assert!(q["subagentesSemCard"].as_array().unwrap().is_empty());
    assert!(q["itens"].as_array().unwrap().iter().all(|i| i.get("atividade").is_none()));
}
