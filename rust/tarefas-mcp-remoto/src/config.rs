//! `mcp-remoto/config.ts` (servidor, dados e variáveis do OAuth).
//!
//! Tudo aqui é constante ou vem de variável de ambiente explícita. Nada lê o banco.

use std::path::PathBuf;

pub const PORTA_PADRAO: u16 = 3020;
/// Fixo: nunca 0.0.0.0. O túnel aponta para este endereço local.
pub const HOST: &str = "127.0.0.1";

/// `lib/config.ts` (WORKSPACES_CONFIG). Um teste confere esta lista contra o TS.
pub const WORKSPACES: [&str; 6] = ["financas", "atelier", "musica", "produtos", "comercial", "pessoal"];
/// `lib/validation.ts` (STATUSES). Um teste confere esta lista contra o TS.
pub const STATUSES: [&str; 4] = ["todo", "doing", "waiting", "done"];

pub const LIMITE_LINHAS: usize = 50;
pub const LIMITE_PADRAO: usize = 50;
pub const LIMITE_MAXIMO: usize = 200;
/// Teto de caracteres (unidades UTF-16 do JSON final) por chamada. O limite do claude.ai é ~150.000.
pub const TETO_CARACTERES: usize = 60_000;
pub const CORTE_DESCRICAO_LISTA: usize = 500;
pub const CORTE_DESCRICAO_VER: usize = 4_000;

#[derive(Debug, Clone)]
pub struct ConfigRemoto {
    pub porta: u16,
    pub workspaces_permitidos: Vec<String>,
    /// Nomes aceitos no cabeçalho Host (proteção contra DNS rebinding). Sem porta.
    pub hosts_permitidos: Vec<String>,
    /// Caminho do banco (arquivo existente). Sem padrão: nunca adivinhar o banco.
    pub caminho_db: String,
}

/// `lerConfig` do TS. `env` devolve o valor de uma variável, ou `None`.
pub fn ler_config(env: &dyn Fn(&str) -> Option<String>) -> Result<ConfigRemoto, String> {
    let porta = match env("TAREFAS_REMOTO_PORT").filter(|v| !v.is_empty()) {
        None => PORTA_PADRAO,
        Some(v) => v
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| *p >= 1024)
            .ok_or("TAREFAS_REMOTO_PORT inválida (use um número de 1024 a 65535).")?,
    };

    let workspaces_permitidos: Vec<String> = match env("TAREFAS_REMOTO_WORKSPACES").filter(|v| !v.is_empty()) {
        None => WORKSPACES.iter().map(|s| (*s).to_string()).collect(),
        Some(v) => v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect(),
    };
    if workspaces_permitidos.is_empty() {
        return Err("TAREFAS_REMOTO_WORKSPACES não pode ficar vazia.".into());
    }
    for w in &workspaces_permitidos {
        if !WORKSPACES.contains(&w.as_str()) {
            return Err(format!("Workspace desconhecido em TAREFAS_REMOTO_WORKSPACES: {w}"));
        }
    }

    let mut hosts_permitidos: Vec<String> = ["localhost", "127.0.0.1", "[::1]"].map(str::to_string).to_vec();
    if let Some(v) = env("TAREFAS_REMOTO_HOSTS").filter(|v| !v.is_empty()) {
        for h in v.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
            if !h.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-') {
                return Err(format!("Host inválido em TAREFAS_REMOTO_HOSTS: {h}"));
            }
            hosts_permitidos.push(h);
        }
    }

    let caminho_db = env("TAREFAS_REMOTO_DB")
        .filter(|v| !v.is_empty())
        .ok_or("Defina TAREFAS_REMOTO_DB com o caminho do banco (arquivo existente).")?;
    let sem_prefixo = caminho_db.strip_prefix("file:").unwrap_or(&caminho_db);
    if !std::path::Path::new(sem_prefixo).is_file() {
        return Err("TAREFAS_REMOTO_DB não aponta para um arquivo existente.".into());
    }

    Ok(ConfigRemoto { porta, workspaces_permitidos, hosts_permitidos, caminho_db: sem_prefixo.to_string() })
}

// ---------------------------------------------------------------- OAuth (etapa 4)

pub const REDIRECT_CLAUDE: &str = "https://claude.ai/api/mcp/auth_callback";

#[derive(Debug, Clone)]
pub struct ConfigAuth {
    /// Sem caminho nem barra final; é o emissor do OAuth.
    pub url_publica: String,
    /// `url_publica` + `/mcp` (campo `resource`: igual à URL digitada no Claude).
    pub url_recurso: String,
    pub host_publico: String,
    pub email_permitido: String,
    pub caminho_oauth_db: PathBuf,
    pub redirect_uri_google: String,
    /// Comparação exata. Em produção só o endereço do Claude.
    pub redirect_uris_claude: Vec<String>,
}

