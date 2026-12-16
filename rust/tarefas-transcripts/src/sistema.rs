//! As peças de `listarSessoes` que tocam o sistema: pastas e sidecars (aprovação e PID), o
//! `process.kill(pid, 0)` do pré-filtro, o `Get-CimInstance` da identidade, o uptime e o
//! workspace pelo cwd. Cada uma conferida contra o TS em `rust/f3/conferir-transcripts.mjs`.
//!
//! Caminhos: o Node passa tudo por `path.join`, que normaliza (`/` vira `\`, `.` e `..` somem,
//! separador repetido vira um). Aqui as partes são unidas com `\` e o Win32 faz a mesma
//! normalização ao abrir o arquivo; o arquivo lido é o mesmo. O caminho nunca vai para a saída.

use crate::classificacao::{self, Identidade, ProcessoWin32, SidecarAprovacao};
use crate::json::{self, Jv, Utf16};
use crate::{js_trim, mtime_ms};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `process.env.X && process.env.X !== ""`: só o valor não vazio.
fn env_nao_vazio(nome: &str) -> Option<String> {
    std::env::var(nome).ok().filter(|v| !v.is_empty())
}

/// `os.homedir()`: o libuv usa `USERPROFILE` se a variável existir, mesmo vazia; senão o perfil.
pub fn homedir() -> String {
    match std::env::var("USERPROFILE") {
        Ok(v) => v,
        #[allow(deprecated)]
        Err(_) => std::env::home_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// `TAREFAS_CLAUDE_PROJECTS_DIR ?? path.join(homedir(), ".claude", "projects")`: vazio vale
/// (é `??`, não `||`).
pub fn raiz_transcripts() -> String {
    std::env::var("TAREFAS_CLAUDE_PROJECTS_DIR").unwrap_or_else(|_| format!("{}\\.claude\\projects", homedir()))
}

/// `diretorioSidecarsAprovacao()`.
pub fn diretorio_sidecars_aprovacao() -> String {
    if let Some(d) = env_nao_vazio("TAREFAS_SIDECAR_APROVACAO_DIR") {
        return d;
    }
    let base = env_nao_vazio("CLAUDE_CONFIG_DIR").unwrap_or_else(|| format!("{}\\.claude", homedir()));
    format!("{base}\\hooks\\estado\\aguardando-aprovacao")
}

/// `/^[A-Za-z0-9-]{8,64}$/`.
fn id_sidecar_valido(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// `readFile(caminho, "utf-8")` sem o BOM inicial que o TS tira com `replace(/^\uFEFF/, "")`.
fn ler_texto_sem_bom(caminho: &str) -> std::io::Result<String> {
    let bytes = fs::read(caminho)?;
    let texto = String::from_utf8_lossy(&bytes).into_owned();
    Ok(texto.strip_prefix('\u{FEFF}').map(str::to_owned).unwrap_or(texto))
}

/// Sidecar de aprovação lido, com o `transcript_path` que o hook registrou.
#[derive(Clone, Debug)]
pub struct SidecarLido {
    pub sidecar: SidecarAprovacao,
    pub transcript_path: Option<Utf16>,
}

/// Campo texto não vazio de um objeto; qualquer outro tipo (ou raiz que não é objeto) é `None`.
fn texto_nao_vazio(v: &Jv, chave: &str) -> Option<Utf16> {
    v.get(chave).and_then(Jv::str).filter(|s| !s.is_empty()).cloned()
}

/// `lerSidecarAprovacaoBestEffort(id, diretorio)`: ausente, ilegível ou JSON inválido = `None`.
pub fn ler_sidecar_aprovacao(id: &str, diretorio: &str) -> Option<SidecarLido> {
    if !id_sidecar_valido(id) {
        return None;
    }
    let caminho = format!("{diretorio}\\{id}.json");
    let texto = ler_texto_sem_bom(&caminho).ok()?;
    let mtime = mtime_ms(&fs::metadata(&caminho).ok()?)?;
    let bruto = json::parse(&texto)?;
    let at_ms = bruto.get("at").and_then(Jv::str).map(|s| crate::datas::parse(s)).unwrap_or(f64::NAN);
    Some(SidecarLido {
        sidecar: SidecarAprovacao {
            desde_ms: if at_ms.is_nan() { mtime } else { at_ms },
            mtime_ms: mtime,
            mensagem: texto_nao_vazio(&bruto, "message"),
        },
        transcript_path: texto_nao_vazio(&bruto, "transcript_path"),
    })
}

/// Caminho UTF-16 para o sistema, surrogate solitário incluído (o Node o trocaria por U+FFFD).
fn caminho16(p: &[u16]) -> std::path::PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(p).into()
    }
    #[cfg(not(windows))]
    {
        String::from_utf16_lossy(p).into()
    }
}

/// `mtimeTranscriptDoSidecar(sidecar)`.
pub fn mtime_transcript_do_sidecar(lido: Option<&SidecarLido>) -> Option<f64> {
    let p = lido?.transcript_path.as_ref()?;
    mtime_ms(&fs::metadata(caminho16(p)).ok()?)
}

// ------------------------------------------------------------------ sidecar de PID

/// `os.tmpdir()` no Windows: `TEMP || TMP || (SystemRoot || windir) + "\temp"`, sem a barra
/// final (salvo `X:\`).
pub fn tmpdir() -> String {
    let p = env_nao_vazio("TEMP").or_else(|| env_nao_vazio("TMP")).unwrap_or_else(|| {
        let base = env_nao_vazio("SystemRoot").or_else(|| env_nao_vazio("windir"));
        format!("{}\\temp", base.unwrap_or_else(|| "undefined".into()))
    });
    if p.encode_utf16().count() > 1 && p.ends_with('\\') && !p.ends_with(":\\") {
        p[..p.len() - 1].to_owned()
    } else {
        p
    }
}

/// `caminhoSidecarPid(id)`.
pub fn caminho_sidecar_pid(id: &str) -> String {
    // `path.join` não dobra a barra quando o tmpdir é a raiz (`C:\`). O resto da normalização
    // do `path.join` (`.`, `..`, `/`) não é imitado: o Win32 normaliza ao abrir o arquivo.
    let t = tmpdir();
    let sep = if t.ends_with('\\') || t.ends_with('/') { "" } else { "\\" };
    format!("{t}{sep}tarefas-sessao-{id}.pid")
}

/// `parsearPidDoSidecar`: só dígitos (fora o espaço das pontas), inteiro seguro e positivo.
pub fn parsear_pid(conteudo: &str) -> Option<f64> {
    let t = js_trim(conteudo);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pid: f64 = t.parse().ok()?;
    (pid <= 9_007_199_254_740_991.0 && pid > 0.0).then_some(pid)
}

/// `lerPidDoSidecarBestEffort(id)`: qualquer falha é `None`.
pub fn ler_pid_do_sidecar(id: &str) -> Option<f64> {
    let bytes = fs::read(caminho_sidecar_pid(id)).ok()?;
    parsear_pid(&String::from_utf8_lossy(&bytes))
}

/// `Math.round(x)` do JS: meio sobe (para +infinito).
fn math_round(x: f64) -> f64 {
    let f = x.floor();
    if x - f >= 0.5 { f + 1.0 } else { f }
}

/// `calcularBootAtArredondado(agoraMs, uptimeSegundos)`, já com o `TimeClip` do `new Date`.
pub fn calcular_boot_at_arredondado(agora_ms: f64, uptime_s: f64) -> f64 {
    crate::datas::time_clip(math_round((agora_ms - uptime_s * 1000.0) / 60_000.0) * 60_000.0)
}

/// `os.uptime()`: segundos desde o boot.
pub fn uptime_s() -> f64 {
    #[cfg(windows)]
    {
        // SAFETY: sem argumentos nem estado.
        (unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }) as f64 / 1000.0
    }
    #[cfg(not(windows))]
    {
        0.0
    }
}

