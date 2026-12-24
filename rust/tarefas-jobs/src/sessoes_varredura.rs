//! `lib/jobSessoesVarredura.ts` + `scripts/job-sessoes-varredura.ts`: roda a cada
//! minuto e manda 1 ntfy quando uma sessão do Claude Code ENTRA em "aguardando
//! aprovação". Dedup pelo `detail` do JobRun ok, com a chave `<id>@<desde ISO>`.
//!
//! Como no TS: sem ninguém aguardando o banco nem é aberto; a regra das 24 h usa o
//! relógio real; o relógio injetado só dá o dia lógico do JobRun.

use std::fs;

use chrono::{TimeZone, Utc};
use tarefas_dados::tempo::Ms;
use tarefas_dados::{Erro, Resultado, SqlitePool, jobrun, sessoes};
use tarefas_transcripts::json::{self, Jv, Utf16};
use tarefas_transcripts::{classificacao, datas, sistema};

use crate::comum::{com_retry, dia_logico};
use crate::ntfy;

pub const NOME: &str = "sessoes-varredura";
/// Sem o prefixo `TAREFAS_`: é o nome que a rotina `.cmd` já usava.
pub const VAR_PING: &str = "SESSOES_VARREDURA_PING";

#[derive(Debug, PartialEq)]
pub enum Status {
    Ok,
    Avisou,
    AlertaFalhou,
}

pub struct Saida {
    pub status: Status,
    pub avisadas: usize,
}

impl Saida {
    pub fn linha(&self) -> String {
        let s = match self.status {
            Status::Ok => "ok",
            Status::Avisou => "avisou",
            Status::AlertaFalhou => "alerta_falhou",
        };
        format!("job-sessoes-varredura: {s} ({} aviso(s))", self.avisadas)
    }
}

pub struct Pendente {
    id: String,
    desde_ms: f64,
    cwd: Option<Utf16>,
}

impl Pendente {
    fn chave(&self) -> String {
        format!("{}@{}", self.id, datas::to_iso(self.desde_ms))
    }
}

/// O segundo `readFile` do TS, só para o `cwd` (texto não vazio).
fn ler_cwd(caminho: &str) -> Option<Utf16> {
    let bytes = fs::read(caminho).ok()?;
    let texto = String::from_utf8_lossy(&bytes);
    let bruto = json::parse(texto.strip_prefix('\u{FEFF}').unwrap_or(&texto))?;
    bruto.get("cwd").and_then(Jv::str).filter(|s| !s.is_empty()).cloned()
}

/// `listarPendentesAprovacao()`: pasta ausente ou ilegível = lista vazia.
pub fn listar_pendentes(diretorio: &str, agora: Ms) -> Vec<Pendente> {
    let Ok(ler) = fs::read_dir(diretorio) else { return Vec::new() };
    let mut saida = Vec::new();
    for nome in ler.filter_map(|e| e.ok()).filter_map(|e| e.file_name().into_string().ok()) {
        let Some(id) = nome.strip_suffix(".json") else { continue };
        let Some(lido) = sistema::ler_sidecar_aprovacao(id, diretorio) else { continue };
        let cwd = ler_cwd(&format!("{diretorio}\\{nome}"));
        let mtime = sistema::mtime_transcript_do_sidecar(Some(&lido));
        if let Some(a) = classificacao::avaliar_aguardando_aprovacao(Some(&lido.sidecar), mtime, agora.0 as f64) {
            saida.push(Pendente { id: id.to_string(), desde_ms: a.desde_ms, cwd });
        }
    }
    saida
}

fn hora_sp(ms: f64) -> String {
    Utc.timestamp_millis_opt(ms as i64)
        .single()
        .unwrap_or_default()
        .with_timezone(&chrono_tz::America::Sao_Paulo)
        .format("%H:%M")
        .to_string()
}

/// `runJobSessoesVarredura` depois de achar alguém aguardando.
pub async fn rodar(pool: &SqlitePool, aguardando: &[Pendente], agora: Ms) -> Resultado<Saida> {
    // (chave, linha da mensagem). A linha fica em UTF-16: o cwd pode ter surrogate solto.
    let mut novas: Vec<(String, Utf16)> = Vec::new();
    for s in aguardando {
        let chave = s.chave();
        if jobrun::ok_com_detalhe(pool, NOME, &chave).await?.is_some() {
            continue;
        }
        // `titulo ?? cwd ?? id`: título vazio de uma linha existente fica vazio.
        let rotulo: Utf16 = match sessoes::buscar_por_claude_id(pool, &s.id).await? {
            Some(l) => l.titulo_janela.encode_utf16().collect(),
            None => s.cwd.clone().unwrap_or_else(|| s.id.encode_utf16().collect()),
        };
        let mut linha: Utf16 = "- ".encode_utf16().collect();
        linha.extend(rotulo);
        linha.extend(format!(" desde {}", hora_sp(s.desde_ms)).encode_utf16());
        novas.push((chave, linha));
    }
    if novas.is_empty() {
        return Ok(Saida { status: Status::Ok, avisadas: 0 });
    }

    let hoje = dia_logico(agora);
    let run = com_retry(|| jobrun::iniciar(pool, NOME, &hoje)).await?;
    let n = novas.len();
    // Corpo genérico: nada que identifique caso, órgão ou pasta sai no push.
    let corpo = format!("{n} sessao(oes) aguardando aprovacao. Abra /sessoes.");
    let topico = ntfy::topico_alerta();
    let envio = ntfy::enviar(&ntfy::Notificacao {
        titulo: "Tarefas: sessao aguardando aprovacao",
        mensagem: &corpo,
        // 4 e nao 5: no mesmo topico, a 5 toca como o alarme de prazo fatal.
        prioridade: 4,
        topico: Some(&topico),
    })
    .await;

    // Montado DEPOIS do envio: com surrogate solto o Prisma recusa o `detail` só aqui,
    // o push já saiu e o JobRun fica "em andamento".
    let mut mensagem: Utf16 = format!("{n} sessao(oes) esperando sua aprovacao:\n").encode_utf16().collect();
    for (i, (_, linha)) in novas.iter().enumerate() {
        if i > 0 {
            mensagem.push(u16::from(b'\n'));
        }
        mensagem.extend_from_slice(linha);
    }
    let mensagem = String::from_utf16(&mensagem).map_err(|_| Erro::Recusa("detail com surrogate solto".to_string()))?;

    let (status, detalhe, saida) = match envio {
        Err(e) => (
            "error",
            format!("{mensagem}\nntfy falhou: {e}"),
            Saida { status: Status::AlertaFalhou, avisadas: 0 },
        ),
        Ok(()) => {
            let chaves: Vec<String> = novas.iter().map(|(c, _)| format!("[chave:{c}]")).collect();
            ("ok", format!("{mensagem}\n{}", chaves.join("\n")), Saida { status: Status::Avisou, avisadas: n })
        }
    };
    com_retry(|| jobrun::finalizar(pool, &run.id, status, Some(&detalhe))).await?;
    Ok(saida)
}
