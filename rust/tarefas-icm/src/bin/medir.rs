//! Medição em dados reais, só leitura. Imprime contagens; com `--amostra N`, N passos.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use tarefas_icm::{selos, varrer};

const AREAS: &[&str] = &["financas", "musica", "atelier", "produtos", "comercial"];

/// FNV-1a: sorteio que se repete, sem dependência.
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let valor = |nome: &str| args.iter().position(|a| a == nome).and_then(|i| args.get(i + 1)).cloned();
    let raiz = valor("--raiz").unwrap_or_else(|| r"E:\work".to_string());
    let agora = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let hoje = valor("--hoje").unwrap_or_else(|| {
        chrono::DateTime::from_timestamp(agora - 3 * 3600, 0).map_or_else(String::new, |d| d.date_naive().to_string())
    });

    let t = Instant::now();
    let pastas = varrer(Path::new(&raiz), AREAS, &hoje);
    let tempo = t.elapsed();
    let t = Instant::now();
    varrer(Path::new(&raiz), AREAS, &hoje);
    let tempo_cache = t.elapsed();

    let mut regras: BTreeMap<&str, usize> = BTreeMap::new();
    let mut avisos: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut encerrados, mut sem_passo, mut ambiguos, mut ilegiveis, mut contextos) = (0, 0, 0, 0, 0);
    for p in &pastas {
        contextos += usize::from(p.contexto.is_some());
        for s in selos(p, None, &hoje) {
            *avisos.entry(s.id()).or_default() += 1;
        }
        let Some(h) = p.handoff.as_ref().map(|a| &a.conteudo) else { continue };
        ilegiveis += h.prazos.iter().filter(|x| !x.legivel).count();
        match &h.passo {
            _ if h.encerrado => encerrados += 1,
            Some(x) => {
                *regras.entry(x.regra).or_default() += 1;
                ambiguos += usize::from(x.ambiguo);
            }
            None => sem_passo += 1,
        }
    }
    println!("total={} contextos={contextos} encerrados={encerrados} sem_passo={sem_passo} ambiguos={ambiguos} prazos_ilegiveis={ilegiveis}", pastas.len());
    println!("regras={regras:?}");
    println!("selos={avisos:?}");
    println!("tempo={tempo:?} com_cache={tempo_cache:?}");

    let n: usize = valor("--amostra").and_then(|v| v.parse().ok()).unwrap_or(0);
    let semente = valor("--semente").unwrap_or_default();
    let mut ordem: Vec<_> = pastas.iter().collect();
    ordem.sort_by_key(|p| hash(&format!("{semente}{}", p.caminho.display())));
    for p in ordem.into_iter().take(n) {
        let Some(a) = &p.handoff else { continue };
        println!("\n{}", a.caminho.display());
        match &a.conteudo.passo {
            Some(x) => println!("  [{}{} {}] {}", x.regra, if x.ambiguo { " ambiguo" } else { "" }, x.data.as_deref().unwrap_or("-"), x.texto),
            None => println!("  {}", if a.conteudo.encerrado { "ENCERRADO" } else { "SEM PASSO" }),
        }
    }
}
