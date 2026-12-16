//! Porte das funções puras de classificação de `lib/sessoes.ts`: `classificarEstado`,
//! `avaliarIdentidadeProcesso`, `avaliarAguardandoAprovacao` e `anotarRessalvaClear`.
//!
//! Instantes são `f64` em ms, como o `getTime()` do JS: um `Date` inválido vira `NaN`, e toda
//! comparação com `NaN` dá falso, igual ao TS. O que chama o PowerShell ou o `process.kill`
//! (`avaliarPreFiltroPid`, `confirmarIdentidadeProcessos`) fica para a rota (subfatia 5).
//! Conferido por `rust/f3/conferir-transcripts.mjs`.

use crate::datas;
use crate::json::Utf16;
use std::collections::HashMap;

pub const LIMIAR_TRANSCRIPT_PARADO_MS: f64 = 30.0 * 60.0 * 1000.0;
const TOLERANCIA_BOOT_MS: f64 = 60_000.0;
pub const TOLERANCIA_IDENTIDADE_MS: f64 = 2.0 * 60.0 * 1000.0;
pub const LIMITE_SIDECAR_SEM_TRANSCRIPT_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
pub const RESSALVA_POSSIVEL_CLEAR: &str = "possivelmente a mesma janela apos /clear";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Estado {
    Aberta,
    AbertaParada,
    Encerrada,
    Indeterminada,
}

