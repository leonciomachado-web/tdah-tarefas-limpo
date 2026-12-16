//! `app/api/sessoes/route.ts`: `listarSessoes` e `janelasDeConsumo` de `lib/sessoes.ts`.
//!
//! As peças puras e as de I/O estão em `tarefas-transcripts` (subfatias 1 a 5, conferidas pelo
//! `rust/f3/conferir-transcripts.mjs`). Aqui fica só a orquestração, na ordem do TS, e o corpo
//! escrito como o `JSON.stringify` (`json_js`).
//!
//! Os caches de `lib/transcripts.ts` vivem entre os polls; aqui ficam num `Transcripts` único,
//! atrás de um mutex que só é pego dentro do `spawn_blocking` (nunca atravessa um `.await`).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use tarefas_dados::modelos::SessaoClaude;
use tarefas_dados::tempo::Ms;
use tarefas_dados::{SqlitePool, sessoes, settings, worklog as dados_worklog};
use tarefas_transcripts::classificacao::{
    self, Estado, Identidade, Motivo, SessaoParaClassificar, VistaRessalva, avaliar_aguardando_aprovacao,
    classificar_estado, indices_ressalva_clear,
};
use tarefas_transcripts::consumo::{self, ConsumoSessao, JanelaConsumo, JanelasDeConsumo, Metas};
use tarefas_transcripts::json::Utf16;
use tarefas_transcripts::{LeituraSessao, Transcripts, Uso, sistema};

use crate::json_js::{self, Objeto};
use crate::worklog::{Sessao as SessaoWorklog, agrupar};
use crate::{VARY_NEXT, erro_interno};

const ESCOPO_MTIME_MINIMO_DIAS: f64 = 8.0;
const TOLERANCIA_BOOT_MS: f64 = 60_000.0;

fn transcripts() -> &'static Mutex<Transcripts> {
    static T: OnceLock<Mutex<Transcripts>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(Transcripts::default()))
}

fn agora_ms() -> f64 {
    Ms::agora().0 as f64
}

/// `SessaoClaude` como o `listarSessoes` a enxerga depois da rede de segurança do PID.
struct Linha {
    db: SessaoClaude,
    spawn_pid: Option<f64>,
    boot_at: Option<f64>,
}

/// `DiagnosticoAnomaliasTranscript`.
#[derive(Default)]
struct Anomalias {
    linhas_descartadas: f64,
    linhas_sem_chave: f64,
    arquivos_com_erro: f64,
    divergencias_session_id: f64,
    linhas_sem_quebra_de_cache: f64,
    tokens_cache_sem_quebra: f64,
}

impl Anomalias {
    fn somar(&mut self, l: &LeituraSessao) {
        self.linhas_descartadas += l.linhas_descartadas as f64;
        self.linhas_sem_chave += l.linhas_sem_chave as f64;
        self.arquivos_com_erro += l.arquivos_com_erro as f64;
        self.divergencias_session_id += l.divergencias_session_id as f64;
        self.linhas_sem_quebra_de_cache += l.linhas_sem_quebra_de_cache as f64;
        self.tokens_cache_sem_quebra += l.tokens_cache_sem_quebra;
    }

    fn escrever(&self, s: &mut String) {
        let mut o = Objeto::novo(s);
        o.num("linhasDescartadas", self.linhas_descartadas);
        o.num("linhasSemChave", self.linhas_sem_chave);
        o.num("arquivosComErro", self.arquivos_com_erro);
        o.num("divergenciasSessionId", self.divergencias_session_id);
        o.num("linhasSemQuebraDeCache", self.linhas_sem_quebra_de_cache);
        o.num("tokensCacheSemQuebra", self.tokens_cache_sem_quebra);
        o.fim();
    }
}

/// `SessaoDashboard`, campos na ordem do objeto montado no TS.
struct SessaoDashboard {
    claude_session_id: String,
    origem_app: bool,
    task_id: Option<String>,
    titulo_janela: Option<String>,
    cwd: Option<Utf16>,
    workspace: Utf16,
    spawned_at: Option<f64>,
    encerrada_em: Option<f64>,
    estado: Option<Estado>,
    motivo: Option<Motivo>,
    ressalva: Option<&'static str>,
    aguardando: Option<classificacao::AguardandoAprovacao>,
    ultimo_turno_em: Option<f64>,
    turnos: Option<f64>,
    ultimo_turno_resumo: Option<String>,
    consumo: ConsumoSessao,
}

