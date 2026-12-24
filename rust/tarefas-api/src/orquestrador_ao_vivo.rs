//! Quadro do orquestrador, Fatia 2: atividade ao vivo dos subagentes, lida dos arquivos do Claude
//! Code (`<projects>\<hash>\<sid>\subagents\agent-*.jsonl` e `agent-*.meta.json`). Só leitura.
//!
//! Do transcript saem apenas o nome da ferramenta, horas e contagem: nada de entrada nem de saída
//! de ferramenta, nem texto do subagente. Descrição e modelo vêm do `meta.json`. De cada arquivo se
//! lê só a cauda (32 KB, dobrando até 1 MB). Ideias (estado por mtime) de estudos de quadros de
//! código aberto; nenhum código copiado.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, SecondsFormat};
use serde::Serialize;
use serde_json::Value;
use tarefas_transcripts::classificacao::avaliar_aguardando_aprovacao;
use tarefas_transcripts::{mtime_ms, session_id_valido, sistema};

use crate::sanitizar::limpar_linha;

const ATIVO_ATE_MS: f64 = 15_000.0;
const OCIOSO_ATE_MS: f64 = 90_000.0;
const CAUDA_INICIAL: u64 = 32 * 1024;
const CAUDA_MAXIMA: u64 = 1024 * 1024;
const META_MAXIMO: u64 = 64 * 1024;
const CACHE_MS: f64 = 5_000.0;
const CACHE_MAX: usize = 500;
const MAX_SUBAGENTES: usize = 200;
const MAX_NOME: usize = 200;

/// De onde ler. Vem do ambiente na rota; o teste passa pastas temporárias.
#[derive(Clone, Debug)]
pub(crate) struct Fontes {
    pub raiz_projetos: PathBuf,
    pub dir_aprovacao: String,
}