// ------------------------------------------------------------------ pré-filtro e identidade

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreFiltro {
    Vivo,
    Negada,
    Erro,
}

impl PreFiltro {
    pub fn como_texto(self) -> &'static str {
        match self {
            PreFiltro::Vivo => "vivo",
            PreFiltro::Negada => "negada",
            PreFiltro::Erro => "erro",
        }
    }
}

/// `avaliarPreFiltroPid(pid)`: `process.kill(pid, 0)` do Node, que no Windows é o `uv_kill` do
/// libuv. PID fora do int32 (ou fracionário) lança `ERR_INVALID_ARG_TYPE`: "erro". ESRCH
/// (`ERROR_INVALID_PARAMETER`, processo já saído) é "negada"; EPERM (acesso negado) é "vivo".
pub fn avaliar_pre_filtro_pid(pid: f64) -> PreFiltro {
    if pid.fract() != 0.0 || !(-2_147_483_648.0..=2_147_483_647.0).contains(&pid) {
        return PreFiltro::Erro;
    }
    kill0(pid as i32)
}

#[cfg(windows)]
fn kill0(pid: i32) -> PreFiltro {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, ERROR_PRIVILEGE_NOT_HELD, GetLastError, STILL_ACTIVE,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
        WaitForSingleObject,
    };
    let traduzir = |e: u32| {
        if e == ERROR_ACCESS_DENIED || e == ERROR_PRIVILEGE_NOT_HELD { PreFiltro::Vivo } else { PreFiltro::Erro }
    };
    // SAFETY: chamadas Win32 com handle conferido e fechado; nenhum ponteiro guardado.
    unsafe {
        let proprio = pid == 0;
        let h = if proprio {
            GetCurrentProcess()
        } else {
            OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid as u32)
        };
        if h.is_null() {
            let e = GetLastError();
            return if e == ERROR_INVALID_PARAMETER { PreFiltro::Negada } else { traduzir(e) };
        }
        let mut status: u32 = 0;
        let r = if GetExitCodeProcess(h, &mut status) == 0 {
            traduzir(GetLastError())
        } else if status != STILL_ACTIVE as u32 || WaitForSingleObject(h, 0) == WAIT_OBJECT_0 {
            PreFiltro::Negada
        } else {
            PreFiltro::Vivo
        };
        if !proprio {
            CloseHandle(h);
        }
        r
    }
}