impl SessaoDashboard {
    fn escrever(&self, s: &mut String) {
        let mut o = Objeto::novo(s);
        o.texto("claudeSessionId", Some(&self.claude_session_id));
        o.booleano("origemApp", self.origem_app);
        o.texto("taskId", self.task_id.as_deref());
        o.texto("tituloJanela", self.titulo_janela.as_deref());
        o.texto16("cwd", self.cwd.as_deref());
        o.texto16("workspace", Some(&self.workspace));
        o.data("spawnedAt", self.spawned_at);
        o.data("encerradaEm", self.encerrada_em);
        o.texto("estado", self.estado.map(Estado::como_texto));
        o.texto("motivo", self.motivo.map(Motivo::como_texto));
        o.texto("ressalva", self.ressalva);
        match &self.aguardando {
            None => o.chave("aguardandoAprovacao").push_str("null"),
            Some(a) => {
                let mut a_o = Objeto::novo(o.chave("aguardandoAprovacao"));
                a_o.data("desde", Some(a.desde_ms));
                a_o.texto16("mensagem", a.mensagem.as_deref());
                a_o.fim();
            }
        }
        o.data("ultimoTurnoEm", self.ultimo_turno_em);
        o.num_ou_null("turnos", self.turnos);
        o.texto("ultimoTurnoResumo", self.ultimo_turno_resumo.as_deref());
        o.num_ou_null("tokens", self.consumo.tokens);
        o.num_ou_null("tokensSubagentes", self.consumo.tokens_subagentes);
        o.num_ou_null("custoUsd", self.consumo.custo_usd);
        lista16(o.chave("modelosNaoTabelados"), &self.consumo.modelos_nao_tabelados);
        o.fim();
    }
}

fn lista16(s: &mut String, itens: &[Utf16]) {
    s.push('[');
    for (i, m) in itens.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        json_js::texto16(s, m);
    }
    s.push(']');
}

fn escrever_uso(s: &mut String, u: &Uso) {
    let mut o = Objeto::novo(s);
    o.num("input", u.input);
    o.num("output", u.output);
    o.num("cacheRead", u.cache_read);
    o.num("cacheWrite5m", u.cache_write_5m);
    o.num("cacheWrite1h", u.cache_write_1h);
    o.fim();
}

/// `serializarJanela`: `porModelo` (um `Map`) vira objeto.
fn escrever_janela(s: &mut String, j: &JanelaConsumo) {
    let mut o = Objeto::novo(s);
    o.num("tokens", j.tokens);
    o.num_ou_null("custoUsd", j.custo_usd);
    lista16(o.chave("modelosNaoTabelados"), &j.modelos_nao_tabelados);
    {
        let mut pm = Objeto::novo(o.chave("porModelo"));
        for (modelo, uso) in &j.por_modelo {
            escrever_uso(pm.chave16(modelo), uso);
        }
        pm.fim();
    }
    o.texto("rotulo", Some(&j.rotulo));
    o.fim();
}

/// Tudo o que é síncrono (transcripts, sidecars, PowerShell) de uma vez, fora do runtime.
struct Calculado {
    sessoes: Vec<SessaoDashboard>,
    diagnostico: [f64; 4],
    anomalias: Anomalias,
    raiz_acessivel: bool,
    /// Conhecidas que o TS mandaria a `encerrarSessao`.
    encerrar: Vec<String>,
    janelas: Option<JanelasDeConsumo>,
}