/// `TAREFAS_CLAUDE_PROJECTS_DIR`, senão `CLAUDE_CONFIG_DIR\projects`, senão `.claude\projects`.
pub(crate) fn fontes_do_ambiente() -> Fontes {
    let com_config = std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|v| !v.is_empty());
    let raiz_projetos = match com_config {
        Some(c) if std::env::var_os("TAREFAS_CLAUDE_PROJECTS_DIR").is_none() => Path::new(&c).join("projects"),
        _ => PathBuf::from(sistema::raiz_transcripts()),
    };
    Fontes { raiz_projetos, dir_aprovacao: sistema::diretorio_sidecars_aprovacao() }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Atividade {
    pub agente_id: String,
    pub descricao: Option<String>,
    pub modelo: Option<String>,
    /// `ativo` (até 15 s), `ocioso` (até 90 s) ou `parado`.
    pub estado: &'static str,
    pub ultima_atividade_em: String,
    pub ultima_ferramenta: Option<String>,
    pub ultima_ferramenta_em: Option<String>,
    /// Só em subagente parado cujo arquivo cabe no teto de leitura.
    pub duracao_ms: Option<i64>,
    pub ferramentas: Option<usize>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Aprovacao {
    pub desde: String,
}

/// O que se tira do conteúdo do arquivo (o estado depende da hora e fica fora do cache).
#[derive(Clone, Default)]
struct Resumo {
    ultima_ferramenta: Option<String>,
    ultima_ferramenta_em: Option<String>,
    modelo: Option<String>,
}

#[derive(Clone, Copy, Default)]
struct Totais {
    duracao_ms: Option<i64>,
    ferramentas: usize,
}

type Chave = (PathBuf, u64, u64);

fn cache() -> &'static Mutex<HashMap<Chave, (f64, Resumo, Option<Totais>)>> {
    static C: OnceLock<Mutex<HashMap<Chave, (f64, Resumo, Option<Totais>)>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

fn iso(ms: f64) -> String {
    DateTime::from_timestamp_millis(ms as i64).unwrap_or_default().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Os últimos `n` bytes em linhas JSON. A primeira linha cortada ao meio sai; a que não faz parse
/// (última ainda sendo escrita) é ignorada.
fn linhas_da_cauda(caminho: &Path, tamanho: u64, n: u64) -> std::io::Result<Vec<Value>> {
    let inicio = tamanho.saturating_sub(n);
    let mut f = File::open(caminho)?;
    // Um byte antes do início diz se o corte caiu no começo de uma linha.
    let de = inicio.saturating_sub(1);
    f.seek(SeekFrom::Start(de))?;
    let mut bytes = Vec::new();
    f.take(tamanho - de).read_to_end(&mut bytes)?;
    let corpo: &[u8] = if inicio == 0 {
        &bytes
    } else {
        match bytes.iter().position(|&b| b == b'\n') {
            Some(p) => &bytes[p + 1..],
            None => &[],
        }
    };
    Ok(corpo
        .split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_str::<Value>(&String::from_utf8_lossy(l)).ok())
        .collect())
}

/// Os blocos `tool_use` de uma linha.
fn usos(linha: &Value) -> impl Iterator<Item = &Value> {
    linha["message"]["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|b| b["type"] == "tool_use")
}

fn curto(v: &Value) -> Option<String> {
    let t: String = limpar_linha(v.as_str()?).chars().take(MAX_NOME).collect();
    (!t.is_empty()).then_some(t)
}

fn resumir(caminho: &Path, tamanho: u64) -> Resumo {
    let mut n = CAUDA_INICIAL;
    loop {
        let linhas = linhas_da_cauda(caminho, tamanho, n).unwrap_or_default();
        let mut r = Resumo::default();
        for l in linhas.iter().rev() {
            if r.modelo.is_none() {
                r.modelo = curto(&l["message"]["model"]);
            }
            if r.ultima_ferramenta.is_none()
                && let Some(u) = usos(l).last()
            {
                r.ultima_ferramenta = curto(&u["name"]);
                r.ultima_ferramenta_em = l["timestamp"]
                    .as_str()
                    .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                    .map(|d| iso(d.timestamp_millis() as f64));
            }
        }
        if r.ultima_ferramenta.is_some() || n >= tamanho || n >= CAUDA_MAXIMA {
            return r;
        }
        n = (n * 2).min(CAUDA_MAXIMA);
    }
}

/// Duração e número de ferramentas pelo arquivo inteiro; `None` se passa do teto de leitura.
fn totalizar(caminho: &Path, tamanho: u64) -> Option<Totais> {
    if tamanho > CAUDA_MAXIMA {
        return None;
    }
    let linhas = linhas_da_cauda(caminho, tamanho, tamanho).ok()?;
    let mut horas = linhas
        .iter()
        .filter_map(|l| l["timestamp"].as_str())
        .filter_map(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp_millis());
    let primeira = horas.next();
    let ultima = horas.next_back().or(primeira);
    Some(Totais {
        duracao_ms: primeira.zip(ultima).map(|(a, b)| (b - a).max(0)),
        ferramentas: linhas.iter().map(|l| usos(l).count()).sum(),
    })
}

fn ler_meta(caminho: &Path) -> Value {
    let cabe = fs::metadata(caminho).is_ok_and(|m| m.len() <= META_MAXIMO);
    cabe.then(|| fs::read(caminho).ok())
        .flatten()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Os subagentes da sessão, do mais recente para o mais antigo. Sessão com id fora do formato,
/// pasta ausente ou arquivo ilegível: lista vazia ou parcial, nunca erro.
pub(crate) fn ler_subagentes(fontes: &Fontes, session_id: &str, agora_ms: f64) -> Vec<Atividade> {
    if !session_id_valido(session_id) {
        return Vec::new();
    }
    let mut arquivos: Vec<(f64, u64, String, PathBuf)> = Vec::new();
    for projeto in fs::read_dir(&fontes.raiz_projetos).into_iter().flatten().flatten() {
        let pasta = projeto.path().join(session_id).join("subagents");
        for e in fs::read_dir(pasta).into_iter().flatten().flatten() {
            let nome = e.file_name().to_string_lossy().into_owned();
            let Some(id) = nome.strip_prefix("agent-").and_then(|n| n.strip_suffix(".jsonl")) else {
                continue;
            };
            let Ok(meta) = e.metadata() else { continue };
            let Some(mtime) = mtime_ms(&meta) else { continue };
            arquivos.push((mtime, meta.len(), id.to_string(), e.path()));
        }
    }
    arquivos.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
    arquivos.truncate(MAX_SUBAGENTES);

    let mut guardado = cache().lock().unwrap_or_else(|e| e.into_inner());
    if guardado.len() > CACHE_MAX {
        guardado.clear();
    }
    arquivos
        .into_iter()
        .map(|(mtime, tamanho, id, caminho)| {
            let idade = agora_ms - mtime;
            let estado = if idade <= ATIVO_ATE_MS {
                "ativo"
            } else if idade <= OCIOSO_ATE_MS {
                "ocioso"
            } else {
                "parado"
            };
            let chave = (caminho.clone(), mtime as u64, tamanho);
            let entrada = guardado.entry(chave).or_insert_with(|| (agora_ms, resumir(&caminho, tamanho), None));
            if agora_ms - entrada.0 >= CACHE_MS {
                *entrada = (agora_ms, resumir(&caminho, tamanho), entrada.2);
            }
            if estado == "parado" && entrada.2.is_none() {
                entrada.2 = totalizar(&caminho, tamanho);
            }
            let (resumo, totais) = (entrada.1.clone(), entrada.2.filter(|_| estado == "parado"));
            let meta = ler_meta(&caminho.with_extension("meta.json"));
            Atividade {
                agente_id: id,
                descricao: curto(&meta["description"]),
                modelo: curto(&meta["model"]).or(resumo.modelo),
                estado,
                ultima_atividade_em: iso(mtime),
                ultima_ferramenta: resumo.ultima_ferramenta,
                ultima_ferramenta_em: resumo.ultima_ferramenta_em,
                duracao_ms: totais.and_then(|t| t.duracao_ms),
                ferramentas: totais.map(|t| t.ferramentas),
            }
        })
        .collect()
}

/// A sessão da orquestradora espera permissão? Como em `/api/sessoes`, escrita posterior no
/// transcript dela ou no de um subagente apaga o selo. Do sidecar só sai a hora (a mensagem pode
/// citar o comando).
pub(crate) fn aguardando_aprovacao(
    fontes: &Fontes,
    session_id: &str,
    subagentes: &[Atividade],
    agora_ms: f64,
) -> Option<Aprovacao> {
    if !session_id_valido(session_id) {
        return None;
    }
    let lido = sistema::ler_sidecar_aprovacao(session_id, &fontes.dir_aprovacao);
    let dos_subagentes = subagentes
        .iter()
        .filter_map(|a| DateTime::parse_from_rfc3339(&a.ultima_atividade_em).ok())
        .map(|d| d.timestamp_millis() as f64);
    let mtime = sistema::mtime_transcript_do_sidecar(lido.as_ref()).into_iter().chain(dos_subagentes).reduce(f64::max);
    let a = avaliar_aguardando_aprovacao(lido.as_ref().map(|x| &x.sidecar), mtime, agora_ms)?;
    a.desde_ms.is_finite().then(|| Aprovacao { desde: iso(a.desde_ms) })
}
