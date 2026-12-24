//! Porte de `lib/transcripts.ts` (só o que `lib/sessoes.ts` usa: `lerSessao` e
//! `listarSessoesRecentes`), com os três caches: conteúdo incremental por arquivo, descoberta
//! por sessão e varredura da raiz.
//!
//! REGRA DE PRIVACIDADE (a mesma do TS): este módulo NUNCA lê `message.content`. Campos lidos,
//! e só estes: type, timestamp, sessionId, cwd, isSidechain, requestId, message.id,
//! message.model e message.usage. Nada de conteúdo de linha em erro, log ou depuração.
//!
//! Igualdade com o TS: `f64` em todo token (soma na mesma ordem), `IndexMap` em todo Map (a
//! ordem de inserção chega ao JSON da rota) e strings em UTF-16, como no JS. Conferido por
//! `rust/f3/conferir-transcripts.mjs`. Isso prova igualdade, não velocidade.
//!
//! Síncrono (`std::fs`). Na rota: `spawn_blocking`, e nunca segurar o mutex num `await`.

pub mod classificacao;
pub mod consumo;
pub mod datas;
pub mod json;
pub mod sistema;

use indexmap::IndexMap;
use json::{Jv, Utf16, igual, utf16};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

// ---- UsoTokens (lib/custoTokens.ts). O `serviceTier` nunca chega à saída: `somarUso` o descarta.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Uso {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write_5m: f64,
    pub cache_write_1h: f64,
}

impl Uso {
    pub fn somar(&self, b: &Uso) -> Uso {
        Uso {
            input: self.input + b.input,
            output: self.output + b.output,
            cache_read: self.cache_read + b.cache_read,
            cache_write_5m: self.cache_write_5m + b.cache_write_5m,
            cache_write_1h: self.cache_write_1h + b.cache_write_1h,
        }
    }
    pub fn subtrair(&self, b: &Uso) -> Uso {
        Uso {
            input: self.input - b.input,
            output: self.output - b.output,
            cache_read: self.cache_read - b.cache_read,
            cache_write_5m: self.cache_write_5m - b.cache_write_5m,
            cache_write_1h: self.cache_write_1h - b.cache_write_1h,
        }
    }
}

/// `map.set(k, somarUso(map.get(k) ?? usoZero(), uso))`: chave nova vai para o fim, chave
/// existente fica onde está (ordem de um `Map` do JS).
fn acumular<K: std::hash::Hash + Eq>(m: &mut IndexMap<K, Uso>, k: K, uso: &Uso) {
    let e = m.entry(k).or_default();
    *e = e.somar(uso);
}

pub type PorHoraEModelo = IndexMap<String, IndexMap<Utf16, Uso>>;

