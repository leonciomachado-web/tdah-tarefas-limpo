//! Consumo e janelas: `lib/custoTokens.ts` e a parte de `lib/sessoes.ts` que soma tokens e
//! custo (`calcularConsumoSessao`, `janelasDeConsumo`). Sem banco: as metas do `Settings`
//! entram como parâmetro.
//!
//! O `serviceTier` não entra em `custo_usd`: todo `Uso` agregado do TS passa por
//! `somarUso(usoZero(), uso)`, que descarta o tier. Quem decide "custo não estimável" pelo tier
//! é o booleano `tem_service_tier_nao_standard`, como no TS.

use crate::json::Utf16;
use crate::{LeituraSessao, Relogio, Transcripts, Uso, datas};
use chrono::{DateTime, Offset, TimeZone, Utc};
use indexmap::IndexMap;

pub const DATA_TABELA_PRECOS: &str = "2026-12-23";
pub const FUSO_UI: &str = "America/Sao_Paulo";
const ESCOPO_MTIME_MINIMO_DIAS: f64 = 8.0;
const HORA_MS: i64 = 3_600_000;
const DIA_MS: i64 = 86_400_000;

/// `PRECOS` de `custoTokens.ts`: (modelo, entrada, saída, multiplicador de leitura de cache).
const PRECOS: &[(&str, f64, f64, Option<f64>)] = &[
    ("claude-sonnet-5", 2.0, 10.0, None),
    ("claude-sonnet-5-5", 2.0, 10.0, Some(0.05)),
    ("claude-sonnet-5-6", 2.0, 10.0, Some(0.05)),
    ("claude-opus-5", 5.0, 25.0, None),
    ("claude-opus-5-5", 4.0, 20.0, Some(0.05)),
    ("claude-opus-5-6", 4.0, 20.0, Some(0.05)),
    ("claude-opus-4-6", 5.0, 25.0, None),
    ("claude-opus-4-7", 5.0, 25.0, None),
    ("claude-opus-4-8", 5.0, 25.0, None),
    ("claude-haiku-4-5", 1.0, 5.0, None),
    ("claude-fable-5", 10.0, 50.0, None),
    ("claude-fable-5-1", 10.0, 50.0, Some(0.025)),
    ("claude-fable-5-2", 8.0, 40.0, Some(0.025)),
    ("claude-haiku-5-5", 0.1, 0.5, None),
    ("claude-haiku-5-5 (>100k)", 0.5, 2.5, None),
];

/// `CORTE_PROMPT_LONGO`, `SUFIXO_PROMPT_LONGO` e `MODELOS_COM_FAIXA_LONGA` do TS.
const CORTE_PROMPT_LONGO: f64 = 100_000.0;
const SUFIXO_PROMPT_LONGO: &str = " (>100k)";
const MODELOS_COM_FAIXA_LONGA: &[&str] = &["claude-haiku-5-5"];

/// `modeloDeCobranca`: chave sob a qual o uso de UM pedido é acumulado.
pub(crate) fn modelo_de_cobranca(modelo: Vec<u16>, tokens_do_prompt: f64) -> Vec<u16> {
    if tokens_do_prompt <= CORTE_PROMPT_LONGO {
        return modelo;
    }
    let base = sem_sufixo_de_data(&modelo);
    if !MODELOS_COM_FAIXA_LONGA.iter().any(|k| base.iter().copied().eq(k.encode_utf16())) {
        return modelo;
    }
    let mut chave = base.to_vec();
    chave.extend(SUFIXO_PROMPT_LONGO.encode_utf16());
    chave
}

/// `PRECOS[nome]` é acesso a propriedade de objeto do JS: estes nomes acham o
/// `Object.prototype` (verdadeiro, sem preço) e o custo vira NaN, não `null`.
const NOMES_DO_PROTOTIPO: &[&str] = &[
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];

const MULT_READ: f64 = 0.1;
const MULT_WRITE_5M: f64 = 1.25;
const MULT_WRITE_1H: f64 = 2.0;