fn calcular(linhas: Vec<Linha>, worklogs: Vec<SessaoWorklog>, agora: f64, metas: Option<Metas>) -> Calculado {
    let raiz = sistema::raiz_transcripts();
    let raiz_ws = sistema::workspace_root();
    let dir_aprov = sistema::diretorio_sidecars_aprovacao();
    let por_sessao: HashMap<&str, &SessaoWorklog> = worklogs.iter().map(|w| (w.session_id.as_str(), w)).collect();

    let boot_atual = sistema::calcular_boot_at_arredondado(agora_ms(), sistema::uptime_s());

    let candidatos: Vec<sistema::CandidatoIdentidade> = linhas
        .iter()
        .filter(|l| l.db.encerrada_em.is_none())
        .filter_map(|l| {
            let (_, boot_at) = (l.spawn_pid?, l.boot_at?);
            // `bootAt.getTime() < bootAtual.getTime() - TOLERANCIA` pula; NaN não pula.
            if boot_at < boot_atual - TOLERANCIA_BOOT_MS {
                return None;
            }
            Some(sistema::CandidatoIdentidade {
                claude_session_id: l.db.claude_session_id.clone(),
                pid: l.spawn_pid?,
                spawned_at_ms: l.db.spawned_at.0 as f64,
            })
        })
        .collect();
    let identidades =
        if candidatos.is_empty() { HashMap::new() } else { sistema::confirmar_identidade_processos(&candidatos) };

    let mut t = transcripts().lock().unwrap_or_else(|e| e.into_inner());
    let recentes = t.listar_sessoes_recentes(ESCOPO_MTIME_MINIMO_DIAS, &raiz, Some(agora));
    let mtime_por_sessao: HashMap<&str, f64> =
        recentes.sessoes.iter().map(|r| (r.session_id.as_str(), r.mtime_mais_recente_ms)).collect();

    let mut resultado = Vec::new();
    let mut identidade_conhecida: HashMap<String, Option<Identidade>> = HashMap::new();
    let mut diagnostico = [0.0; 4];
    let mut anomalias = Anomalias::default();
    let mut encerrar = Vec::new();

    let turnos_de = |id: &str| {
        let w = por_sessao.get(id);
        let turnos = w.map(|w| w.turnos.len() as f64);
        let resumo = w.and_then(|w| w.turnos.first()).and_then(|t| t.summary.clone());
        (w.copied(), turnos, resumo)
    };

    for l in &linhas {
        let id = l.db.claude_session_id.as_str();
        let (worklog, turnos, resumo) = turnos_de(id);
        let leitura = t.ler_sessao(id, &raiz);
        let consumo = consumo::calcular_consumo_sessao(leitura.as_ref());
        if let Some(le) = &leitura {
            anomalias.somar(le);
        }
        let identidade = match (l.spawn_pid, l.boot_at) {
            (Some(_), Some(_)) => identidades.get(id).copied(),
            _ => None,
        };
        let para_classificar = SessaoParaClassificar {
            encerrada_em: l.db.encerrada_em.map(|m| m.0 as f64),
            spawn_pid: l.spawn_pid,
            boot_at: l.boot_at,
            boot_atual: Some(boot_atual),
            identidade,
        };
        let mtime = mtime_por_sessao.get(id).copied();
        let (estado, motivo) = classificar_estado(&para_classificar, mtime, agora);
        identidade_conhecida.insert(id.to_string(), identidade);
        match motivo {
            Motivo::IdentidadeFalhouFerramenta => diagnostico[0] += 1.0,
            Motivo::IdentidadeRejeitada => diagnostico[1] += 1.0,
            Motivo::SemSpawnPidRegistrado => diagnostico[2] += 1.0,
            Motivo::RebootInvalidouPid => diagnostico[3] += 1.0,
            _ => {}
        }
        if l.db.encerrada_em.is_none() && estado == Estado::Encerrada {
            encerrar.push(id.to_string());
        }
        let cwd16 = tarefas_transcripts::json::utf16(&l.db.cwd);
        let workspace =
            sistema::resolver_workspace(Some(&cwd16), worklog.and_then(|w| w.workspace.as_deref()), raiz_ws);

        let aguardando = if estado == Estado::Encerrada {
            None
        } else {
            let lido = sistema::ler_sidecar_aprovacao(id, &dir_aprov);
            let mtime_tr = mtime.or_else(|| sistema::mtime_transcript_do_sidecar(lido.as_ref()));
            avaliar_aguardando_aprovacao(lido.as_ref().map(|x| &x.sidecar), mtime_tr, agora)
        };

        resultado.push(SessaoDashboard {
            claude_session_id: id.to_string(),
            origem_app: true,
            task_id: l.db.task_id.clone(),
            titulo_janela: Some(l.db.titulo_janela.clone()),
            cwd: Some(cwd16),
            workspace,
            spawned_at: Some(l.db.spawned_at.0 as f64),
            encerrada_em: l.db.encerrada_em.map(|m| m.0 as f64).or((estado == Estado::Encerrada).then_some(agora)),
            estado: Some(estado),
            motivo: Some(motivo),
            ressalva: None,
            aguardando,
            ultimo_turno_em: mtime,
            turnos,
            ultimo_turno_resumo: resumo,
            consumo,
        });
    }

    let conhecidos: std::collections::HashSet<&str> = linhas.iter().map(|l| l.db.claude_session_id.as_str()).collect();
    for r in &recentes.sessoes {
        let id = r.session_id.as_str();
        if conhecidos.contains(id) {
            continue;
        }
        let (worklog, turnos, resumo) = turnos_de(id);
        let leitura = t.ler_sessao(id, &raiz);
        let consumo = consumo::calcular_consumo_sessao(leitura.as_ref());
        if let Some(le) = &leitura {
            anomalias.somar(le);
        }
        let cwd = leitura
            .as_ref()
            .and_then(|le| le.cwd.clone())
            .or_else(|| worklog.map(|w| tarefas_transcripts::json::utf16(&w.cwd)));
        let workspace = sistema::resolver_workspace(cwd.as_deref(), worklog.and_then(|w| w.workspace.as_deref()), raiz_ws);
        let lido = sistema::ler_sidecar_aprovacao(id, &dir_aprov);
        let aguardando = avaliar_aguardando_aprovacao(lido.as_ref().map(|x| &x.sidecar), Some(r.mtime_mais_recente_ms), agora);
        resultado.push(SessaoDashboard {
            claude_session_id: id.to_string(),
            origem_app: false,
            task_id: None,
            titulo_janela: None,
            cwd,
            workspace,
            spawned_at: None,
            encerrada_em: None,
            estado: None,
            motivo: None,
            ressalva: None,
            aguardando,
            ultimo_turno_em: Some(r.mtime_mais_recente_ms),
            turnos,
            ultimo_turno_resumo: resumo,
            consumo,
        });
    }

    // `anotarRessalvaClear`: a 3ª passada, no array completo.
    let vistas: Vec<VistaRessalva> = resultado
        .iter()
        .map(|s| VistaRessalva {
            claude_session_id: s.claude_session_id.clone(),
            origem_app: s.origem_app,
            cwd: s.cwd.clone(),
            estado: s.estado.unwrap_or(Estado::Indeterminada),
            ultimo_turno_em: s.ultimo_turno_em.map(tarefas_transcripts::datas::time_clip).filter(|m| !m.is_nan()),
            spawned_at: s.spawned_at,
        })
        .collect();
    for i in indices_ressalva_clear(&vistas, &identidade_conhecida, agora) {
        resultado[i].ressalva = Some(classificacao::RESSALVA_POSSIVEL_CLEAR);
        resultado[i].estado = Some(Estado::Aberta);
    }

    let janelas = metas.and_then(|m| t.janelas_de_consumo(agora, &raiz, m));

    Calculado {
        sessoes: resultado,
        diagnostico,
        anomalias,
        raiz_acessivel: recentes.raiz_acessivel,
        encerrar,
        janelas,
    }
}