#[derive(Clone, Debug)]
pub struct InfoMensagem {
    pub uso: Uso,
    pub eh_subagente: bool,
    pub modelo: Utf16,
    pub hora: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Agregado {
    pub cwd: Option<Utf16>,
    pub session_id_pai: Option<Utf16>,
    pub por_hora: IndexMap<String, Uso>,
    pub modelos: IndexMap<Utf16, Uso>,
    pub por_hora_e_modelo: PorHoraEModelo,
    pub turnos: i64,
    pub subagentes: i64,
    pub linhas_descartadas: i64,
    pub linhas_sem_chave: i64,
    pub linhas_sem_quebra_de_cache: i64,
    pub tokens_cache_sem_quebra: f64,
    pub total: Uso,
    pub total_subagentes: Uso,
    pub tem_service_tier_nao_standard: bool,
    pub mensagens_vistas: IndexMap<Utf16, InfoMensagem>,
}

/// `bucketHoraUTC`: `new Date(ts)`, minutos zerados em UTC, `toISOString()`; `None` se inválida.
pub fn bucket_hora_utc(ts: &[u16]) -> Option<String> {
    let t = datas::parse(ts);
    if t.is_nan() {
        return None;
    }
    Some(datas::to_iso((t / 3_600_000.0).floor() * 3_600_000.0))
}

fn num_ou_zero(v: Option<&Jv>) -> f64 {
    v.and_then(Jv::num).unwrap_or(0.0)
}

/// `processarLinhaAssistant`: uma linha bruta (sem o `\n`, com o `\r` se houver).
pub fn processar_linha(ag: &mut Agregado, linha_bruta: &str) {
    if js_trim(linha_bruta).is_empty() {
        return;
    }
    let linha = match json::parse(linha_bruta) {
        // null, número, string e booleano: JSON válido, mas não é objeto.
        None | Some(Jv::Null | Jv::Bool(_) | Jv::Num(_) | Jv::Str(_)) => {
            ag.linhas_descartadas += 1;
            return;
        }
        // Objeto, ou array no nível de cima (passa sem contar e não tem campo nenhum).
        Some(v) => v,
    };

    if ag.cwd.is_none()
        && let Some(s) = linha.get("cwd").and_then(Jv::str)
    {
        ag.cwd = Some(s.clone());
    }
    if ag.session_id_pai.is_none()
        && let Some(s) = linha.get("sessionId").and_then(Jv::str)
    {
        ag.session_id_pai = Some(s.clone());
    }

    if !linha
        .get("type")
        .and_then(Jv::str)
        .is_some_and(|t| igual(t, "assistant"))
    {
        return;
    }

    let message = linha.get("message");
    let usage = message.and_then(|m| m.get("usage"));
    let Some(usage) = usage.filter(|u| u.verdadeiro()) else {
        ag.linhas_descartadas += 1;
        return;
    };

    let message_id = message.and_then(|m| m.get("id")).and_then(Jv::str);
    let request_id = linha.get("requestId").and_then(Jv::str);
    let chave = message_id.or(request_id).cloned();

    match &chave {
        None => ag.linhas_sem_chave += 1,
        Some(k) if ag.mensagens_vistas.contains_key(k) => return,
        Some(_) => {}
    }

    let cache_creation = usage.get("cache_creation");
    let uso = Uso {
        input: num_ou_zero(usage.get("input_tokens")),
        output: num_ou_zero(usage.get("output_tokens")),
        cache_read: num_ou_zero(usage.get("cache_read_input_tokens")),
        cache_write_5m: num_ou_zero(cache_creation.and_then(|c| c.get("ephemeral_5m_input_tokens"))),
        cache_write_1h: num_ou_zero(cache_creation.and_then(|c| c.get("ephemeral_1h_input_tokens"))),
    };
    if let Some(tier) = usage.get("service_tier").and_then(Jv::str)
        && !igual(tier, "standard")
    {
        ag.tem_service_tier_nao_standard = true;
    }

    let cache_agregado = num_ou_zero(usage.get("cache_creation_input_tokens"));
    if cache_agregado > 0.0 && uso.cache_write_5m == 0.0 && uso.cache_write_1h == 0.0 {
        ag.linhas_sem_quebra_de_cache += 1;
        ag.tokens_cache_sem_quebra += cache_agregado;
    }

    let eh_subagente = matches!(linha.get("isSidechain"), Some(Jv::Bool(true)));
    if eh_subagente {
        ag.subagentes += 1;
        ag.total_subagentes = ag.total_subagentes.somar(&uso);
    } else {
        ag.turnos += 1;
    }
    ag.total = ag.total.somar(&uso);

    let modelo = message
        .and_then(|m| m.get("model"))
        .and_then(Jv::str)
        .cloned()
        .unwrap_or_else(|| utf16("desconhecido"));
    // Faixa de preço decidida por pedido, antes de somar.
    let tokens_do_prompt = uso.input + uso.cache_read + (uso.cache_write_5m + uso.cache_write_1h).max(cache_agregado);
    let modelo = consumo::modelo_de_cobranca(modelo, tokens_do_prompt);
    acumular(&mut ag.modelos, modelo.clone(), &uso);

    let mut hora = None;
    if let Some(ts) = linha.get("timestamp").and_then(Jv::str) {
        hora = bucket_hora_utc(ts);
        if let Some(h) = &hora {
            acumular(&mut ag.por_hora, h.clone(), &uso);
            let bucket = ag.por_hora_e_modelo.entry(h.clone()).or_default();
            acumular(bucket, modelo.clone(), &uso);
        }
    }

    if let Some(k) = chave {
        ag.mensagens_vistas.insert(
            k,
            InfoMensagem {
                uso,
                eh_subagente,
                modelo,
                hora,
            },
        );
    }
}

/// `lerEProcessarCauda`: lê do `offset` (bytes) ao fim, processa só as linhas completas e
/// devolve `(novo_offset, bytes_lidos)`. A meia linha do fim entra inteira na próxima leitura.
fn ler_e_processar_cauda(caminho: &Path, ag: &mut Agregado, offset: u64) -> std::io::Result<(u64, u64)> {
    let mut f = fs::File::open(caminho)?;
    f.seek(SeekFrom::Start(offset))?;
    let mut bruto = Vec::new();
    f.read_to_end(&mut bruto)?;
    let lidos = bruto.len() as u64;
    if bruto.is_empty() {
        return Ok((offset, 0));
    }
    let Some(ultima) = bruto.iter().rposition(|&b| b == b'\n') else {
        return Ok((offset, lidos));
    };
    // `Buffer.toString("utf8")`: byte inválido vira U+FFFD, sem tirar BOM.
    let texto = String::from_utf8_lossy(&bruto[..ultima]);
    for linha in texto.split('\n') {
        processar_linha(ag, linha);
    }
    Ok((offset + ultima as u64 + 1, lidos))
}

// ---- Relógio injetado (o `Date.now()` dos caches)

pub trait Relogio: Send {
    fn agora_ms(&self) -> f64;
}

pub struct RelogioReal;

impl Relogio for RelogioReal {
    fn agora_ms(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_millis() as f64)
    }
}

