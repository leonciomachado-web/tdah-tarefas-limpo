//! Sem argumentos, sobe o conector em 127.0.0.1, SEMPRE atrás do OAuth com o Google. Nenhuma variável
//! nem flag desliga a autenticação ou troca o Google. Faltou configuração: sai com erro.
//! Subcomandos: `gerar-cliente` e `revogar-tudo`.

use std::future::Future;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use tarefas_mcp_remoto::abrir::{APP_LOCAL, Abrir};
use tarefas_mcp_remoto::abrir_pool_leitura;
use tarefas_mcp_remoto::armazem::{Armazem, relogio_do_sistema};
use tarefas_mcp_remoto::cliente::{gerar_cliente_em, revogar_tudo_em};
use tarefas_mcp_remoto::config::{HOST, ler_config, ler_config_auth, ler_credenciais_google_com_arquivo};
use tarefas_mcp_remoto::ferramentas::Contexto;
use tarefas_mcp_remoto::identidade::IdentidadeGoogle;
use tarefas_mcp_remoto::oauth::montar_com_abrir;
use tarefas_mcp_remoto::servidor::{PRAZOS, servir};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match args.as_slice() {
        [] => no_ar(),
        [c] if c == "gerar-cliente" => gerar_cliente(),
        [c] if c == "revogar-tudo" => revogar_tudo(),
        _ => {
            eprintln!("Uso: tarefas-mcp-remoto [gerar-cliente | revogar-tudo]");
            ExitCode::from(2)
        }
    }
}

fn no_ar() -> ExitCode {
    let resultado = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|_| "Falha ao iniciar.".to_string())
        .and_then(|r| r.block_on(subir()));
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => falhar(e),
    }
}

/// A ordem importa: tudo é conferido antes de abrir a porta, e nada é criado se faltar algo.
async fn subir() -> Result<(), String> {
    let env = |nome: &str| std::env::var(nome).ok();
    let config = ler_config(&env)?;
    let auth = ler_config_auth(&env, config.porta)?;
    let dados = auth.caminho_oauth_db.parent().ok_or("TAREFAS_REMOTO_DADOS inválida.")?;
    let (client_id, segredo) = ler_credenciais_google_com_arquivo(&env, &dados.join(".env"))?;

    const SEM_CLIENTE: &str = "Nenhum cliente OAuth cadastrado. Rode antes: tarefas-mcp-remoto gerar-cliente";
    if !auth.caminho_oauth_db.is_file() {
        return Err(SEM_CLIENTE.into());
    }
    let falha_oauth = |_| "Falha ao abrir o oauth.db.".to_string();
    let armazem = Arc::new(Armazem::abrir(&auth.caminho_oauth_db, relogio_do_sistema()).await.map_err(falha_oauth)?);
    if !armazem.existe_cliente().await.map_err(falha_oauth)? {
        return Err(SEM_CLIENTE.into());
    }
    let pool = abrir_pool_leitura(&config.caminho_db).await.map_err(|_| "Falha ao abrir o banco.")?;
    let identidade = Arc::new(IdentidadeGoogle::nova(client_id, segredo, auth.redirect_uri_google.clone())?);
    let ctx = Contexto { pool, permitidos: config.workspaces_permitidos.clone() };
    // Só o valor exato "1" liga a página que abre sessão no PC.
    let abrir = if env("TAREFAS_REMOTO_ABRIR").as_deref() == Some("1") {
        Some(Arc::new(Abrir::novo(
            ctx.clone(),
            armazem.clone(),
            identidade.clone(),
            auth.email_permitido.clone(),
            auth.url_publica.clone(),
            APP_LOCAL.into(),
            relogio_do_sistema(),
        )?))
    } else {
        None
    };
    println!("página de abrir sessão: {}", if abrir.is_some() { "ligada" } else { "desligada" });
    let app = montar_com_abrir(ctx, config.hosts_permitidos.clone(), &auth, armazem.clone(), identidade, abrir);

    let ouvinte = tokio::net::TcpListener::bind((HOST, config.porta))
        .await
        .map_err(|e| format!("falha ao abrir a porta {}: {}", config.porta, e.kind()))?;
    println!(
        "ouvindo em http://{HOST}:{}/mcp (workspaces: {}; emissor: {})",
        config.porta,
        config.workspaces_permitidos.join(","),
        auth.url_publica
    );
    servir(ouvinte, app, PRAZOS, async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await;
    armazem.fechar().await;
    Ok(())
}

/// Lê `TAREFAS_REMOTO_DADOS` e roda o subcomando.
fn na_pasta_de_dados<T, F>(acao: impl FnOnce(PathBuf) -> F) -> Result<T, String>
where
    F: Future<Output = Result<T, String>>,
{
    let dir = std::env::var_os("TAREFAS_REMOTO_DADOS")
        .filter(|v| !v.is_empty())
        .ok_or("Defina TAREFAS_REMOTO_DADOS com a pasta (fora do git) onde fica o oauth.db.")?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| "Falha ao iniciar.".to_string())?
        .block_on(acao(PathBuf::from(dir)))
}

fn falhar(e: String) -> ExitCode {
    eprintln!("{e}");
    ExitCode::FAILURE
}

/// Vale com o servidor no ar: é o mesmo banco, numa transação só.
fn revogar_tudo() -> ExitCode {
    match na_pasta_de_dados(|d| async move { revogar_tudo_em(&d).await }) {
        Ok(r) => {
            println!(
                "Revogados: {} tokens de acesso, {} de renovação, {} códigos pendentes e {} logins pendentes.",
                r.acessos, r.renovacoes, r.codigos, r.logins
            );
            println!("O cliente OAuth foi mantido.");
            ExitCode::SUCCESS
        }
        Err(e) => falhar(e),
    }
}

/// Rode no SEU terminal, não por sessão do Claude: o segredo aparece uma vez na tela.
fn gerar_cliente() -> ExitCode {
    match na_pasta_de_dados(|d| async move { gerar_cliente_em(&d).await }) {
        Ok((id, segredo, arquivo)) => {
            println!("Cliente criado. Cole estes dois valores no Claude (Use your own OAuth client):");
            println!("  client_id:     {id}");
            println!("  client_secret: {segredo}");
            println!("Cópia em {} (apague depois).", arquivo.display());
            ExitCode::SUCCESS
        }
        Err(e) => falhar(e),
    }
}