#[cfg(not(windows))]
fn kill0(_pid: i32) -> PreFiltro {
    PreFiltro::Erro
}

/// `CandidatoIdentidade`.
#[derive(Clone, Debug)]
pub struct CandidatoIdentidade {
    pub claude_session_id: String,
    pub pid: f64,
    pub spawned_at_ms: f64,
}

/// O `execFile` do Node: erro na partida, saída diferente de zero, mais de 5 s (o Node mata) ou
/// stdout acima de 1 MiB (`maxBuffer`) é falha. Devolve o stdout.
fn executar_powershell(comando: &str) -> Option<String> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoLogo", "-NoProfile", "-Command", comando])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: sem janela piscando no servidor
    }
    let mut filho = cmd.spawn().ok()?;
    let mut stdout = filho.stdout.take()?;
    let leitor = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = stdout.read_to_end(&mut v);
        v
    });
    let limite = Instant::now() + Duration::from_millis(5000);
    let status = loop {
        match filho.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < limite => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = filho.kill();
                let _ = filho.wait();
                break None;
            }
        }
    };
    let bytes = leitor.join().ok()?;
    if !status?.success() || bytes.len() > 1024 * 1024 {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Itens da resposta do `ConvertTo-Json`: array, ou um objeto solto (um processo só).
fn processos_da_saida(saida: &str) -> Option<HashMap<u64, ProcessoWin32>> {
    let texto = js_trim(saida);
    let valor: serde_json::Value = if texto.is_empty() { serde_json::Value::Array(vec![]) } else { serde_json::from_str(texto).ok()? };
    let itens = match valor {
        serde_json::Value::Array(v) => v,
        outro => vec![outro],
    };
    let mut por_pid = HashMap::new();
    for item in itens {
        let Some(pid) = item.get("ProcessId").and_then(serde_json::Value::as_f64) else { continue };
        let texto16 = |chave: &str| item.get(chave).and_then(serde_json::Value::as_str).map(json::utf16);
        por_pid.insert(chave_pid(pid), ProcessoWin32 { name: texto16("Name"), creation_date: texto16("CreationDate") });
    }
    Some(por_pid)
}

/// Chave de `Map<number>` (SameValueZero: `-0` é `0`).
fn chave_pid(pid: f64) -> u64 {
    if pid == 0.0 { 0f64.to_bits() } else { pid.to_bits() }
}

/// `confirmarIdentidadeProcessos(candidatos)`: um `Get-CimInstance` para todos os vivos.
/// Falha da ferramenta marca todos os vivos como "erro", nunca "negada".
pub fn confirmar_identidade_processos(candidatos: &[CandidatoIdentidade]) -> HashMap<String, Identidade> {
    let mut resultado = HashMap::new();
    let mut vivos = Vec::new();
    for c in candidatos {
        match avaliar_pre_filtro_pid(c.pid) {
            PreFiltro::Vivo => vivos.push(c),
            PreFiltro::Negada => {
                resultado.insert(c.claude_session_id.clone(), Identidade::Negada);
            }
            PreFiltro::Erro => {
                resultado.insert(c.claude_session_id.clone(), Identidade::Erro);
            }
        }
    }
    if vivos.is_empty() {
        return resultado;
    }
    let filtro = vivos.iter().map(|c| format!("ProcessId = {}", c.pid as i64)).collect::<Vec<_>>().join(" OR ");
    let comando = format!(
        "Get-CimInstance Win32_Process -Filter \"{filtro}\" | Select-Object ProcessId, Name, @{{n='CreationDate';e={{$_.CreationDate.ToUniversalTime().ToString('o')}}}} | ConvertTo-Json -Compress"
    );
    let Some(por_pid) = executar_powershell(&comando).and_then(|s| processos_da_saida(&s)) else {
        for c in vivos {
            resultado.insert(c.claude_session_id.clone(), Identidade::Erro);
        }
        return resultado;
    };
    for c in vivos {
        let v = classificacao::avaliar_identidade_processo(
            por_pid.get(&chave_pid(c.pid)),
            c.spawned_at_ms,
            classificacao::TOLERANCIA_IDENTIDADE_MS,
        );
        resultado.insert(c.claude_session_id.clone(), v);
    }
    resultado
}

// ------------------------------------------------------------------ workspace

/// `WORKSPACES_CONFIG` de `lib/config.ts`, na mesma ordem (a 1ª que casa vence).
pub const WORKSPACES: [&str; 6] = ["financas", "atelier", "musica", "produtos", "comercial", "pessoal"];

pub const FORA_DOS_WORKSPACES: &str = "fora dos workspaces";

/// `WORKSPACE_ROOT = process.env.TAREFAS_WORKSPACE_ROOT ?? null`, lido uma vez (é constante de
/// módulo no TS).
pub fn workspace_root() -> Option<&'static str> {
    static RAIZ: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    RAIZ.get_or_init(|| std::env::var("TAREFAS_WORKSPACE_ROOT").ok()).as_deref()
}