/// O 1º `resumo` da query, decodificado como o `URLSearchParams.get`.
fn parametro(query: Option<&str>, nome: &str) -> Option<String> {
    form_urlencoded::parse(query?.as_bytes()).find(|(k, _)| k == nome).map(|(_, v)| v.into_owned())
}

fn resposta(corpo: String) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::VARY, VARY_NEXT)
        .body(Body::from(corpo))
        .unwrap_or_else(|_| erro_interno("resposta inválida"))
}

/// `listarSessoes`: a rede de segurança do PID (com gravação best-effort) antes de classificar.
async fn linhas_com_pid(pool: &SqlitePool) -> Result<Vec<Linha>, String> {
    let mut linhas: Vec<Linha> = sessoes::listar(pool)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|db| Linha { spawn_pid: db.spawn_pid.map(|p| p as f64), boot_at: db.boot_at.map(|m| m.0 as f64), db })
        .collect();
    for l in &mut linhas {
        if l.db.encerrada_em.is_some() || l.spawn_pid.is_some() {
            continue;
        }
        let id = l.db.claude_session_id.clone();
        let Some(pid) = tokio::task::spawn_blocking(move || sistema::ler_pid_do_sidecar(&id)).await.ok().flatten() else {
            continue;
        };
        let boot_at = sistema::calcular_boot_at_arredondado(agora_ms(), sistema::uptime_s());
        // `registrarSpawnPidBestEffort`: falha só no log. O Prisma recusa Int acima de 32 bits
        // e Date inválido; aqui a gravação é pulada nesses casos, o resultado em memória fica.
        if pid <= i32::MAX as f64
            && !boot_at.is_nan()
            && let Err(e) = sessoes::gravar_pid(pool, &l.db.claude_session_id, pid as i64, Ms(boot_at as i64)).await
        {
            eprintln!("registrarSpawnPidBestEffort: falhou {}: {e}", l.db.claude_session_id);
        }
        l.spawn_pid = Some(pid);
        l.boot_at = Some(boot_at);
    }
    Ok(linhas)
}

