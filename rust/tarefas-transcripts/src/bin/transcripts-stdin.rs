//! Lado Rust do `rust/f3/conferir-transcripts.mjs`: um processo longo (os caches vivem entre
//! as operações) que lê uma operação JSON por linha no stdin e responde uma linha no stdout.
//!
//! Operações: `lerSessao {sessionId, raiz}`, `listar {dias, raiz, agoraMs?}`, `bucket {ts}`,
//! `limpar {qual: conteudo|descoberta|tudo}`, `custo {uso, modelo}`, `consumoSessao {sessionId,
//! raiz}`, `metas {meta5hUsd, meta7dUsd, metaTokens5h}`, `janelas {agoraMs, raiz}`, `avancar {ms}` (soma ao relógio, como o
//! `Date.now` deslocado do lado TS). Maps saem como arrays de pares. Número não
//! finito e `-0` saem como texto ("NaN", "Infinity", "-Infinity", "-0"), igual ao lado TS.

use std::fmt::Write as _;
use std::io::{BufRead, Write};
use std::collections::HashMap;
use tarefas_transcripts::classificacao::{self, Identidade, ProcessoWin32, SessaoParaClassificar, SidecarAprovacao, VistaRessalva};
use tarefas_transcripts::consumo::{self, ConsumoSessao, JanelaConsumo, JanelasDeConsumo, Metas};
use tarefas_transcripts::json::{self, Jv};
use tarefas_transcripts::sistema;
use tarefas_transcripts::{
    LeituraSessao, Relogio, RelogioReal, SessoesRecentes, Transcripts, Uso, bucket_hora_utc,
};

/// Relógio real mais um deslocamento: prova os TTLs contra o TS sem esperar 30 s.
struct RelogioDeslocado(f64);

impl Relogio for RelogioDeslocado {
    fn agora_ms(&self) -> f64 {
        RelogioReal.agora_ms() + self.0
    }
}

fn num(o: &mut String, n: f64) {
    if n.is_nan() {
        o.push_str("\"NaN\"");
    } else if n.is_infinite() {
        o.push_str(if n > 0.0 { "\"Infinity\"" } else { "\"-Infinity\"" });
    } else if n == 0.0 && n.is_sign_negative() {
        o.push_str("\"-0\"");
    } else {
        let _ = write!(o, "{n}");
    }
}

fn texto16(o: &mut String, s: &[u16]) {
    o.push('"');
    for r in char::decode_utf16(s.iter().copied()) {
        match r {
            Ok('"') => o.push_str("\\\""),
            Ok('\\') => o.push_str("\\\\"),
            Ok(c) if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            Ok(c) => o.push(c),
            Err(e) => {
                let _ = write!(o, "\\u{:04x}", e.unpaired_surrogate());
            }
        }
    }
    o.push('"');
}

fn texto(o: &mut String, s: &str) {
    texto16(o, &s.encode_utf16().collect::<Vec<_>>());
}

fn opt16(o: &mut String, s: &Option<Vec<u16>>) {
    match s {
        Some(s) => texto16(o, s),
        None => o.push_str("null"),
    }
}

fn uso(o: &mut String, u: &Uso) {
    o.push_str("{\"input\":");
    num(o, u.input);
    o.push_str(",\"output\":");
    num(o, u.output);
    o.push_str(",\"cacheRead\":");
    num(o, u.cache_read);
    o.push_str(",\"cacheWrite5m\":");
    num(o, u.cache_write_5m);
    o.push_str(",\"cacheWrite1h\":");
    num(o, u.cache_write_1h);
    o.push('}');
}

/// Map como array de pares `[[chave, valor], ...]`.
fn pares<K, V>(o: &mut String, m: &indexmap::IndexMap<K, V>, k: impl Fn(&mut String, &K), v: impl Fn(&mut String, &V)) {
    o.push('[');
    for (i, (kk, vv)) in m.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('[');
        k(o, kk);
        o.push(',');
        v(o, vv);
        o.push(']');
    }
    o.push(']');
}

