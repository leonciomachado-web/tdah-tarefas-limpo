//! `lib/jobBackstop.ts` + `scripts/job-backstop.ts`: para cada transcript de
//! sessão parado há mais de 6h sem WorkLog, grava um stub (`source: "backstop"`)
//! com o `cwd` lido do começo do arquivo.

use std::fs;
use std::io::Read;
use std::path::Path;

use tarefas_dados::tempo::Ms;
use tarefas_dados::worklog::{self, WorkLogNovo};
use tarefas_dados::{Erro, Resultado, SqlitePool, arquivo, jobrun};
use tarefas_transcripts::json;

use crate::comum::{com_retry, dia_logico};

pub const NOME: &str = "backstop";
pub const VAR_PING: &str = "TAREFAS_BACKSTOP_PING";
/// `RAIZ_PROJECTS` de `scripts/job-backstop.ts`. `None`: não há pasta configurada.
pub fn raiz_projetos() -> Option<String> {
    tarefas_dados::local::transcripts_do_backstop(tarefas_transcripts::sistema::raiz_transcripts)
}

const SEIS_HORAS_MS: f64 = 6.0 * 60.0 * 60.0 * 1000.0;
const PREFIXO_BYTES: usize = 65536;

pub struct Saida {
    pub ok: bool,
    pub stubs: u64,
}

impl Saida {
    pub fn linha(&self) -> String {
        let status = if self.ok { "ok" } else { "error" };
        format!("job-backstop: {status} ({} stub(s))", self.stubs)
    }
}

struct ArquivoSessao {
    session_id: String,
    caminho: std::path::PathBuf,
    mtime_ms: f64,
}

/// O tipo do `Dirent` do libuv no Windows: qualquer reparse point é link (nem
/// pasta nem arquivo). O `file_type()` do Rust só chama de link os de nome
/// substituto; por isso os atributos crus.
#[cfg(windows)]
fn tipo(e: &fs::DirEntry) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    const DIRETORIO: u32 = 0x10;
    const REPARSE: u32 = 0x400;
    match e.metadata() {
        Ok(m) => {
            let a = m.file_attributes();
            if a & REPARSE != 0 {
                (false, false)
            } else {
                (a & DIRETORIO != 0, a & DIRETORIO == 0)
            }
        }
        Err(_) => (false, false),
    }
}

#[cfg(not(windows))]
fn tipo(e: &fs::DirEntry) -> (bool, bool) {
    e.file_type().map(|t| (t.is_dir(), t.is_file())).unwrap_or((false, false))
}

/// `stat.mtimeMs` do Node no Windows: FILETIME (100 ns) em segundos e
/// nanossegundos, depois `s * 1e3 + ns / 1e6` em double.
#[cfg(windows)]
fn mtime_ms(m: &fs::Metadata) -> f64 {
    use std::os::windows::fs::MetadataExt;
    const EPOCA: i64 = 116_444_736_000_000_000;
    let t = m.last_write_time() as i64 - EPOCA;
    let s = t.div_euclid(10_000_000);
    let ns = t.rem_euclid(10_000_000) * 100;
    s as f64 * 1e3 + ns as f64 / 1e6
}

#[cfg(not(windows))]
fn mtime_ms(m: &fs::Metadata) -> f64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as f64 * 1e3 + d.subsec_nanos() as f64 / 1e6)
        .unwrap_or(f64::NAN)
}

