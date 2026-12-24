//! Lado Rust do oráculo (`scripts/oraculo-mcp-remoto.mjs`). Lê `{"nome","args"}` por linha no stdin e
//! devolve `R\t{"ms","erro","texto"}` no stdout. O banco vem do 1º argumento: use sempre uma CÓPIA.
//! 2º argumento opcional: workspaces permitidos, separados por vírgula (padrão: todos).

use std::io::{BufRead, Write};
use std::time::Instant;

use serde_json::{Value, json};
use tarefas_mcp_remoto::abrir_pool_leitura;
use tarefas_mcp_remoto::config::WORKSPACES;
use tarefas_mcp_remoto::ferramentas::{Contexto, executar};

#[tokio::main]
async fn main() {
    let caminho = std::env::args().nth(1).expect("caminho da cópia do banco");
    let ctx = Contexto {
        pool: abrir_pool_leitura(&caminho).await.expect("abrir a cópia"),
        permitidos: match std::env::args().nth(2) {
            Some(lista) => lista.split(',').map(str::to_string).collect(),
            None => WORKSPACES.map(str::to_string).to_vec(),
        },
    };
    for linha in std::io::stdin().lock().lines() {
        let pedido: Value = serde_json::from_str(&linha.expect("stdin")).expect("pedido em JSON");
        let inicio = Instant::now();
        let saida = executar(&ctx, pedido["nome"].as_str().expect("nome"), &pedido["args"]).await;
        let ms = inicio.elapsed().as_secs_f64() * 1000.0;
        let (erro, texto) = match saida {
            Ok(t) => (false, t),
            Err(t) => (true, t),
        };
        println!("R\t{}", json!({"ms": ms, "erro": erro, "texto": texto}));
        std::io::stdout().flush().expect("stdout");
    }
}