/// `stat.mtimeMs` do Node: segundos * 1000 + nanossegundos / 1e6, nessa ordem.
pub fn mtime_ms(m: &fs::Metadata) -> Option<f64> {
    let d = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6)
}

const TTL_DESCOBERTA_MS: f64 = 30_000.0;
const REFRESCO_MISS_DESCOBERTA_MS: f64 = 5_000.0;
const CACHE_MAX_ENTRADAS: usize = 4000;
const CACHE_VARREDURA_MS: f64 = 30_000.0;

pub fn session_id_valido(s: &str) -> bool {
    s.len() == 36 && s.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tipo {
    Principal,
    Subagente,
}

#[derive(Clone, Debug)]
struct Candidato {
    caminho: PathBuf,
    tipo: Tipo,
}

/// Entrada de diretório como o `Dirent` do Node a vê: ponto de reparse (link, junção, nuvem)
/// não é arquivo nem pasta.
struct Entrada {
    nome: String,
    eh_arquivo: bool,
    eh_pasta: bool,
}

fn listar_dir(dir: &Path) -> std::io::Result<Vec<Entrada>> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir)? {
        let e = e?;
        // Nome que não é Unicode válido: o Node não acharia o caminho depois. Pula.
        let Ok(nome) = e.file_name().into_string() else {
            continue;
        };
        let tipo = e.file_type()?;
        let reparse = eh_reparse(&e);
        out.push(Entrada {
            nome,
            eh_arquivo: tipo.is_file() && !reparse,
            eh_pasta: tipo.is_dir() && !reparse,
        });
    }
    Ok(out)
}

#[cfg(windows)]
fn eh_reparse(e: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    e.metadata()
        .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
}

#[cfg(not(windows))]
fn eh_reparse(e: &fs::DirEntry) -> bool {
    e.file_type().is_ok_and(|t| t.is_symlink())
}

fn pastas_de_projeto(raiz: &Path) -> std::io::Result<Vec<PathBuf>> {
    Ok(listar_dir(raiz)?
        .into_iter()
        .filter(|e| e.eh_pasta)
        .map(|e| raiz.join(e.nome))
        .collect())
}

fn sem_jsonl(nome: &str) -> Option<&str> {
    nome.strip_suffix(".jsonl")
}

