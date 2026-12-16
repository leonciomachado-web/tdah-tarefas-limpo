//! Regras de tempo dos caches (5 s, 30 s) e o LRU, com relógio injetado. A igualdade com o
//! TS fica no `rust/f3/conferir-transcripts.mjs`; aqui só o que depende do relógio.

use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

struct RelogioFixo(f64);
impl Relogio for RelogioFixo {
    fn agora_ms(&self) -> f64 {
        self.0
    }
}

static SEQ: AtomicU32 = AtomicU32::new(0);

fn pasta_temp() -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "tarefas-transcripts-teste-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(p.join("proj")).unwrap();
    p
}

fn id(n: u8) -> String {
    format!("{n:08x}-0000-4000-8000-000000000000")
}

fn linha(sessao: &str, msg: &str) -> String {
    format!(
        "{{\"type\":\"assistant\",\"sessionId\":\"{sessao}\",\"timestamp\":\"2026-11-30T10:20:00Z\",\"message\":{{\"id\":\"{msg}\",\"model\":\"m\",\"usage\":{{\"input_tokens\":3}}}}}}\n"
    )
}

fn escrever(raiz: &Path, sessao: &str, msg: &str) {
    fs::write(raiz.join("proj").join(format!("{sessao}.jsonl")), linha(sessao, msg)).unwrap();
}

#[test]
fn descoberta_refaz_no_miss_so_depois_de_5s_e_vence_em_30s() {
    let raiz = pasta_temp();
    let r = raiz.to_str().unwrap();
    let mut t = Transcripts::new(RelogioFixo(1_000_000.0));
    escrever(&raiz, &id(1), "a");
    assert!(t.ler_sessao(&id(1), r).is_some());

    escrever(&raiz, &id(2), "b");
    t.relogio_mut().0 += 4_999.0;
    assert!(t.ler_sessao(&id(2), r).is_none(), "índice com menos de 5 s não refaz");
    t.relogio_mut().0 += 1.0;
    assert!(t.ler_sessao(&id(2), r).is_some(), "com 5 s, o miss refaz");

    // Sessão conhecida: o subagente novo só aparece quando o TTL de 30 s vence.
    let sub = raiz.join("proj").join(id(1)).join("subagents");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("agent-x.jsonl"), linha(&id(1), "s")).unwrap();
    t.relogio_mut().0 += 29_999.0;
    assert_eq!(t.ler_sessao(&id(1), r).unwrap().turnos, 1);
    t.relogio_mut().0 += 1.0;
    assert_eq!(t.ler_sessao(&id(1), r).unwrap().turnos, 2);
    let _ = fs::remove_dir_all(&raiz);
}

#[test]
fn varredura_fica_30s_mas_renova_o_mtime_de_quem_esta_na_janela() {
    let raiz = pasta_temp();
    let r = raiz.to_str().unwrap();
    let agora = RelogioReal.agora_ms();
    let mut t = Transcripts::new(RelogioFixo(agora));
    escrever(&raiz, &id(1), "a");
    assert_eq!(t.listar_sessoes_recentes(8.0, r, None).sessoes.len(), 1);

    escrever(&raiz, &id(2), "b");
    t.relogio_mut().0 += 29_999.0;
    let lista = t.listar_sessoes_recentes(8.0, r, Some(agora));
    assert_eq!(lista.sessoes.len(), 1, "arquivo novo espera a varredura vencer");

    // O da janela ganha stat novo mesmo com a varredura em cache.
    let caminho = raiz.join("proj").join(format!("{}.jsonl", id(1)));
    let f = fs::File::options().write(true).open(&caminho).unwrap();
    let novo = SystemTime::now() + std::time::Duration::from_secs(60);
    f.set_modified(novo).unwrap();
    drop(f);
    let lista = t.listar_sessoes_recentes(8.0, r, Some(agora));
    let esperado = mtime_ms(&fs::metadata(&caminho).unwrap()).unwrap();
    assert_eq!(lista.sessoes[0].mtime_mais_recente_ms, esperado);

    t.relogio_mut().0 += 1.0;
    assert_eq!(t.listar_sessoes_recentes(8.0, r, Some(agora)).sessoes.len(), 2);
    let _ = fs::remove_dir_all(&raiz);
}

#[test]
fn lru_tira_a_menos_usada_e_o_uso_renova() {
    let mut lru = Lru::default();
    let entrada = || EntradaCache {
        size: 0,
        mtime_ms: 0.0,
        offset: 0,
        agregado: Arc::new(Agregado::default()),
    };
    for i in 0..CACHE_MAX_ENTRADAS {
        lru.tocar(PathBuf::from(format!("a{i}")), entrada());
    }
    lru.renovar(Path::new("a0"));
    lru.tocar(PathBuf::from("novo"), entrada());
    assert_eq!(lru.mapa.len(), CACHE_MAX_ENTRADAS);
    assert!(lru.get(Path::new("a0")).is_some(), "a0 foi usada por último");
    assert!(lru.get(Path::new("a1")).is_none(), "a1 era a menos usada");
}

#[test]
fn cauda_so_processa_linha_completa() {
    let raiz = pasta_temp();
    let r = raiz.to_str().unwrap();
    let mut t = Transcripts::new(RelogioFixo(0.0));
    let caminho = raiz.join("proj").join(format!("{}.jsonl", id(3)));
    let l = linha(&id(3), "a");
    let (meia, resto) = l.split_at(20);
    fs::write(&caminho, meia).unwrap();
    let s = t.ler_sessao(&id(3), r).unwrap();
    assert_eq!((s.turnos, s.bytes_lidos), (0, 20));
    fs::write(&caminho, format!("{meia}{resto}")).unwrap();
    let s = t.ler_sessao(&id(3), r).unwrap();
    assert_eq!(s.turnos, 1);
    assert!(!s.releitura_completa, "cresceu: lê só a cauda");
    let _ = fs::remove_dir_all(&raiz);
}