/// `GET`: `?resumo=contagem` devolve só `{ contagemAbertaParada }`; sem ele, a lista completa.
pub async fn get(pool: &SqlitePool, query: Option<&str>) -> Response {
    let agora = agora_ms();
    let contagem = parametro(query, "resumo").as_deref() == Some("contagem");

    let linhas = match linhas_com_pid(pool).await {
        Ok(l) => l,
        Err(e) => return erro_interno(&e),
    };
    let worklogs = match dados_worklog::listar(pool).await {
        Ok(w) => agrupar(w),
        Err(e) => return erro_interno(&e.to_string()),
    };
    let metas = if contagem {
        None
    } else {
        match settings::get_settings(pool).await {
            Ok(s) => Some(Metas {
                meta_5h_usd: s.meta_custo5h_usd,
                meta_7d_usd: s.meta_custo7d_usd,
                meta_tokens_5h: s.meta_tokens5h.map(|v| v as f64),
            }),
            Err(e) => return erro_interno(&e.to_string()),
        }
    };

    let calc = match tokio::task::spawn_blocking(move || calcular(linhas, worklogs, agora, metas)).await {
        Ok(c) => c,
        Err(e) => return erro_interno(&e.to_string()),
    };
    for id in &calc.encerrar {
        if let Err(e) = sessoes::encerrar(pool, id, Ms(agora as i64)).await {
            return erro_interno(&e.to_string());
        }
    }

    let mut s = String::new();
    if contagem {
        let n = calc.sessoes.iter().filter(|x| x.origem_app && x.estado == Some(Estado::AbertaParada)).count();
        let mut o = Objeto::novo(&mut s);
        o.num("contagemAbertaParada", n as f64);
        o.fim();
        return resposta(s);
    }
    let Some(janelas) = &calc.janelas else {
        return erro_interno("janelasDeConsumo: agora invalido");
    };
    let mut o = Objeto::novo(&mut s);
    {
        let lista = o.chave("sessoes");
        lista.push('[');
        for (i, x) in calc.sessoes.iter().enumerate() {
            if i > 0 {
                lista.push(',');
            }
            x.escrever(lista);
        }
        lista.push(']');
    }
    {
        let mut d = Objeto::novo(o.chave("diagnostico"));
        d.num("identidadeErro", calc.diagnostico[0]);
        d.num("identidadeRejeitada", calc.diagnostico[1]);
        d.num("semSpawnPidRegistrado", calc.diagnostico[2]);
        d.num("rebootInvalidouPid", calc.diagnostico[3]);
        calc.anomalias.escrever(d.chave("anomaliasTranscript"));
        d.booleano("raizTranscriptsAcessivel", calc.raiz_acessivel);
        d.fim();
    }
    {
        let mut j = Objeto::novo(o.chave("janelas"));
        escrever_janela(j.chave("cincoHoras"), &janelas.cinco_horas);
        escrever_janela(j.chave("seteDias"), &janelas.sete_dias);
        j.booleano("parcial", true);
        j.texto("dataTabelaPrecos", Some(consumo::DATA_TABELA_PRECOS));
        j.num_ou_null("meta5hUsd", janelas.metas.meta_5h_usd);
        j.num_ou_null("meta7dUsd", janelas.metas.meta_7d_usd);
        j.num_ou_null("metaTokens5h", janelas.metas.meta_tokens_5h);
        {
            let a = &janelas.anomalias;
            let mut ao = Objeto::novo(j.chave("anomaliasTranscript"));
            ao.num("linhasDescartadas", a.linhas_descartadas as f64);
            ao.num("linhasSemChave", a.linhas_sem_chave as f64);
            ao.num("arquivosComErro", a.arquivos_com_erro as f64);
            ao.num("divergenciasSessionId", a.divergencias_session_id as f64);
            ao.num("linhasSemQuebraDeCache", a.linhas_sem_quebra_de_cache as f64);
            ao.num("tokensCacheSemQuebra", a.tokens_cache_sem_quebra);
            ao.fim();
        }
        j.booleano("raizTranscriptsAcessivel", janelas.raiz_acessivel);
        j.fim();
    }
    o.fim();
    resposta(s)
}