/// `construirIndiceDescoberta`: pasta por pasta, principais antes dos subagentes, chave em
/// minúsculas. Sem ordenar: a ordem é a do disco, como o `readdirSync`.
fn construir_indice(raiz: &Path) -> HashMap<String, Vec<Candidato>> {
    let mut por_sessao: HashMap<String, Vec<Candidato>> = HashMap::new();
    let mut adicionar = |id: &str, c: Candidato| {
        por_sessao.entry(id.to_ascii_lowercase()).or_default().push(c);
    };
    let Ok(pastas) = pastas_de_projeto(raiz) else {
        return por_sessao;
    };
    for pasta in pastas {
        let Ok(entradas) = listar_dir(&pasta) else {
            continue;
        };
        for e in &entradas {
            if !e.eh_arquivo {
                continue;
            }
            let Some(id) = sem_jsonl(&e.nome) else { continue };
            if !session_id_valido(id) {
                continue;
            }
            adicionar(
                id,
                Candidato {
                    caminho: pasta.join(&e.nome),
                    tipo: Tipo::Principal,
                },
            );
        }
        for e in &entradas {
            if !e.eh_pasta || !session_id_valido(&e.nome) {
                continue;
            }
            let dir = pasta.join(&e.nome).join("subagents");
            let Ok(arquivos) = listar_dir(&dir) else {
                continue;
            };
            for a in arquivos {
                if a.eh_arquivo && a.nome.ends_with(".jsonl") {
                    adicionar(
                        &e.nome,
                        Candidato {
                            caminho: dir.join(&a.nome),
                            tipo: Tipo::Subagente,
                        },
                    );
                }
            }
        }
    }
    por_sessao
}

struct IndiceDescoberta {
    por_sessao: HashMap<String, Vec<Candidato>>,
    visto_em: f64,
}

struct EntradaCache {
    size: u64,
    mtime_ms: f64,
    offset: u64,
    agregado: Arc<Agregado>,
}

struct ArquivoVarrido {
    session_id: String,
    caminho: PathBuf,
    mtime_ms: f64,
}

struct Varredura {
    arquivos: Vec<ArquivoVarrido>,
    visto_em: f64,
}

/// O `cacheArquivos` do TS: LRU por caminho. A geração faz o papel do "delete + set" do Map.
#[derive(Default)]
struct Lru {
    mapa: HashMap<PathBuf, (EntradaCache, u64)>,
    ordem: BTreeMap<u64, PathBuf>,
    geracao: u64,
}

impl Lru {
    fn get(&self, k: &Path) -> Option<&EntradaCache> {
        self.mapa.get(k).map(|(e, _)| e)
    }
    fn tocar(&mut self, k: PathBuf, e: EntradaCache) {
        if let Some((_, g)) = self.mapa.remove(&k) {
            self.ordem.remove(&g);
        }
        self.geracao += 1;
        self.ordem.insert(self.geracao, k.clone());
        self.mapa.insert(k, (e, self.geracao));
        if self.mapa.len() > CACHE_MAX_ENTRADAS
            && let Some((_, velha)) = self.ordem.pop_first()
        {
            self.mapa.remove(&velha);
        }
    }
    /// Marca como usada sem trocar o conteúdo (o caso "nada mudou").
    fn renovar(&mut self, k: &Path) {
        if let Some((_, g)) = self.mapa.get_mut(k) {
            self.ordem.remove(g);
            self.geracao += 1;
            *g = self.geracao;
            self.ordem.insert(self.geracao, k.to_path_buf());
        }
    }
    fn limpar(&mut self) {
        *self = Lru::default();
    }
}