/// `resolveWorkspaceFromCwd(cwd)` com a raiz dada. Raiz vazia ou ausente desliga a inferência.
pub fn resolve_workspace_from_cwd(cwd: &[u16], raiz: Option<&str>) -> Option<&'static str> {
    let raiz = raiz.filter(|r| !r.is_empty())?;
    let normalizado = classificacao::normalizar_cwd(cwd);
    let mut raiz_norm = classificacao::normalizar_cwd(&json::utf16(raiz));
    if raiz_norm.last() != Some(&u16::from(b'\\')) {
        raiz_norm.push(u16::from(b'\\'));
    }
    for ws in WORKSPACES {
        if ws == "pessoal" {
            continue;
        }
        let mut caminho = raiz_norm.clone();
        caminho.extend(ws.encode_utf16());
        if normalizado.starts_with(&caminho) {
            match normalizado.get(caminho.len()) {
                None => return Some(ws),
                Some(&c) if c == u16::from(b'\\') => return Some(ws),
                _ => {}
            }
        }
    }
    None
}

/// `resolverWorkspace(cwd, worklogWorkspace)`.
pub fn resolver_workspace(cwd: Option<&[u16]>, worklog_workspace: Option<&str>, raiz: Option<&str>) -> Utf16 {
    if let Some(w) = worklog_workspace.filter(|w| !w.is_empty()) {
        return json::utf16(w);
    }
    if let Some(ws) = cwd.and_then(|c| resolve_workspace_from_cwd(c, raiz)) {
        return json::utf16(ws);
    }
    json::utf16(FORA_DOS_WORKSPACES)
}