/// `^[^\s@]+@[^\s@]+\.[^\s@]+$`
fn email_ok(s: &str) -> bool {
    if s.chars().any(char::is_whitespace) {
        return false;
    }
    let Some((local, dominio)) = s.split_once('@') else { return false };
    let bytes = dominio.as_bytes();
    !local.is_empty() && !dominio.contains('@') && bytes.len() >= 3 && bytes[1..bytes.len() - 1].contains(&b'.')
}

/// `lerConfigAuth` do TS. Sem padrão para e-mail e pasta de dados: falha fechada.
pub fn ler_config_auth(env: &dyn Fn(&str) -> Option<String>, porta: u16) -> Result<ConfigAuth, String> {
    let bruta = env("TAREFAS_REMOTO_URL_PUBLICA")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| format!("http://localhost:{porta}"));
    let u = url::Url::parse(&bruta).map_err(|_| "TAREFAS_REMOTO_URL_PUBLICA inválida.")?;
    let host = u.host_str().filter(|h| !h.is_empty()).ok_or("TAREFAS_REMOTO_URL_PUBLICA inválida.")?.to_string();
    let local = host == "localhost" || host == "127.0.0.1";
    if u.scheme() != "https" && !(local && u.scheme() == "http") {
        return Err("TAREFAS_REMOTO_URL_PUBLICA precisa ser https (só localhost pode ser http).".into());
    }
    if u.path() != "/" || u.query().is_some_and(|q| !q.is_empty()) || u.fragment().is_some_and(|f| !f.is_empty()) {
        return Err("TAREFAS_REMOTO_URL_PUBLICA não pode ter caminho, query nem fragmento.".into());
    }

    let email = env("TAREFAS_REMOTO_EMAIL_PERMITIDO").unwrap_or_default().trim().to_string();
    if !email_ok(&email) {
        return Err("Defina TAREFAS_REMOTO_EMAIL_PERMITIDO com o e-mail único que pode entrar.".into());
    }

    let dir = env("TAREFAS_REMOTO_DADOS")
        .filter(|v| !v.is_empty())
        .ok_or("Defina TAREFAS_REMOTO_DADOS com a pasta (fora do git) onde fica o arquivo do OAuth.")?;
    let dir = std::path::absolute(dir).map_err(|_| "TAREFAS_REMOTO_DADOS inválida.")?;

    let base = u.origin().ascii_serialization();
    Ok(ConfigAuth {
        url_recurso: format!("{base}/mcp"),
        host_publico: host,
        email_permitido: email,
        caminho_oauth_db: dir.join("oauth.db"),
        redirect_uri_google: format!("{base}/oauth/google/callback"),
        redirect_uris_claude: vec![REDIRECT_CLAUDE.to_string()],
        url_publica: base,
    })
}

/// `GOOGLE_CLIENT_ID` e `GOOGLE_CLIENT_SECRET` de uma fonte só.
pub fn ler_credenciais_google(env: &dyn Fn(&str) -> Option<String>) -> Result<(String, String), String> {
    match (
        env("GOOGLE_CLIENT_ID").filter(|v| !v.is_empty()),
        env("GOOGLE_CLIENT_SECRET").filter(|v| !v.is_empty()),
    ) {
        (Some(id), Some(segredo)) => Ok((id, segredo)),
        _ => Err("Faltam GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET.".into()),
    }
}

/// Como `lerCredenciaisGoogle` do TS: o ambiente vence, o que faltar vem do arquivo.
pub fn ler_credenciais_google_com_arquivo(
    env: &dyn Fn(&str) -> Option<String>,
    arquivo: &std::path::Path,
) -> Result<(String, String), String> {
    let texto = std::fs::read_to_string(arquivo).unwrap_or_default();
    let texto = texto.trim_start_matches('\u{feff}');
    let do_arquivo = |nome: &str| {
        texto
            .lines()
            .filter_map(|l| l.split_once('='))
            .filter(|(k, _)| k.trim() == nome)
            .map(|(_, v)| {
                let v = v.trim();
                let v = v.strip_prefix(['"', '\'']).unwrap_or(v);
                v.strip_suffix(['"', '\'']).unwrap_or(v).to_string()
            })
            .next_back()
    };
    ler_credenciais_google(&|nome| env(nome).filter(|v| !v.is_empty()).or_else(|| do_arquivo(nome)))
        .map_err(|_| "Faltam GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET (no ambiente ou no .env da pasta de dados).".into())
}
