//! Só para a conferência contra o TS: `conferir-job <nome> <agora_ms> [raiz_projects]`
//! roda o job inteiro (linha, ping, código de saída) com o relógio fixo e, no
//! backstop, a pasta de transcripts sintética.

use tarefas_dados::tempo::Ms;
use tarefas_jobs::{Contexto, vigia_prazo_fatal};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // vigia-prazo-fatal <agora_ms> <estado> <url_pushover> <ligar.ps1> [--simular]
    let vigia = match args.as_slice() {
        [n, _, estado, pushover, ligar, resto @ ..] if n == vigia_prazo_fatal::NOME => Some(vigia_prazo_fatal::Caminhos {
            estado: estado.clone(),
            pushover: pushover.clone(),
            ligar: ligar.clone(),
            simular: resto.iter().any(|a| a == "--simular"),
        }),
        _ => None,
    };
    let (nome, agora, raiz) = match args.as_slice() {
        [n, a, ..] if vigia.is_some() => (n, a, None),
        [n, a] => (n, a, None),
        [n, a, r] => (n, a, Some(r.clone())),
        _ => {
            eprintln!("uso: conferir-job <nome> <agora_ms> [raiz_projects]");
            std::process::exit(2);
        }
    };
    let agora: i64 = agora.parse().expect("agora_ms inteiro");
    let ctx = Contexto { agora: Ms(agora), raiz_projects: raiz, vigia };
    std::process::exit(tarefas_jobs::executar(nome, &ctx).await);
}