struct ResultadoArquivo {
    agregado: Arc<Agregado>,
    bytes_lidos: u64,
    releitura_completa: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeituraSessao {
    pub session_id: String,
    pub cwd: Option<Utf16>,
    pub turnos: i64,
    pub subagentes: i64,
    pub tokens_principal: Uso,
    pub tokens_subagentes: Uso,
    pub por_hora: IndexMap<String, Uso>,
    pub modelos: IndexMap<Utf16, Uso>,
    pub por_hora_e_modelo: PorHoraEModelo,
    pub linhas_descartadas: i64,
    pub linhas_sem_chave: i64,
    pub linhas_sem_quebra_de_cache: i64,
    pub tokens_cache_sem_quebra: f64,
    pub tem_service_tier_nao_standard: bool,
    pub bytes_lidos: u64,
    pub releitura_completa: bool,
    pub arquivos_com_erro: i64,
    pub divergencias_session_id: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessaoRecente {
    pub session_id: String,
    pub mtime_mais_recente_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessoesRecentes {
    pub sessoes: Vec<SessaoRecente>,
    pub raiz_acessivel: bool,
}

/// Estado dos três caches. Na rota fica atrás de um mutex único.
pub struct Transcripts<R: Relogio = RelogioReal> {
    relogio: R,
    arquivos: Lru,
    descoberta: HashMap<String, IndiceDescoberta>,
    varredura: HashMap<String, Varredura>,
}

impl Default for Transcripts<RelogioReal> {
    fn default() -> Self {
        Self::new(RelogioReal)
    }
}

impl<R: Relogio> Transcripts<R> {
    pub fn new(relogio: R) -> Self {
        Transcripts {
            relogio,
            arquivos: Lru::default(),
            descoberta: HashMap::new(),
            varredura: HashMap::new(),
        }
    }

    pub fn relogio_mut(&mut self) -> &mut R {
        &mut self.relogio
    }

    /// `limparCacheTranscripts`
    pub fn limpar_conteudo(&mut self) {
        self.arquivos.limpar();
    }

    /// `limparCacheDescobertaTranscripts` (leva a varredura junto, como no TS)
    pub fn limpar_descoberta(&mut self) {
        self.descoberta.clear();
        self.varredura.clear();
    }

    fn descobrir(&mut self, session_id: &str, raiz: &str) -> Vec<Candidato> {
        let agora = self.relogio.agora_ms();
        let chave = session_id.to_ascii_lowercase();
        let vencido = self
            .descoberta
            .get(raiz)
            .is_none_or(|i| agora - i.visto_em >= TTL_DESCOBERTA_MS);
        if vencido {
            let por_sessao = construir_indice(Path::new(raiz));
            self.descoberta.insert(
                raiz.to_string(),
                IndiceDescoberta {
                    por_sessao,
                    visto_em: agora,
                },
            );
        }
        let indice = &self.descoberta[raiz];
        if let Some(a) = indice.por_sessao.get(&chave) {
            return a.clone();
        }
        if agora - indice.visto_em >= REFRESCO_MISS_DESCOBERTA_MS {
            let por_sessao = construir_indice(Path::new(raiz));
            let achados = por_sessao.get(&chave).cloned();
            self.descoberta.insert(
                raiz.to_string(),
                IndiceDescoberta {
                    por_sessao,
                    visto_em: agora,
                },
            );
            return achados.unwrap_or_default();
        }
        Vec::new()
    }

    /// `lerArquivoIncremental`: igual (devolve o cache), cresceu (lê só a cauda sobre uma
    /// cópia) ou qualquer outra coisa (relê tudo). Falha de stat ou leitura: `None`, e o cache
    /// anterior fica intacto.
    fn ler_arquivo(&mut self, caminho: &Path) -> Option<ResultadoArquivo> {
        let meta = fs::metadata(caminho).ok()?;
        let size = meta.len();
        let mtime = mtime_ms(&meta)?;
        let em_cache = self
            .arquivos
            .get(caminho)
            .map(|c| (c.size, c.mtime_ms, c.offset, Arc::clone(&c.agregado)));
        if let Some((s, m, _, agregado)) = &em_cache
            && *s == size
            && *m == mtime
        {
            let agregado = Arc::clone(agregado);
            self.arquivos.renovar(caminho);
            return Some(ResultadoArquivo {
                agregado,
                bytes_lidos: 0,
                releitura_completa: false,
            });
        }
        let cresceu = em_cache.filter(|(s, m, _, _)| size > *s && mtime >= *m);
        let (mut agregado, offset) = match &cresceu {
            Some((_, _, offset, ag)) => ((**ag).clone(), *offset),
            None => (Agregado::default(), 0),
        };
        let cresceu = cresceu.is_some();
        let (novo_offset, bytes_lidos) = ler_e_processar_cauda(caminho, &mut agregado, offset).ok()?;
        let agregado = Arc::new(agregado);
        self.arquivos.tocar(
            caminho.to_path_buf(),
            EntradaCache {
                size,
                mtime_ms: mtime,
                offset: novo_offset,
                agregado: Arc::clone(&agregado),
            },
        );
        Some(ResultadoArquivo {
            agregado,
            bytes_lidos,
            releitura_completa: !cresceu,
        })
    }

    /// `lerSessao(sessionId, { raiz })`
    pub fn ler_sessao(&mut self, session_id: &str, raiz: &str) -> Option<LeituraSessao> {
        if !session_id_valido(session_id) {
            return None;
        }
        let candidatos = self.descobrir(session_id, raiz);
        if candidatos.is_empty() {
            return None;
        }
        let id16 = utf16(session_id);
        let mut r = LeituraSessao {
            session_id: session_id.to_string(),
            cwd: None,
            turnos: 0,
            subagentes: 0,
            tokens_principal: Uso::default(),
            tokens_subagentes: Uso::default(),
            por_hora: IndexMap::new(),
            modelos: IndexMap::new(),
            por_hora_e_modelo: IndexMap::new(),
            linhas_descartadas: 0,
            linhas_sem_chave: 0,
            linhas_sem_quebra_de_cache: 0,
            tokens_cache_sem_quebra: 0.0,
            tem_service_tier_nao_standard: false,
            bytes_lidos: 0,
            releitura_completa: false,
            arquivos_com_erro: 0,
            divergencias_session_id: 0,
        };
        let mut lidos: Vec<Arc<Agregado>> = Vec::new();

        for c in &candidatos {
            let Some(lido) = self.ler_arquivo(&c.caminho) else {
                r.arquivos_com_erro += 1;
                continue;
            };
            let ag = lido.agregado;
            if c.tipo == Tipo::Subagente && ag.session_id_pai.as_ref() != Some(&id16) {
                r.divergencias_session_id += 1;
                continue;
            }
            r.bytes_lidos += lido.bytes_lidos;
            if lido.releitura_completa {
                r.releitura_completa = true;
            }
            if r.cwd.is_none() && c.tipo == Tipo::Principal && ag.cwd.is_some() {
                r.cwd = ag.cwd.clone();
            }
            r.turnos += ag.turnos;
            r.tokens_principal = r
                .tokens_principal
                .somar(&ag.total.subtrair(&ag.total_subagentes));
            r.subagentes += ag.subagentes;
            r.tokens_subagentes = r.tokens_subagentes.somar(&ag.total_subagentes);
            r.linhas_descartadas += ag.linhas_descartadas;
            r.linhas_sem_chave += ag.linhas_sem_chave;
            r.linhas_sem_quebra_de_cache += ag.linhas_sem_quebra_de_cache;
            r.tokens_cache_sem_quebra += ag.tokens_cache_sem_quebra;
            if ag.tem_service_tier_nao_standard {
                r.tem_service_tier_nao_standard = true;
            }
            for (h, u) in &ag.por_hora {
                acumular(&mut r.por_hora, h.clone(), u);
            }
            for (m, u) in &ag.modelos {
                acumular(&mut r.modelos, m.clone(), u);
            }
            for (h, por_modelo) in &ag.por_hora_e_modelo {
                let destino = r.por_hora_e_modelo.entry(h.clone()).or_default();
                for (m, u) in por_modelo {
                    acumular(destino, m.clone(), u);
                }
            }
            lidos.push(ag);
        }

        // Dedup entre arquivos: a mesma chave em dois arquivos da sessão foi somada duas
        // vezes. Mantém a ocorrência que não é de subagente e desfaz a outra (as entradas
        // ficam nos Maps, mesmo zeradas).
        let mut canonica: HashMap<&Utf16, &InfoMensagem> = HashMap::new();
        for ag in &lidos {
            for (chave, info) in &ag.mensagens_vistas {
                let Some(&atual) = canonica.get(chave) else {
                    canonica.insert(chave, info);
                    continue;
                };
                let (manter, descartar) = if atual.eh_subagente && !info.eh_subagente {
                    (info, atual)
                } else {
                    (atual, info)
                };
                desfazer(&mut r, descartar);
                canonica.insert(chave, manter);
            }
        }
        Some(r)
    }

    /// `listarSessoesRecentes(dias, { raiz, agoraMs })`
    pub fn listar_sessoes_recentes(&mut self, dias: f64, raiz: &str, agora_ms: Option<f64>) -> SessoesRecentes {
        let agora_ms = agora_ms.unwrap_or_else(|| self.relogio.agora_ms());
        let corte = agora_ms - dias * 24.0 * 60.0 * 60.0 * 1000.0;
        let mut mais_recente: IndexMap<String, f64> = IndexMap::new();
        let mut registrar = |id: &str, mtime: f64| {
            if mtime < corte {
                return;
            }
            match mais_recente.get_mut(id) {
                Some(atual) if mtime > *atual => *atual = mtime,
                Some(_) => {}
                None => {
                    mais_recente.insert(id.to_string(), mtime);
                }
            }
        };

        let agora_real = self.relogio.agora_ms();
        if let Some(v) = self.varredura.get_mut(raiz)
            && agora_real - v.visto_em < CACHE_VARREDURA_MS
        {
            for a in &mut v.arquivos {
                if a.mtime_ms < corte {
                    continue;
                }
                let Some(m) = fs::metadata(&a.caminho).ok().as_ref().and_then(mtime_ms) else {
                    continue;
                };
                a.mtime_ms = m;
                registrar(&a.session_id, m);
            }
            return montar(mais_recente);
        }

        let raiz_p = Path::new(raiz);
        let pastas = match pastas_de_projeto(raiz_p) {
            Ok(p) => p,
            Err(err) => {
                eprintln!(
                    "listarSessoesRecentes: nao foi possivel listar a raiz de transcripts ({raiz}) {err}"
                );
                return SessoesRecentes {
                    sessoes: Vec::new(),
                    raiz_acessivel: false,
                };
            }
        };
        let mut vistos: Vec<ArquivoVarrido> = Vec::new();
        let mut se_recente = |id: &str, caminho: PathBuf, registrar: &mut dyn FnMut(&str, f64)| {
            let Some(m) = fs::metadata(&caminho).ok().as_ref().and_then(mtime_ms) else {
                return;
            };
            vistos.push(ArquivoVarrido {
                session_id: id.to_string(),
                caminho,
                mtime_ms: m,
            });
            registrar(id, m);
        };
        for pasta in pastas {
            let Ok(entradas) = listar_dir(&pasta) else {
                continue;
            };
            for e in entradas {
                if e.eh_arquivo && e.nome.ends_with(".jsonl") {
                    let id = &e.nome[..e.nome.len() - ".jsonl".len()];
                    if session_id_valido(id) {
                        se_recente(id, pasta.join(&e.nome), &mut registrar);
                    }
                    continue;
                }
                if e.eh_pasta && session_id_valido(&e.nome) {
                    let dir = pasta.join(&e.nome).join("subagents");
                    let Ok(arquivos) = listar_dir(&dir) else {
                        continue;
                    };
                    for a in arquivos {
                        if a.eh_arquivo && a.nome.ends_with(".jsonl") {
                            se_recente(&e.nome, dir.join(&a.nome), &mut registrar);
                        }
                    }
                }
            }
        }
        let visto_em = self.relogio.agora_ms();
        self.varredura.insert(
            raiz.to_string(),
            Varredura {
                arquivos: vistos,
                visto_em,
            },
        );
        montar(mais_recente)
    }
}

fn montar(mais_recente: IndexMap<String, f64>) -> SessoesRecentes {
    let mut sessoes: Vec<SessaoRecente> = mais_recente
        .into_iter()
        .map(|(session_id, m)| SessaoRecente {
            session_id,
            mtime_mais_recente_ms: m,
        })
        .collect();
    // `sort((a, b) => b - a)`: estável, decrescente.
    sessoes.sort_by(|a, b| {
        b.mtime_mais_recente_ms
            .partial_cmp(&a.mtime_mais_recente_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    SessoesRecentes {
        sessoes,
        raiz_acessivel: true,
    }
}

fn desfazer(r: &mut LeituraSessao, info: &InfoMensagem) {
    if info.eh_subagente {
        r.tokens_subagentes = r.tokens_subagentes.subtrair(&info.uso);
        r.subagentes -= 1;
    } else {
        r.tokens_principal = r.tokens_principal.subtrair(&info.uso);
        r.turnos -= 1;
    }
    if let Some(u) = r.modelos.get_mut(&info.modelo) {
        *u = u.subtrair(&info.uso);
    }
    if let Some(h) = &info.hora {
        if let Some(u) = r.por_hora.get_mut(h) {
            *u = u.subtrair(&info.uso);
        }
        if let Some(u) = r
            .por_hora_e_modelo
            .get_mut(h)
            .and_then(|b| b.get_mut(&info.modelo))
        {
            *u = u.subtrair(&info.uso);
        }
    }
}

#[cfg(test)]
mod testes;