/// `listarArquivosDeSessao`: `raiz/<pasta>/*.jsonl`, um nível só. Pasta
/// ilegível é pulada; `statSync` que falha derruba o job (no TS, também).
fn listar(raiz: &Path) -> Result<Vec<ArquivoSessao>, String> {
    let Ok(ler) = fs::read_dir(raiz) else { return Ok(Vec::new()) };
    let pastas: Vec<_> = ler.filter_map(|e| e.ok()).filter(|e| tipo(e).0).map(|e| e.path()).collect();
    let mut saida = Vec::new();
    for pasta in pastas {
        let Ok(ler) = fs::read_dir(&pasta) else { continue };
        let nomes: Vec<String> = ler
            .filter_map(|e| e.ok())
            .filter(|e| tipo(e).1)
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".jsonl"))
            .collect();
        for nome in nomes {
            let caminho = pasta.join(&nome);
            let m = fs::metadata(&caminho).map_err(|e| format!("{e}: {}", caminho.display()))?;
            saida.push(ArquivoSessao {
                session_id: nome[..nome.len() - ".jsonl".len()].to_string(),
                caminho,
                mtime_ms: mtime_ms(&m),
            });
        }
    }
    Ok(saida)
}

/// `extrairCwdDoInicio`: só os primeiros 64 KB, UTF-8 com troca do inválido
/// por U+FFFD, uma linha por `\n`, o primeiro `cwd` texto de nível de cima.
/// Fica em UTF-16: pode trazer surrogate solto, como no JS.
fn extrair_cwd(caminho: &Path) -> json::Utf16 {
    let Ok(mut f) = fs::File::open(caminho) else { return Vec::new() };
    let mut buf = Vec::with_capacity(PREFIXO_BYTES);
    if (&mut f).take(PREFIXO_BYTES as u64).read_to_end(&mut buf).is_err() {
        return Vec::new();
    }
    let texto = String::from_utf8_lossy(&buf);
    for linha in texto.split('\n') {
        if let Some(v) = json::parse(linha)
            && let Some(cwd) = v.get("cwd").and_then(|c| c.str())
        {
            return cwd.clone();
        }
    }
    Vec::new()
}

/// `runJobBackstop(projectsRoot, agoraMs)`.
pub async fn rodar(pool: &SqlitePool, raiz: &str, agora: Ms) -> Resultado<Saida> {
    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;

    let tentativa = async {
        let arquivos = listar(Path::new(raiz)).map_err(Erro::Recusa)?;
        let agora_f = agora.0 as f64;
        let antigos: Vec<_> = arquivos.into_iter().filter(|a| agora_f - a.mtime_ms > SEIS_HORAS_MS).collect();
        // `process.env.TAREFAS_ARQUIVO_DB` vazio é falso no JS.
        let caminho_arq = std::env::var("TAREFAS_ARQUIVO_DB").ok().filter(|c| !c.is_empty());
        let arquivadas = arquivo::sessoes_com_worklog_arquivado(caminho_arq.as_deref()).await?;

        let mut gravados = 0u64;
        for a in antigos {
            let ja_tem = com_retry(|| worklog::primeiro_da_sessao(pool, &a.session_id)).await?;
            if ja_tem.is_some() || arquivadas.contains(&a.session_id) {
                continue;
            }
            // O Prisma recusa texto com surrogate solto: o create lança e o job vira "error".
            let cwd = String::from_utf16(&extrair_cwd(&a.caminho))
                .map_err(|_| Erro::Recusa(format!("cwd com surrogate solto em {}", a.session_id)))?;
            com_retry(|| {
                worklog::criar(
                    pool,
                    WorkLogNovo {
                        session_id: a.session_id.clone(),
                        prompt_id: None,
                        cwd: cwd.clone(),
                        workspace: None,
                        summary: None,
                        source: Some("backstop".to_string()),
                    },
                )
            })
            .await?;
            gravados += 1;
        }
        let detalhe = format!("{gravados} stub(s) gravado(s)");
        com_retry(|| jobrun::finalizar(pool, &run.id, "ok", Some(&detalhe))).await?;
        Ok::<u64, Erro>(gravados)
    };
    match tentativa.await {
        Ok(n) => Ok(Saida { ok: true, stubs: n }),
        Err(e) => {
            // D5: o TS grava a mensagem do Prisma ou do fs; aqui vai a do Rust.
            let msg = e.to_string();
            com_retry(|| jobrun::finalizar(pool, &run.id, "error", Some(&msg))).await?;
            Ok(Saida { ok: false, stubs: 0 })
        }
    }
}