fn campo(o: &mut String, nome: &str) {
    if !o.ends_with('{') {
        o.push(',');
    }
    texto(o, nome);
    o.push(':');
}

fn leitura(o: &mut String, r: &LeituraSessao) {
    o.push('{');
    campo(o, "sessionId");
    texto(o, &r.session_id);
    campo(o, "cwd");
    opt16(o, &r.cwd);
    campo(o, "turnos");
    num(o, r.turnos as f64);
    campo(o, "subagentes");
    num(o, r.subagentes as f64);
    campo(o, "tokensPrincipal");
    uso(o, &r.tokens_principal);
    campo(o, "tokensSubagentes");
    uso(o, &r.tokens_subagentes);
    campo(o, "porHora");
    pares(o, &r.por_hora, |o, k| texto(o, k), uso);
    campo(o, "modelos");
    pares(o, &r.modelos, |o, k| texto16(o, k), uso);
    campo(o, "porHoraEModelo");
    pares(o, &r.por_hora_e_modelo, |o, k| texto(o, k), |o, m| {
        pares(o, m, |o, k| texto16(o, k), uso)
    });
    campo(o, "linhasDescartadas");
    num(o, r.linhas_descartadas as f64);
    campo(o, "linhasSemChave");
    num(o, r.linhas_sem_chave as f64);
    campo(o, "linhasSemQuebraDeCache");
    num(o, r.linhas_sem_quebra_de_cache as f64);
    campo(o, "tokensCacheSemQuebra");
    num(o, r.tokens_cache_sem_quebra);
    campo(o, "temServiceTierNaoStandard");
    o.push_str(if r.tem_service_tier_nao_standard { "true" } else { "false" });
    campo(o, "bytesLidos");
    num(o, r.bytes_lidos as f64);
    campo(o, "releituraCompleta");
    o.push_str(if r.releitura_completa { "true" } else { "false" });
    campo(o, "arquivosComErro");
    num(o, r.arquivos_com_erro as f64);
    campo(o, "divergenciasSessionId");
    num(o, r.divergencias_session_id as f64);
    o.push('}');
}

fn recentes(o: &mut String, r: &SessoesRecentes) {
    o.push_str("{\"sessoes\":[");
    for (i, s) in r.sessoes.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str("{\"sessionId\":");
        texto(o, &s.session_id);
        o.push_str(",\"mtimeMaisRecenteMs\":");
        num(o, s.mtime_mais_recente_ms);
        o.push('}');
    }
    o.push_str("],\"raizAcessivel\":");
    o.push_str(if r.raiz_acessivel { "true" } else { "false" });
    o.push('}');
}

fn campo_texto(op: &Jv, nome: &str) -> String {
    op.get(nome)
        .and_then(Jv::str)
        .map(|s| String::from_utf16_lossy(s))
        .unwrap_or_default()
}

fn opt_num(o: &mut String, n: Option<f64>) {
    match n {
        Some(n) => num(o, n),
        None => o.push_str("null"),
    }
}

fn lista16(o: &mut String, l: &[Vec<u16>]) {
    o.push('[');
    for (i, s) in l.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        texto16(o, s);
    }
    o.push(']');
}

fn consumo_sessao(o: &mut String, c: &ConsumoSessao) {
    o.push('{');
    campo(o, "tokens");
    opt_num(o, c.tokens);
    campo(o, "tokensSubagentes");
    opt_num(o, c.tokens_subagentes);
    campo(o, "custoUsd");
    opt_num(o, c.custo_usd);
    campo(o, "modelosNaoTabelados");
    lista16(o, &c.modelos_nao_tabelados);
    o.push('}');
}