enum Preco {
    Tabela(f64, f64, Option<f64>),
    Prototipo,
}

fn procurar(nome: &[u16]) -> Option<Preco> {
    let eq = |s: &str| nome.iter().copied().eq(s.encode_utf16());
    if let Some(&(_, i, o, m)) = PRECOS.iter().find(|(k, ..)| eq(k)) {
        return Some(Preco::Tabela(i, o, m));
    }
    NOMES_DO_PROTOTIPO.iter().any(|k| eq(k)).then_some(Preco::Prototipo)
}

/// Tira o sufixo `-\d{8}$` (data do snapshot); `\d` sem a flag `u` é só ASCII.
fn sem_sufixo_de_data(m: &[u16]) -> &[u16] {
    if m.len() >= 9 {
        let (base, fim) = m.split_at(m.len() - 9);
        if fim[0] == u16::from(b'-') && fim[1..].iter().all(|c| (0x30..=0x39).contains(c)) {
            return base;
        }
    }
    m
}

pub fn soma_tokens(u: &Uso) -> f64 {
    u.input + u.output + u.cache_read + u.cache_write_5m + u.cache_write_1h
}

/// `custoUsd(uso, modelo)?.usd`. `None` = modelo fora da tabela.
pub fn custo_usd(u: &Uso, modelo: &[u16]) -> Option<f64> {
    let preco = procurar(modelo).or_else(|| procurar(sem_sufixo_de_data(modelo)))?;
    let Preco::Tabela(inp, out, mult) = preco else {
        return Some(f64::NAN);
    };
    let mult = mult.unwrap_or(MULT_READ);
    // Mesma ordem de operações do TS (o último bit depende dela).
    let entrada = u.input * inp
        + u.cache_read * inp * mult
        + u.cache_write_5m * inp * MULT_WRITE_5M
        + u.cache_write_1h * inp * MULT_WRITE_1H;
    let saida = u.output * out;
    Some((entrada + saida) / 1_000_000.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConsumoSessao {
    pub tokens: Option<f64>,
    pub tokens_subagentes: Option<f64>,
    pub custo_usd: Option<f64>,
    pub modelos_nao_tabelados: Vec<Utf16>,
}

/// `calcularConsumoSessao`. Aqui o modelo zerado NÃO é pulado (só nas janelas).
pub fn calcular_consumo_sessao(leitura: Option<&LeituraSessao>) -> ConsumoSessao {
    let Some(l) = leitura else {
        return ConsumoSessao {
            tokens: None,
            tokens_subagentes: None,
            custo_usd: None,
            modelos_nao_tabelados: Vec::new(),
        };
    };
    let tokens = soma_tokens(&l.tokens_principal) + soma_tokens(&l.tokens_subagentes);
    let tokens_subagentes = soma_tokens(&l.tokens_subagentes);
    let mut soma = 0.0;
    let mut nao_tabelados = Vec::new();
    for (modelo, uso) in &l.modelos {
        match custo_usd(uso, modelo) {
            Some(c) => soma += c,
            None => nao_tabelados.push(modelo.clone()),
        }
    }
    let nao_estimavel = l.modelos.is_empty() || !nao_tabelados.is_empty() || l.tem_service_tier_nao_standard;
    ConsumoSessao {
        tokens: Some(tokens),
        tokens_subagentes: Some(tokens_subagentes),
        custo_usd: if nao_estimavel { None } else { Some(soma) },
        modelos_nao_tabelados: nao_tabelados,
    }
}

// ------------------------------------------------------------------ fuso de exibição

/// Deslocamento de America/Sao_Paulo em segundos. Fora do alcance do chrono (o JS vai a
/// ±275760 anos), vale o da ponta: hora média local antes, −3 depois (sem horário de verão).
fn deslocamento_sp(ms: i64) -> i64 {
    let tz = chrono_tz::America::Sao_Paulo;
    let dt = DateTime::from_timestamp_millis(ms).unwrap_or(if ms < 0 {
        DateTime::<Utc>::MIN_UTC
    } else {
        DateTime::<Utc>::MAX_UTC
    });
    i64::from(tz.offset_from_utc_datetime(&dt.naive_utc()).fix().local_minus_utc())
}

/// (ano, mês, dia, hora, minuto) locais; os segundos são truncados, como no `Intl`.
fn local_sp(ms: i64) -> (i64, i64, i64, i64, i64) {
    let local = ms + 1000 * deslocamento_sp(ms);
    let (y, m, d) = datas::civil_from_days(local.div_euclid(DIA_MS));
    let resto = local.rem_euclid(DIA_MS);
    (y, m, d, resto / HORA_MS, resto % HORA_MS / 60_000)
}

/// `diaCivil`: o texto do `Intl` en-CA, com ano sem era e sem zeros (o ano 0 vira "1", o
/// −1 vira "2"). A janela compara este TEXTO, então ele não vira data aqui.
pub fn dia_civil(ms: i64) -> String {
    let (y, m, d, ..) = local_sp(ms);
    let ano = if y <= 0 { 1 - y } else { y };
    format!("{ano}-{m:02}-{d:02}")
}

/// `horaERotulo`: "HH:MM" do `Intl` pt-BR com `hour12: false` (meia-noite é "00:00").
pub fn hora_rotulo(ms: i64) -> String {
    let (.., h, mi) = local_sp(ms);
    format!("{h:02}:{mi:02}")
}

// ------------------------------------------------------------------ janelas

#[derive(Clone, Debug, PartialEq)]
pub struct JanelaConsumo {
    pub tokens: f64,
    pub custo_usd: Option<f64>,
    pub modelos_nao_tabelados: Vec<Utf16>,
    pub por_modelo: IndexMap<Utf16, Uso>,
    pub rotulo: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anomalias {
    pub linhas_descartadas: i64,
    pub linhas_sem_chave: i64,
    pub arquivos_com_erro: i64,
    pub divergencias_session_id: i64,
    pub linhas_sem_quebra_de_cache: i64,
    pub tokens_cache_sem_quebra: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Metas {
    pub meta_5h_usd: Option<f64>,
    pub meta_7d_usd: Option<f64>,
    pub meta_tokens_5h: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct JanelasDeConsumo {
    pub cinco_horas: JanelaConsumo,
    pub sete_dias: JanelaConsumo,
    pub metas: Metas,
    pub anomalias: Anomalias,
    pub raiz_acessivel: bool,
}

fn montar_janela(total: &Uso, por_modelo: IndexMap<Utf16, Uso>, rotulo: String, tier: bool) -> JanelaConsumo {
    let mut soma = 0.0;
    let mut nao_tabelados = Vec::new();
    for (modelo, uso) in &por_modelo {
        // Modelo com zero tokens (ex.: "<synthetic>") não custa nada nem anula a janela.
        if soma_tokens(uso) == 0.0 {
            continue;
        }
        match custo_usd(uso, modelo) {
            Some(c) => soma += c,
            None => nao_tabelados.push(modelo.clone()),
        }
    }
    JanelaConsumo {
        tokens: soma_tokens(total),
        custo_usd: if !nao_tabelados.is_empty() || tier { None } else { Some(soma) },
        modelos_nao_tabelados: nao_tabelados,
        por_modelo,
        rotulo,
    }
}

type Combinado = IndexMap<String, IndexMap<Utf16, Uso>>;

fn somar_se_incluido(c: &Combinado, incluir: impl Fn(i64) -> bool) -> (Uso, IndexMap<Utf16, Uso>) {
    let mut total = Uso::default();
    let mut por_modelo: IndexMap<Utf16, Uso> = IndexMap::new();
    for (hora, do_bucket) in c {
        let Some(ms) = hora_ms(hora) else { continue };
        if !incluir(ms) {
            continue;
        }
        for (modelo, uso) in do_bucket {
            total = total.somar(uso);
            let e = por_modelo.entry(modelo.clone()).or_default();
            *e = e.somar(uso);
        }
    }
    (total, por_modelo)
}

/// `Date.parse(hora)`; `None` no NaN.
fn hora_ms(hora: &str) -> Option<i64> {
    let t = datas::parse(&hora.encode_utf16().collect::<Vec<_>>());
    (!t.is_nan()).then_some(t as i64)
}

impl<R: Relogio> Transcripts<R> {
    /// `janelasDeConsumo(new Date(agora_ms), { raizTranscripts: raiz })`. `agora_ms` passa pelo
    /// `TimeClip` do `new Date`. Um `agora` inválido lança no TS; aqui devolve `None`.
    pub fn janelas_de_consumo(&mut self, agora_ms: f64, raiz: &str, metas: Metas) -> Option<JanelasDeConsumo> {
        let agora_f = datas::time_clip(agora_ms);
        if agora_f.is_nan() {
            return None;
        }
        let agora = agora_f as i64;
        let recentes = self.listar_sessoes_recentes(ESCOPO_MTIME_MINIMO_DIAS, raiz, Some(agora_f));

        let fim_hora = agora.div_euclid(HORA_MS) * HORA_MS;
        let inicio_hora = fim_hora - 5 * HORA_MS;
        let dia_hoje = dia_civil(agora);
        let dia_limite = dia_civil(agora - 7 * DIA_MS);
        let em_5h = |ms: i64| ms >= inicio_hora && ms <= fim_hora;
        let em_7d = |ms: i64| {
            let d = dia_civil(ms);
            d >= dia_limite && d <= dia_hoje
        };

        let mut combinado: Combinado = IndexMap::new();
        let (mut tier_5h, mut tier_7d) = (false, false);
        let mut anom = Anomalias::default();
        for r in &recentes.sessoes {
            let Some(l) = self.ler_sessao(&r.session_id, raiz) else {
                continue;
            };
            anom.linhas_descartadas += l.linhas_descartadas;
            anom.linhas_sem_chave += l.linhas_sem_chave;
            anom.arquivos_com_erro += l.arquivos_com_erro;
            anom.divergencias_session_id += l.divergencias_session_id;
            anom.linhas_sem_quebra_de_cache += l.linhas_sem_quebra_de_cache;
            anom.tokens_cache_sem_quebra += l.tokens_cache_sem_quebra;

            let (mut c5, mut c7) = (false, false);
            for (hora, do_bucket) in &l.por_hora_e_modelo {
                if let Some(ms) = hora_ms(hora) {
                    c5 |= em_5h(ms);
                    c7 |= em_7d(ms);
                }
                let destino = combinado.entry(hora.clone()).or_default();
                for (modelo, uso) in do_bucket {
                    let e = destino.entry(modelo.clone()).or_default();
                    *e = e.somar(uso);
                }
            }
            if l.tem_service_tier_nao_standard {
                tier_5h |= c5;
                tier_7d |= c7;
            }
        }

        let (total_5h, por_5h) = somar_se_incluido(&combinado, em_5h);
        let (total_7d, por_7d) = somar_se_incluido(&combinado, em_7d);
        let fim_rotulo = fim_hora - HORA_MS;
        let dia_anterior = dia_civil(agora - DIA_MS);
        Some(JanelasDeConsumo {
            cinco_horas: montar_janela(
                &total_5h,
                por_5h,
                format!(
                    "{} as {}, mais a hora em curso",
                    hora_rotulo(inicio_hora),
                    hora_rotulo(fim_rotulo)
                ),
                tier_5h,
            ),
            sete_dias: montar_janela(
                &total_7d,
                por_7d,
                format!("{dia_limite} as {dia_anterior}, mais o dia em curso (fuso {FUSO_UI})"),
                tier_7d,
            ),
            metas,
            anomalias: anom,
            raiz_acessivel: recentes.raiz_acessivel,
        })
    }
}
