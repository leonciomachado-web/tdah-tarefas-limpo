//! O que depende da máquina: pastas, nome e e-mails. Cada valor vem de uma variável de ambiente; sem ela
//! vale o padrão desta instalação, como antes. Compilado com `TAREFAS_PACOTE=1` (pacote para outra pessoa)
//! não há padrão: o texto fica neutro e a função que depende do valor fica desligada.

/// O padrão desta instalação, ausente no pacote (o texto nem entra no binário).
macro_rules! da_casa {
    ($v:expr) => {
        None
    };
}

const RAIZ_DAS_PASTAS: Option<&str> = da_casa!(r"E:\work");
const TRANSCRIPTS: Option<&str> = da_casa!(r"E:\work\_sistema\claude-home\Projects");
const NOME: Option<&str> = da_casa!("the user");
/// O pedido que abre a conversa sempre foi escrito sem acento.
const NOME_SEM_ACENTO: Option<&str> = da_casa!("the user");
const EMAIL_TRABALHO: Option<&str> = da_casa!("trabalho@example.com");
const EMAIL_PESSOAL: Option<&str> = da_casa!("pessoal@example.com");
const VIGIA_ESTADO: Option<&str> = da_casa!("E:/work/_sistema/rotinas/estado/vigia-prazo-fatal.json");
const VIGIA_LIGAR: Option<&str> = da_casa!(r"E:\work\_sistema\rotinas\twilio-ligar.ps1");
const VIGIA_SAIDA: Option<&str> = da_casa!("E:/work/_sistema/rotinas/estado/tarefas-vigia.json");
const ARQUIVO_DB: Option<&str> = da_casa!("E:/work/_sistema/arquivo-tarefas/arquivo-tarefas.db");

/// `true` no binário compilado para o pacote.
pub const PACOTE: bool = true;

/// A variável, se presente e não vazia; senão o padrão.
pub fn escolher(valor: Option<String>, padrao: Option<&str>) -> Option<String> {
    valor.filter(|v| !v.trim().is_empty()).or_else(|| padrao.map(str::to_string))
}

fn var_ou(nome: &str, padrao: Option<&str>) -> Option<String> {
    escolher(std::env::var(nome).ok(), padrao)
}

/// `\` no lugar de `/` e sem barra no fim, para comparar caminhos por texto.
pub fn sem_barra_no_fim(caminho: &str) -> String {
    caminho.replace('/', "\\").trim_end_matches('\\').to_string()
}

/// A raiz das pastas de trabalho: `TAREFAS_RAIZ_ICM` (testes), senão `TAREFAS_WORKSPACE_ROOT`.
/// `None`: abrir conversa e a leitura das pastas ficam desligados.
pub fn raiz_das_pastas() -> Option<String> {
    var_ou("TAREFAS_RAIZ_ICM", None)
        .or_else(|| var_ou("TAREFAS_WORKSPACE_ROOT", RAIZ_DAS_PASTAS))
        .map(|r| sem_barra_no_fim(&r))
}

/// A pasta dos transcripts que o backstop lê: `TAREFAS_CLAUDE_PROJECTS_DIR`, senão o padrão da casa,
/// senão (só com `TAREFAS_WORKSPACE_ROOT`) a do Claude Code. `None`: backstop desligado.
pub fn transcripts_do_backstop(do_claude: impl FnOnce() -> String) -> Option<String> {
    var_ou("TAREFAS_CLAUDE_PROJECTS_DIR", TRANSCRIPTS)
        .or_else(|| var_ou("TAREFAS_WORKSPACE_ROOT", None).map(|_| do_claude()))
}

/// Como os textos chamam quem usa o app (`TAREFAS_NOME_USUARIO`).
pub fn nome() -> String {
    var_ou("TAREFAS_NOME_USUARIO", NOME).unwrap_or_else(|| "the user".into())
}

/// O mesmo nome, como entra no pedido que abre a conversa.
pub fn nome_no_pedido() -> String {
    var_ou("TAREFAS_NOME_USUARIO", NOME_SEM_ACENTO).unwrap_or_else(|| "the user".into())
}

/// Endereço de cada conta de e-mail, para a tela. Conta sem endereço não aparece.
pub fn emails() -> Vec<(&'static str, String)> {
    [
        ("pessoal", var_ou("TAREFAS_EMAIL_PESSOAL", EMAIL_PESSOAL)),
        ("trabalho", var_ou("TAREFAS_EMAIL_TRABALHO", EMAIL_TRABALHO)),
    ]
    .into_iter()
    .filter_map(|(conta, e)| e.map(|e| (conta, e)))
    .collect()
}

pub fn vigia_estado() -> Option<String> {
    var_ou("TAREFAS_VIGIA_ESTADO", VIGIA_ESTADO)
}

pub fn vigia_ligar() -> Option<String> {
    var_ou("TAREFAS_VIGIA_LIGAR", VIGIA_LIGAR)
}

pub fn vigia_saida() -> Option<String> {
    var_ou("TAREFAS_VIGIA_SAIDA", VIGIA_SAIDA)
}

/// O banco de arquivo das concluídas, que o coletor do vigia também lê.
pub fn arquivo_db() -> Option<String> {
    // Como sempre foi: variável presente, mesmo vazia, vence o padrão.
    std::env::var("TAREFAS_ARQUIVO_DB").ok().or_else(|| ARQUIVO_DB.map(str::to_string))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn variavel_vence_o_padrao_e_vazia_nao_conta() {
        assert_eq!(escolher(Some("x".into()), Some("casa")).as_deref(), Some("x"));
        assert_eq!(escolher(Some("  ".into()), Some("casa")).as_deref(), Some("casa"));
        assert_eq!(escolher(None, Some("casa")).as_deref(), Some("casa"));
        assert_eq!(escolher(None, None), None);
    }

    #[test]
    fn raiz_sem_barra_no_fim() {
        assert_eq!(sem_barra_no_fim("D:/pastas/"), r"D:\pastas");
        assert_eq!(sem_barra_no_fim("D:\\"), "D:");
    }
}