fn janela(o: &mut String, j: &JanelaConsumo) {
    o.push('{');
    campo(o, "tokens");
    num(o, j.tokens);
    campo(o, "custoUsd");
    opt_num(o, j.custo_usd);
    campo(o, "modelosNaoTabelados");
    lista16(o, &j.modelos_nao_tabelados);
    campo(o, "porModelo");
    pares(o, &j.por_modelo, |o, k| texto16(o, k), uso);
    campo(o, "rotulo");
    texto(o, &j.rotulo);
    o.push('}');
}

fn janelas(o: &mut String, j: &JanelasDeConsumo) {
    o.push('{');
    campo(o, "cincoHoras");
    janela(o, &j.cinco_horas);
    campo(o, "seteDias");
    janela(o, &j.sete_dias);
    campo(o, "parcial");
    o.push_str("true");
    campo(o, "dataTabelaPrecos");
    texto(o, consumo::DATA_TABELA_PRECOS);
    campo(o, "meta5hUsd");
    opt_num(o, j.metas.meta_5h_usd);
    campo(o, "meta7dUsd");
    opt_num(o, j.metas.meta_7d_usd);
    campo(o, "metaTokens5h");
    opt_num(o, j.metas.meta_tokens_5h);
    campo(o, "anomaliasTranscript");
    o.push('{');
    let a = &j.anomalias;
    campo(o, "linhasDescartadas");
    num(o, a.linhas_descartadas as f64);
    campo(o, "linhasSemChave");
    num(o, a.linhas_sem_chave as f64);
    campo(o, "arquivosComErro");
    num(o, a.arquivos_com_erro as f64);
    campo(o, "divergenciasSessionId");
    num(o, a.divergencias_session_id as f64);
    campo(o, "linhasSemQuebraDeCache");
    num(o, a.linhas_sem_quebra_de_cache as f64);
    campo(o, "tokensCacheSemQuebra");
    num(o, a.tokens_cache_sem_quebra);
    o.push('}');
    campo(o, "raizTranscriptsAcessivel");
    o.push_str(if j.raiz_acessivel { "true" } else { "false" });
    o.push('}');
}

/// Campo numérico do pedido: ausente ou não número vira NaN (como `undefined` na conta do JS).
fn campo_num(v: &Jv, nome: &str) -> f64 {
    v.get(nome).and_then(Jv::num).unwrap_or(f64::NAN)
}

/// `null` ou ausente vira `None`.
fn campo_opt(v: &Jv, nome: &str) -> Option<f64> {
    v.get(nome).and_then(Jv::num)
}

/// Instante do pedido: `null` ou ausente = `None`; número; texto = `Number(texto)` (só "NaN"
/// e afins, que o JSON não carrega como número).
fn campo_instante(v: &Jv, nome: &str) -> Option<f64> {
    match v.get(nome)? {
        Jv::Null => None,
        Jv::Num(n) => Some(*n),
        Jv::Str(s) => Some(String::from_utf16_lossy(s).trim().parse::<f64>().unwrap_or(f64::NAN)),
        _ => Some(f64::NAN),
    }
}

/// Instante que o TS recebe como `Date`: passa pelo `TimeClip` do `new Date`.
fn campo_data(v: &Jv, nome: &str) -> Option<f64> {
    campo_instante(v, nome).map(tarefas_transcripts::datas::time_clip)
}

fn identidade_de(v: Option<&Jv>) -> Option<Identidade> {
    let s = v?.str()?;
    match String::from_utf16_lossy(s).as_str() {
        "confirmada" => Some(Identidade::Confirmada),
        "negada" => Some(Identidade::Negada),
        "erro" => Some(Identidade::Erro),
        _ => None,
    }
}

fn estado_de(v: Option<&Jv>) -> classificacao::Estado {
    use classificacao::Estado::*;
    match v.and_then(Jv::str).map(|s| String::from_utf16_lossy(s)).as_deref() {
        Some("aberta") => Aberta,
        Some("aberta_parada") => AbertaParada,
        Some("encerrada") => Encerrada,
        _ => Indeterminada,
    }
}