impl Estado {
    pub fn como_texto(self) -> &'static str {
        match self {
            Estado::Aberta => "aberta",
            Estado::AbertaParada => "aberta_parada",
            Estado::Encerrada => "encerrada",
            Estado::Indeterminada => "indeterminada",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Identidade {
    Confirmada,
    Negada,
    Erro,
}

impl Identidade {
    pub fn como_texto(self) -> &'static str {
        match self {
            Identidade::Confirmada => "confirmada",
            Identidade::Negada => "negada",
            Identidade::Erro => "erro",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motivo {
    EncerradaNoBanco,
    SemSpawnPidRegistrado,
    RebootInvalidouPid,
    IdentidadeFalhouFerramenta,
    IdentidadeRejeitada,
    IdentidadeConfirmadaMtimeRecente,
    IdentidadeConfirmadaMtimeAusente,
    IdentidadeConfirmadaMtimeAntigo,
}

impl Motivo {
    pub fn como_texto(self) -> &'static str {
        match self {
            Motivo::EncerradaNoBanco => "encerrada_no_banco",
            Motivo::SemSpawnPidRegistrado => "sem_spawn_pid_registrado",
            Motivo::RebootInvalidouPid => "reboot_invalidou_pid",
            Motivo::IdentidadeFalhouFerramenta => "identidade_falhou_ferramenta",
            Motivo::IdentidadeRejeitada => "identidade_rejeitada",
            Motivo::IdentidadeConfirmadaMtimeRecente => "identidade_confirmada_mtime_recente",
            Motivo::IdentidadeConfirmadaMtimeAusente => "identidade_confirmada_mtime_ausente",
            Motivo::IdentidadeConfirmadaMtimeAntigo => "identidade_confirmada_mtime_antigo",
        }
    }
}

/// `SessaoParaClassificar`. `encerrada_em` só importa por existir; `spawn_pid` também.
#[derive(Clone, Debug, Default)]
pub struct SessaoParaClassificar {
    pub encerrada_em: Option<f64>,
    pub spawn_pid: Option<f64>,
    pub boot_at: Option<f64>,
    pub boot_atual: Option<f64>,
    pub identidade: Option<Identidade>,
}

/// `classificarEstado`, na ordem exata (a) a (e) do TS.
pub fn classificar_estado(s: &SessaoParaClassificar, mtime_mais_recente_ms: Option<f64>, agora_ms: f64) -> (Estado, Motivo) {
    if s.encerrada_em.is_some() {
        return (Estado::Encerrada, Motivo::EncerradaNoBanco);
    }
    let (Some(_), Some(boot_at)) = (s.spawn_pid, s.boot_at) else {
        return (Estado::Indeterminada, Motivo::SemSpawnPidRegistrado);
    };
    match s.boot_atual {
        None => return (Estado::Indeterminada, Motivo::RebootInvalidouPid),
        Some(atual) if boot_at < atual - TOLERANCIA_BOOT_MS => {
            return (Estado::Indeterminada, Motivo::RebootInvalidouPid);
        }
        _ => {}
    }
    match s.identidade {
        None | Some(Identidade::Erro) => return (Estado::Indeterminada, Motivo::IdentidadeFalhouFerramenta),
        Some(Identidade::Negada) => return (Estado::Encerrada, Motivo::IdentidadeRejeitada),
        Some(Identidade::Confirmada) => {}
    }
    match mtime_mais_recente_ms {
        None => (Estado::Aberta, Motivo::IdentidadeConfirmadaMtimeAusente),
        Some(m) if agora_ms - m <= LIMIAR_TRANSCRIPT_PARADO_MS => (Estado::Aberta, Motivo::IdentidadeConfirmadaMtimeRecente),
        Some(_) => (Estado::AbertaParada, Motivo::IdentidadeConfirmadaMtimeAntigo),
    }
}

/// Um item da resposta do `Get-CimInstance`. `None` num campo = ausente OU não string (o TS
/// compara `Name` com `!==` e testa `typeof CreationDate !== "string"`).
#[derive(Clone, Debug, Default)]
pub struct ProcessoWin32 {
    pub name: Option<Utf16>,
    pub creation_date: Option<Utf16>,
}

/// `avaliarIdentidadeProcesso`. Com `spawned_at_ms` NaN, a distância é NaN, o `>` dá falso e o
/// resultado é "confirmada", como no TS.
pub fn avaliar_identidade_processo(processo: Option<&ProcessoWin32>, spawned_at_ms: f64, tolerancia_ms: f64) -> Identidade {
    let Some(p) = processo else {
        return Identidade::Negada;
    };
    if p.name.as_deref() != Some(&crate::json::utf16("powershell.exe")[..]) {
        return Identidade::Negada;
    }
    let Some(cd) = &p.creation_date else {
        return Identidade::Erro;
    };
    let criado = datas::parse(cd);
    if criado.is_nan() {
        return Identidade::Erro;
    }
    if (criado - spawned_at_ms).abs() > tolerancia_ms {
        return Identidade::Negada;
    }
    Identidade::Confirmada
}

#[derive(Clone, Debug, Default)]
pub struct SidecarAprovacao {
    pub desde_ms: f64,
    pub mtime_ms: f64,
    pub mensagem: Option<Utf16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AguardandoAprovacao {
    /// Já passado pelo `TimeClip` do `new Date`: NaN quando o `Date` sai inválido.
    pub desde_ms: f64,
    pub mensagem: Option<Utf16>,
}

/// `avaliarAguardandoAprovacao`.
pub fn avaliar_aguardando_aprovacao(sidecar: Option<&SidecarAprovacao>, mtime_transcript_ms: Option<f64>, agora_ms: f64) -> Option<AguardandoAprovacao> {
    let s = sidecar?;
    match mtime_transcript_ms {
        Some(m) => {
            if m > s.mtime_ms {
                return None;
            }
        }
        None => {
            if agora_ms - s.mtime_ms > LIMITE_SIDECAR_SEM_TRANSCRIPT_MS {
                return None;
            }
        }
    }
    Some(AguardandoAprovacao { desde_ms: datas::time_clip(s.desde_ms), mensagem: s.mensagem.clone() })
}

/// Os campos de `SessaoDashboard` que `anotarRessalvaClear` lê.
#[derive(Clone, Debug)]
pub struct VistaRessalva {
    pub claude_session_id: String,
    pub origem_app: bool,
    pub cwd: Option<Utf16>,
    pub estado: Estado,
    pub ultimo_turno_em: Option<f64>,
    pub spawned_at: Option<f64>,
}

/// `normalizarCwdParaComparacao`: `/` vira `\` e `toLowerCase()`. Surrogate solitário fica como
/// está (o JS também não mexe nele) e separa os trechos: o contexto do sigma final não o
/// atravessa, porque ele não é letra nem ignorável de caixa.
pub fn normalizar_cwd(cwd: &[u16]) -> Utf16 {
    let mut saida = Vec::with_capacity(cwd.len());
    let mut trecho = String::new();
    let fechar = |trecho: &mut String, saida: &mut Vec<u16>| {
        saida.extend(trecho.to_lowercase().encode_utf16());
        trecho.clear();
    };
    for r in char::decode_utf16(cwd.iter().copied()) {
        match r {
            Ok('/') => trecho.push('\\'),
            Ok(c) => trecho.push(c),
            Err(e) => {
                fechar(&mut trecho, &mut saida);
                saida.push(e.unpaired_surrogate());
            }
        }
    }
    fechar(&mut trecho, &mut saida);
    saida
}

/// `anotarRessalvaClear` sem mutar: devolve os índices que o TS marcaria (ressalva + estado
/// "aberta"). As órfãs não estão no conjunto das candidatas (origem diferente), então marcar
/// durante o laço ou depois dá no mesmo.
pub fn indices_ressalva_clear(sessoes: &[VistaRessalva], identidade: &HashMap<String, Option<Identidade>>, agora_ms: f64) -> Vec<usize> {
    let mut por_cwd: HashMap<Utf16, Vec<usize>> = HashMap::new();
    for (i, s) in sessoes.iter().enumerate() {
        let Some(cwd) = &s.cwd else { continue };
        if !s.origem_app {
            continue;
        }
        if identidade.get(&s.claude_session_id).copied().flatten() != Some(Identidade::Confirmada) {
            continue;
        }
        if s.estado != Estado::AbertaParada {
            continue;
        }
        por_cwd.entry(normalizar_cwd(cwd)).or_default().push(i);
    }
    let mut marcar = Vec::new();
    if por_cwd.is_empty() {
        return marcar;
    }
    for orfa in sessoes {
        let Some(cwd) = &orfa.cwd else { continue };
        if orfa.origem_app {
            continue;
        }
        let Some(turno) = orfa.ultimo_turno_em else { continue };
        if agora_ms - turno > LIMIAR_TRANSCRIPT_PARADO_MS {
            continue;
        }
        let Some(candidatas) = por_cwd.get(&normalizar_cwd(cwd)) else { continue };
        for &i in candidatas {
            if let Some(sp) = sessoes[i].spawned_at
                && turno <= sp
            {
                continue;
            }
            marcar.push(i);
        }
    }
    marcar
}

/// Aplica `indices_ressalva_clear`, como o TS faz no próprio array.
pub fn anotar_ressalva_clear(sessoes: &mut [VistaRessalva], ressalvas: &mut [Option<&'static str>], identidade: &HashMap<String, Option<Identidade>>, agora_ms: f64) {
    for i in indices_ressalva_clear(sessoes, identidade, agora_ms) {
        ressalvas[i] = Some(RESSALVA_POSSIVEL_CLEAR);
        sessoes[i].estado = Estado::Aberta;
    }
}
