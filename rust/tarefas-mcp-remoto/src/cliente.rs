//! `mcp-remoto/oauth/cliente.ts` e `gerar-cliente.ts`: cadastro do ÚNICO cliente OAuth.
//! O segredo só existe no momento da geração; o armazém guarda apenas o hash.
//! Também o `revogar-tudo`, que não existe no TS.

use std::io::Write;
use std::path::{Path, PathBuf};

use crate::armazem::{Armazem, Revogados, aleatorio, relogio_do_sistema};

const JA_EXISTE: &str =
    "Já existe um cliente cadastrado. Para trocar, apague o arquivo oauth.db (isso derruba os tokens).";

/// `(client_id, segredo)`.
pub async fn gerar_cliente(armazem: &Armazem) -> Result<(String, String), String> {
    let id = format!("tarefas-{}", aleatorio(18));
    let segredo = aleatorio(32);
    match armazem.cadastrar_cliente(&id, &segredo).await {
        Ok(true) => Ok((id, segredo)),
        Ok(false) => Err(JA_EXISTE.into()),
        Err(_) => Err("Falha ao gravar o cliente no oauth.db.".into()),
    }
}

/// Gera o cliente em `<dir>/oauth.db` e grava a cópia em `<dir>/cliente-claude.txt` (nunca sobrescreve).
pub async fn gerar_cliente_em(dir: &Path) -> Result<(String, String, PathBuf), String> {
    let arquivo = dir.join("cliente-claude.txt");
    // Antes de cadastrar: se a cópia não puder ser gravada, o segredo não pode se perder.
    if arquivo.exists() {
        return Err("cliente-claude.txt já existe na pasta de dados. Apague o arquivo antes.".into());
    }
    let armazem = Armazem::abrir(&dir.join("oauth.db"), relogio_do_sistema())
        .await
        .map_err(|_| "Falha ao abrir o oauth.db.")?;
    let par = gerar_cliente(&armazem).await;
    armazem.fechar().await;
    let (id, segredo) = par?;
    let texto = format!(
        "client_id: {id}\nclient_secret: {segredo}\n\nApague este arquivo depois de colar os dois valores no Claude.\n"
    );
    let gravado = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&arquivo)
        .and_then(|mut f| f.write_all(texto.as_bytes()));
    if gravado.is_err() {
        eprintln!("Não foi possível gravar a cópia em disco; anote os valores da tela.");
    }
    Ok((id, segredo, arquivo))
}

/// Revoga tudo no `<dir>/oauth.db` que já existe. Nunca cria pasta nem banco.
pub async fn revogar_tudo_em(dir: &Path) -> Result<Revogados, String> {
    if !dir.is_dir() {
        return Err(format!("A pasta de dados não existe: {}", dir.display()));
    }
    let caminho = dir.join("oauth.db");
    if !caminho.is_file() {
        return Err(format!("Não há oauth.db em {}. Nada foi criado.", dir.display()));
    }
    let falha = |_| "Falha ao revogar: o oauth.db não abriu, está ocupado ou é de outro formato.".to_string();
    let armazem = Armazem::abrir_existente(&caminho, relogio_do_sistema()).await.map_err(falha)?;
    let resultado = armazem.revogar_tudo().await.map_err(falha);
    armazem.fechar().await;
    resultado
}