/// Objeto `{"0": ..., "1": ...}` no lugar de array (o `json::parse` não guarda arrays).
fn itens(v: Option<&Jv>) -> Vec<&Jv> {
    match v {
        Some(Jv::Obj(pares)) => pares.iter().map(|(_, x)| x).collect(),
        _ => Vec::new(),
    }
}

fn opt_texto16(o: &mut String, s: Option<&[u16]>) {
    match s {
        Some(s) => texto16(o, s),
        None => o.push_str("null"),
    }
}

fn main() {
    let mut t = Transcripts::new(RelogioDeslocado(0.0));
    let mut metas = Metas::default();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for linha in stdin.lock().lines() {
        let Ok(linha) = linha else { break };
        if linha.trim().is_empty() {
            continue;
        }
        let Some(op) = json::parse(&linha) else {
            eprintln!("operacao invalida");
            std::process::exit(2);
        };
        let mut o = String::new();
        match campo_texto(&op, "op").as_str() {
            "lerSessao" => match t.ler_sessao(&campo_texto(&op, "sessionId"), &campo_texto(&op, "raiz")) {
                Some(r) => leitura(&mut o, &r),
                None => o.push_str("null"),
            },
            "listar" => {
                let dias = op.get("dias").and_then(Jv::num).unwrap_or(f64::NAN);
                let agora = op.get("agoraMs").and_then(Jv::num);
                let r = t.listar_sessoes_recentes(dias, &campo_texto(&op, "raiz"), agora);
                recentes(&mut o, &r);
            }
            "bucket" => {
                let ts = op.get("ts").and_then(Jv::str).cloned().unwrap_or_default();
                match bucket_hora_utc(&ts) {
                    Some(h) => texto(&mut o, &h),
                    None => o.push_str("null"),
                }
            }
            "limpar" => {
                match campo_texto(&op, "qual").as_str() {
                    "conteudo" => t.limpar_conteudo(),
                    "descoberta" => t.limpar_descoberta(),
                    _ => {
                        t.limpar_conteudo();
                        t.limpar_descoberta();
                    }
                }
                o.push_str("true");
            }
            "custo" => {
                let u = op.get("uso").cloned().unwrap_or(Jv::Null);
                let u = Uso {
                    input: campo_num(&u, "input"),
                    output: campo_num(&u, "output"),
                    cache_read: campo_num(&u, "cacheRead"),
                    cache_write_5m: campo_num(&u, "cacheWrite5m"),
                    cache_write_1h: campo_num(&u, "cacheWrite1h"),
                };
                let modelo = op.get("modelo").and_then(Jv::str).cloned().unwrap_or_default();
                match consumo::custo_usd(&u, &modelo) {
                    Some(c) => {
                        o.push_str("{\"usd\":");
                        num(&mut o, c);
                        o.push_str(",\"modelo\":");
                        texto16(&mut o, &modelo);
                        o.push('}');
                    }
                    None => o.push_str("null"),
                }
            }
            "consumoSessao" => {
                let l = t.ler_sessao(&campo_texto(&op, "sessionId"), &campo_texto(&op, "raiz"));
                consumo_sessao(&mut o, &consumo::calcular_consumo_sessao(l.as_ref()));
            }
            "metas" => {
                metas = Metas {
                    meta_5h_usd: campo_opt(&op, "meta5hUsd"),
                    meta_7d_usd: campo_opt(&op, "meta7dUsd"),
                    meta_tokens_5h: campo_opt(&op, "metaTokens5h"),
                };
                o.push_str("true");
            }
            "janelas" => match t.janelas_de_consumo(campo_num(&op, "agoraMs"), &campo_texto(&op, "raiz"), metas) {
                Some(j) => janelas(&mut o, &j),
                None => o.push_str("\"erro\""),
            },
            "classificar" => {
                let sv = op.get("sessao").cloned().unwrap_or(Jv::Null);
                let sessao = SessaoParaClassificar {
                    encerrada_em: campo_instante(&sv, "encerradaEm"),
                    spawn_pid: campo_instante(&sv, "spawnPid"),
                    boot_at: campo_data(&sv, "bootAt"),
                    boot_atual: campo_data(&sv, "bootAtual"),
                    identidade: identidade_de(sv.get("identidade")),
                };
                let (e, m) = classificacao::classificar_estado(&sessao, campo_instante(&op, "mtime"), tarefas_transcripts::datas::time_clip(campo_num(&op, "agoraMs")));
                let _ = write!(o, "{{\"estado\":\"{}\",\"motivo\":\"{}\"}}", e.como_texto(), m.como_texto());
            }
            "identidade" => {
                let processo = match op.get("processo") {
                    None | Some(Jv::Null) => None,
                    Some(p) => Some(ProcessoWin32 {
                        name: p.get("Name").and_then(Jv::str).cloned(),
                        creation_date: p.get("CreationDate").and_then(Jv::str).cloned(),
                    }),
                };
                let tol = op.get("tolerancia").and_then(Jv::num).unwrap_or(classificacao::TOLERANCIA_IDENTIDADE_MS);
                let r = classificacao::avaliar_identidade_processo(processo.as_ref(), campo_data(&op, "spawnedAt").unwrap_or(f64::NAN), tol);
                let _ = write!(o, "\"{}\"", r.como_texto());
            }
            "aprovacao" => {
                let sidecar = match op.get("sidecar") {
                    None | Some(Jv::Null) => None,
                    Some(sv) => Some(SidecarAprovacao {
                        desde_ms: campo_instante(sv, "desdeMs").unwrap_or(f64::NAN),
                        mtime_ms: campo_instante(sv, "mtimeMs").unwrap_or(f64::NAN),
                        mensagem: sv.get("mensagem").and_then(Jv::str).cloned(),
                    }),
                };
                match classificacao::avaliar_aguardando_aprovacao(sidecar.as_ref(), campo_instante(&op, "mtimeTranscript"), campo_num(&op, "agoraMs")) {
                    None => o.push_str("null"),
                    Some(a) => {
                        o.push_str("{\"desde\":");
                        if a.desde_ms.is_nan() {
                            o.push_str("null");
                        } else {
                            texto(&mut o, &tarefas_transcripts::datas::to_iso(a.desde_ms));
                        }
                        o.push_str(",\"mensagem\":");
                        opt_texto16(&mut o, a.mensagem.as_deref());
                        o.push('}');
                    }
                }
            }
            "ressalva" => {
                let mut sessoes: Vec<VistaRessalva> = itens(op.get("sessoes"))
                    .into_iter()
                    .map(|v| VistaRessalva {
                        claude_session_id: campo_texto(v, "claudeSessionId"),
                        origem_app: matches!(v.get("origemApp"), Some(Jv::Bool(true))),
                        cwd: v.get("cwd").and_then(Jv::str).cloned(),
                        estado: estado_de(v.get("estado")),
                        ultimo_turno_em: campo_data(v, "ultimoTurnoEm"),
                        spawned_at: campo_data(v, "spawnedAt"),
                    })
                    .collect();
                let mut ident: HashMap<String, Option<Identidade>> = HashMap::new();
                if let Some(Jv::Obj(pares)) = op.get("identidades") {
                    for (k, v) in pares {
                        ident.insert(String::from_utf16_lossy(k), identidade_de(Some(v)));
                    }
                }
                let mut ressalvas = vec![None; sessoes.len()];
                classificacao::anotar_ressalva_clear(&mut sessoes, &mut ressalvas, &ident, tarefas_transcripts::datas::time_clip(campo_num(&op, "agoraMs")));
                o.push('[');
                for (i, s) in sessoes.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push_str("{\"claudeSessionId\":");
                    texto(&mut o, &s.claude_session_id);
                    let _ = write!(o, ",\"estado\":\"{}\",\"ressalva\":", s.estado.como_texto());
                    match ressalvas[i] {
                        Some(r) => texto(&mut o, r),
                        None => o.push_str("null"),
                    }
                    o.push('}');
                }
                o.push(']');
            }
            // ---- subfatia 5: pecas com I/O
            "env" => {
                let nome = campo_texto(&op, "nome");
                match op.get("valor").and_then(Jv::str) {
                    // SAFETY: processo de teste com uma thread so.
                    Some(v) => unsafe { std::env::set_var(&nome, String::from_utf16_lossy(v)) },
                    None => unsafe { std::env::remove_var(&nome) },
                }
                o.push_str("true");
            }
            "dirAprov" => texto(&mut o, &sistema::diretorio_sidecars_aprovacao()),
            "sidecarAprov" => match sistema::ler_sidecar_aprovacao(&campo_texto(&op, "id"), &campo_texto(&op, "dir")) {
                Some(l) => {
                    o.push('{');
                    campo(&mut o, "desdeMs");
                    num(&mut o, l.sidecar.desde_ms);
                    campo(&mut o, "mtimeMs");
                    num(&mut o, l.sidecar.mtime_ms);
                    campo(&mut o, "mensagem");
                    opt16(&mut o, &l.sidecar.mensagem);
                    campo(&mut o, "transcriptPath");
                    opt16(&mut o, &l.transcript_path);
                    campo(&mut o, "mtimeTranscript");
                    opt_num(&mut o, sistema::mtime_transcript_do_sidecar(Some(&l)));
                    o.push('}');
                }
                None => o.push_str("null"),
            },
            "tmpdir" => texto(&mut o, &sistema::tmpdir()),
            "caminhoPid" => texto(&mut o, &sistema::caminho_sidecar_pid(&campo_texto(&op, "id"))),
            "lerPid" => opt_num(&mut o, sistema::ler_pid_do_sidecar(&campo_texto(&op, "id"))),
            "parsearPid" => opt_num(&mut o, sistema::parsear_pid(&campo_texto(&op, "texto"))),
            "bootAt" => {
                let b = sistema::calcular_boot_at_arredondado(campo_num(&op, "agoraMs"), campo_num(&op, "uptime"));
                if b.is_nan() { o.push_str("null") } else { texto(&mut o, &tarefas_transcripts::datas::to_iso(b)) }
            }
            "prefiltro" => texto(&mut o, sistema::avaliar_pre_filtro_pid(campo_num(&op, "pid")).como_texto()),
            "identidadeProcessos" => {
                let cands: Vec<sistema::CandidatoIdentidade> = itens(op.get("candidatos"))
                    .into_iter()
                    .map(|c| sistema::CandidatoIdentidade {
                        claude_session_id: campo_texto(c, "claudeSessionId"),
                        pid: campo_num(c, "pid"),
                        spawned_at_ms: campo_data(c, "spawnedAt").unwrap_or(f64::NAN),
                    })
                    .collect();
                let mut pares_v: Vec<_> = sistema::confirmar_identidade_processos(&cands).into_iter().collect();
                pares_v.sort_by(|a, b| a.0.cmp(&b.0));
                o.push('[');
                for (i, (k, v)) in pares_v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    o.push('[');
                    texto(&mut o, k);
                    o.push(',');
                    texto(&mut o, v.como_texto());
                    o.push(']');
                }
                o.push(']');
            }
            "workspace" => {
                let cwd = op.get("cwd").and_then(Jv::str).cloned();
                let ws = op.get("ws").and_then(Jv::str).map(|s| String::from_utf16_lossy(s));
                texto16(&mut o, &sistema::resolver_workspace(cwd.as_deref(), ws.as_deref(), sistema::workspace_root()));
            }
            "avancar" => {
                t.relogio_mut().0 += op.get("ms").and_then(Jv::num).unwrap_or(0.0);
                o.push_str("true");
            }
            outra => {
                eprintln!("operacao desconhecida: {outra}");
                std::process::exit(2);
            }
        }
        let _ = writeln!(stdout, "{o}");
        let _ = stdout.flush();
    }
}
