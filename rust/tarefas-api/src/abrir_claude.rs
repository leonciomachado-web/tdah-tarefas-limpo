//! `app/api/abrir-claude/route.ts`: `POST`, abre uma sessão nova do Claude Code numa janela
//! própria, na pasta da tarefa, ou traz para a frente a janela de uma sessão já aberta dela.
//!
//! Na ordem da rota:
//! 1. JSON (400 fixo, também para corpo `null`), `taskId` string não vazia (400), `findUnique`
//!    de `sourcePath`, `title` e `description` (400 sem tarefa; 400 sem `sourcePath` pelo `trim`).
//! 2. `win32.resolve` no cwd do Node (`ROOT`); fora de `E:\work` (sem distinguir maiúsculas) 400;
//!    `existsSync` 400; `existsSync(CLAUDE_EXE_PATH)` 500. O `CLAUDE_EXE_PATH` é o
//!    `TAREFAS_CLAUDE_EXE` do `process.env` do Node, que o Next completa com o `.env` de `ROOT`
//!    ao subir (`env_next`); sem ele, o texto fixo do `lib/config.ts`.
//! 3. Guarda de origem (403).
//! 4. Foco: para cada sessão aberta da tarefa (da mais nova à mais velha), o PID do sidecar
//!    (`%TEMP%\tarefas-sessao-<id>.pid`) e um `.ps1` de foco rodado escondido, com 5 s de prazo.
//!    Saída 0 = focou: 200 `{ ok: true }` e mais nada.
//! 5. Pasta (o próprio caminho ou o `dirname`), timer, UUID, limpeza dos órfãos do `%TEMP%`,
//!    handoff mais recente, `.ps1` da sessão (500 se não grava), registro da `SessaoClaude` e
//!    `cmd.exe /c start "<título>" powershell.exe ... -File <ps1>`. Erro: encerra a sessão e 500
//!    com a mensagem do Node; sucesso: 200 e, em segundo plano, o PID do sidecar vai para a
//!    sessão (tentativas em 1, 3 e 8 s).
//!
//! Processos: o `execFile` do Node acha o programa como o libuv (`ROOT`, depois o `PATH`, cada
//! pasta com o nome, `.com` e `.exe`) e monta a linha de comando com o `quote_cmd_arg` do libuv.
//! Aqui também; o Rust só põe o caminho inteiro como argv0.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;
use serde_json::Value;
use tarefas_dados::sessoes::{self, SessaoNova};
use tarefas_dados::tempo::Ms;
use tarefas_dados::texto::js_trim;
use tarefas_dados::{SqlitePool, tasks, timeentries};

use crate::abrir_pasta::raiz;
use crate::caminho_win32::{self, Ambiente};
use crate::escrita::{erro400, ler_json, origem_autorizada};
use crate::{env_next, erro500_vazio, json};

const CLAUDE_EXE_PADRAO: &str = "C:\\path\\to\\claude.exe";
const PROMPT_RETOMAR: &str = "Retome o trabalho deste diretorio a partir do handoff mais recente (HANDOFF*.md, _HANDOFF.md ou similar) que encontrar aqui.";
const SUFIXO_METODO_CLAUDE_MD: &str = "Antes de agir, carregue e siga a instrucao de metodo do CLAUDE.md deste workspace.";
const BOM_UTF8: char = '\u{FEFF}';
const UM_DIA_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
const ATRASOS_SIDECAR_MS: [u64; 3] = [1000, 2000, 5000];
const PRAZO_FOCO: Duration = Duration::from_millis(5000);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize)]
struct Ok {
    ok: bool,
}

#[derive(Serialize)]
struct Erro<'a> {
    error: &'a str,
}

fn erro(status: StatusCode, msg: &str) -> Response {
    json(status, &Erro { error: msg })
}

fn ambiente() -> Ambiente {
    Ambiente { cwd: raiz().to_string_lossy().into_owned(), ..Ambiente::do_processo() }
}

fn agora_ms() -> i64 {
    Ms::agora().0
}

// ---------------------------------------------------------------------------------------------
// Peças puras (`lib/ps1Sessao.ts`, `lib/sessaoClaude.ts`, `lib/limpezaOrfaos.ts` e a rota).

/// `os.tmpdir()` do Node 24 no Windows: `TEMP`, `TMP` ou `%SystemRoot%\temp` (o primeiro não
/// vazio; sem `SystemRoot` nem `windir`, o texto "undefined"), sem a `\` do fim (salvo `X:\`).
pub fn tmpdir_de(var: &dyn Fn(&str) -> Option<String>) -> String {
    let nao_vazio = |k: &str| var(k).filter(|v| !v.is_empty());
    let mut p = nao_vazio("TEMP").or_else(|| nao_vazio("TMP")).unwrap_or_else(|| {
        // `SystemRoot || windir`: o `windir` como está (vazio inclusive); ausente = "undefined".
        let base = nao_vazio("SystemRoot").or_else(|| var("windir")).unwrap_or_else(|| "undefined".into());
        format!("{base}\\temp")
    });
    if p.encode_utf16().count() > 1 && p.ends_with('\\') && !p.ends_with(":\\") {
        p.pop();
    }
    p
}

fn tmpdir() -> String {
    tmpdir_de(&|k| std::env::var_os(k).map(|v| v.to_string_lossy().into_owned()))
}

/// O `\s` do JS (também o conjunto do `trim`).
fn espaco_js(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{B}' | '\u{C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}')
}

/// `tituloJanelaSeguro`: tira `"%^&|<>`, troca CR/LF/TAB por espaço, junta espaços, `trim`,
/// `slice(0, 60)` em unidades UTF-16. Surrogate cortado: o `writeFile` grava U+FFFD no `.ps1`,
/// mas o Prisma recusa o texto e a sessão não é registrada (`titulo_janela`, 2º valor).
#[cfg(test)]
pub fn titulo_janela_seguro(titulo: &str) -> String {
    titulo_janela(titulo).0
}

/// O título e se o corte deixou um surrogate solto.
fn titulo_janela(titulo: &str) -> (String, bool) {
    let mut s = String::new();
    let mut em_espaco = false;
    for c in titulo.chars().filter(|c| !"\"%^&|<>".contains(*c)) {
        let c = if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c };
        if espaco_js(c) {
            if !em_espaco {
                s.push(' ');
            }
            em_espaco = true;
        } else {
            s.push(c);
            em_espaco = false;
        }
    }
    let unidades: Vec<u16> = js_trim(&s).encode_utf16().take(60).collect();
    let solto = String::from_utf16(&unidades).is_err();
    let limpo = String::from_utf16_lossy(&unidades);
    let t = if limpo.is_empty() { "Claude - retomar".to_string() } else { format!("Claude - {limpo}") };
    (t, solto)
}

/// `escaparAspaSimples`.
pub fn escapar_aspa_simples(v: &str) -> String {
    let mut r = String::with_capacity(v.len());
    for c in v.chars() {
        r.push(c);
        // O PowerShell trata U+2018 a U+201B como aspa simples.
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            r.push(c);
        }
    }
    r
}

/// `escaparParaArgumentoNativo`: `/(\\*)("|$)/g`: cada sequência de `\` seguida de `"` ou do fim
/// do texto dobra, e a `"` vira `\"`.
pub fn escapar_para_argumento_nativo(v: &str) -> String {
    let c: Vec<char> = v.chars().collect();
    let mut s = String::new();
    let mut i = 0;
    while i < c.len() {
        let mut k = i;
        while k < c.len() && c[k] == '\\' {
            k += 1;
        }
        if k == c.len() || c[k] == '"' {
            for _ in i..k {
                s.push_str("\\\\");
            }
            if k < c.len() {
                s.push_str("\\\"");
                k += 1;
            }
            i = k;
        } else {
            s.push(c[i]);
            i += 1;
        }
    }
    s
}

fn nativo_ps(v: &str) -> String {
    escapar_aspa_simples(&escapar_para_argumento_nativo(v))
}

/// `caminhoSidecarPid`.
pub fn caminho_sidecar(tmp: &str, claude_session_id: &str) -> String {
    caminho_win32::join(tmp, &format!("tarefas-sessao-{claude_session_id}.pid"))
}

pub struct ParamsPs1<'a> {
    pub pasta_alvo: &'a str,
    pub claude_session_id: &'a str,
    pub prompt_retomar: &'a str,
    pub titulo_janela: &'a str,
}

/// `montarConteudoPs1`.
pub fn conteudo_ps1(p: &ParamsPs1, exe: &str, tmp: &str) -> String {
    let sidecar = escapar_aspa_simples(&caminho_sidecar(tmp, p.claude_session_id));
    let mut s = String::new();
    s.push(BOM_UTF8);
    s.push_str("$ErrorActionPreference = 'Stop'\r\n");
    s.push_str(&format!("$Host.UI.RawUI.WindowTitle = '{}'\r\n", escapar_aspa_simples(p.titulo_janela)));
    s.push_str(&format!("Set-Location -LiteralPath '{}'\r\n", escapar_aspa_simples(p.pasta_alvo)));
    s.push_str(&format!("$sidecar = '{sidecar}'\r\n"));
    s.push_str("try { Set-Content -LiteralPath $sidecar -Value $PID -Encoding ascii } catch { $Error.Clear() }\r\n");
    s.push_str("try {\r\n");
    s.push_str(&format!(
        "  & '{}' '--remote-control' '{}' '--session-id' '{}' '{}'\r\n",
        nativo_ps(exe),
        nativo_ps(p.titulo_janela),
        nativo_ps(p.claude_session_id),
        nativo_ps(p.prompt_retomar)
    ));
    s.push_str("} finally {\r\n");
    s.push_str("  Remove-Item -LiteralPath $sidecar -Force -ErrorAction SilentlyContinue\r\n");
    s.push_str("  Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n");
    s.push_str("}\r\n");
    s
}

/// `montarConteudoFocoPs1` (o PID já vem do `parsear_pid`: inteiro seguro e positivo).
pub fn conteudo_foco_ps1(pid: u64) -> String {
    let linhas = [
        "$ErrorActionPreference = 'Stop'".to_string(),
        "$codigo = 1".into(),
        "try {".into(),
        format!("  $proc = Get-Process -Id {pid} -ErrorAction SilentlyContinue"),
        "  if ($proc) {".into(),
        "    $hwnd = $proc.MainWindowHandle".into(),
        "    if ($hwnd -ne [IntPtr]::Zero) {".into(),
        "      Add-Type -Name Win32Foco -Namespace Tarefas -MemberDefinition '".into(),
        "        [DllImport(\"user32.dll\")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);".into(),
        "        [DllImport(\"user32.dll\")] public static extern bool SetForegroundWindow(IntPtr hWnd);".into(),
        "        [DllImport(\"user32.dll\")] public static extern IntPtr GetForegroundWindow();".into(),
        "        [DllImport(\"user32.dll\")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);".into(),
        "        [DllImport(\"user32.dll\")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);".into(),
        "        [DllImport(\"kernel32.dll\")] public static extern uint GetCurrentThreadId();".into(),
        "        [DllImport(\"user32.dll\")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);".into(),
        "      '".into(),
        "      [Tarefas.Win32Foco]::ShowWindowAsync($hwnd, 9) | Out-Null".into(),
        "      $fgAtual = [Tarefas.Win32Foco]::GetForegroundWindow()".into(),
        "      $threadAtualId = [Tarefas.Win32Foco]::GetCurrentThreadId()".into(),
        "      $threadFgId = 0".into(),
        "      $anexou = $false".into(),
        "      if ($fgAtual -ne [IntPtr]::Zero) {".into(),
        "        $dummy = 0".into(),
        "        $threadFgId = [Tarefas.Win32Foco]::GetWindowThreadProcessId($fgAtual, [ref]$dummy)".into(),
        "        if ($threadFgId -ne 0 -and $threadFgId -ne $threadAtualId) {".into(),
        "          $anexou = [Tarefas.Win32Foco]::AttachThreadInput($threadAtualId, $threadFgId, $true)".into(),
        "        }".into(),
        "      }".into(),
        "      try {".into(),
        "        for ($i = 0; $i -lt 5 -and $codigo -ne 0; $i++) {".into(),
        "          [Tarefas.Win32Foco]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)".into(),
        "          [Tarefas.Win32Foco]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)".into(),
        "          [Tarefas.Win32Foco]::SetForegroundWindow($hwnd) | Out-Null".into(),
        "          Start-Sleep -Milliseconds 120".into(),
        "          if ([Tarefas.Win32Foco]::GetForegroundWindow() -eq $hwnd) { $codigo = 0 }".into(),
        "        }".into(),
        "      } finally {".into(),
        "        if ($anexou) {".into(),
        "          [Tarefas.Win32Foco]::AttachThreadInput($threadAtualId, $threadFgId, $false) | Out-Null".into(),
        "        }".into(),
        "      }".into(),
        "    }".into(),
        "  }".into(),
        "} catch {".into(),
        "  $Error.Clear()".into(),
        "}".into(),
        "Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue".into(),
        "exit $codigo".into(),
    ];
    linhas.iter().map(|l| format!("{l}\r\n")).collect()
}

/// `focoTarefa`.
pub fn foco_tarefa(titulo: &str, descricao: Option<&str>) -> String {
    let t = js_trim(titulo);
    match descricao.map(js_trim).filter(|d| !d.is_empty()) {
        Some(d) => format!("Voce esta retomando especificamente a tarefa \"{t}\". Descricao: {d}."),
        None => format!("Voce esta retomando especificamente a tarefa \"{t}\"."),
    }
}

/// `parsearPidDoSidecar`: `trim`, só dígitos, `Number` inteiro seguro e maior que zero.
pub fn parsear_pid(conteudo: &str) -> Option<u64> {
    let t = js_trim(conteudo);
    if t.is_empty() || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let sem_zeros = t.trim_start_matches('0');
    if sem_zeros.len() > 16 {
        return None;
    }
    let n: u64 = if sem_zeros.is_empty() { 0 } else { sem_zeros.parse().ok()? };
    (n > 0 && n < (1u64 << 53)).then_some(n)
}

/// `calcularBootAtArredondado`.
pub fn boot_at_arredondado(agora_ms: i64, uptime_s: f64) -> i64 {
    let boot = agora_ms as f64 - uptime_s * 1000.0;
    // `Math.round`: meio para cima (+∞), não "para longe do zero" como o `f64::round`.
    ((boot / 60_000.0 + 0.5).floor() * 60_000.0) as i64
}

/// `ehNomeDeArquivoOrfao`.
pub fn eh_orfao(nome: &str) -> bool {
    (nome.starts_with("tarefas-retomar-") && (nome.ends_with(".ps1") || nome.ends_with(".cmd")))
        || (nome.starts_with("tarefas-foco-") && nome.ends_with(".ps1"))
        || (nome.starts_with("tarefas-sessao-") && nome.ends_with(".pid"))
}

/// `dentroDoWorkspace`.
fn dentro_do_workspace(caminho: &str, raiz_workspace: &str) -> bool {
    let alvo = caminho.to_lowercase();
    let raiz = raiz_workspace.to_lowercase();
    let raiz = raiz.trim_end_matches('\\');
    alvo == raiz || alvo.starts_with(&format!("{raiz}\\"))
}

#[cfg(test)]
mod testes_raiz {
    use super::dentro_do_workspace;

    #[test]
    fn so_aceita_dentro_da_raiz() {
        assert!(dentro_do_workspace("D:\\Base", "d:\\base"));
        assert!(dentro_do_workspace("D:\\base\\a", "D:\\base\\"));
        assert!(dentro_do_workspace("D:\\a", "D:\\"));
        assert!(!dentro_do_workspace("D:\\base-outra", "D:\\base"));
        assert!(!dentro_do_workspace("D:\\", "D:\\base"));
    }
}

/// `quote_cmd_arg` do libuv (`src/win/process.c`).
pub fn aspas_libuv(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".into();
    }
    if !arg.contains([' ', '\t', '"']) {
        return arg.into();
    }
    if !arg.contains(['"', '\\']) {
        return format!("\"{arg}\"");
    }
    let mut ao_contrario: Vec<char> = Vec::new();
    let mut aspa_viu = true;
    for c in arg.chars().rev() {
        ao_contrario.push(c);
        if aspa_viu && c == '\\' {
            ao_contrario.push('\\');
        } else if c == '"' {
            aspa_viu = true;
            ao_contrario.push('\\');
        } else {
            aspa_viu = false;
        }
    }
    let meio: String = ao_contrario.into_iter().rev().collect();
    format!("\"{meio}\"")
}

/// A linha de argumentos (sem o argv0) que o libuv monta.
pub fn linha_libuv(args: &[&str]) -> String {
    args.iter().map(|a| aspas_libuv(a)).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------
// Sistema de arquivos e processos.

/// O caminho que o `fs` do Node entrega ao libuv (com `\\?\`): sem a normalização do Win32.
fn ns(caminho: &str) -> String {
    caminho_win32::para_namespace(caminho, &ambiente())
}

/// Mensagem do `writeFile` do Node que falhou: `<código>: <descrição>, open '<caminho>'`.
fn mensagem_open(e: &std::io::Error, caminho: &str) -> String {
    let (codigo, desc) = match e.raw_os_error() {
        Some(2 | 3 | 123 | 161) => ("ENOENT", "no such file or directory"),
        Some(5) if caminho_win32::eh_diretorio_em(caminho, &ambiente()) == Some(true) => {
            ("EISDIR", "illegal operation on a directory")
        }
        Some(5 | 19) => ("EPERM", "operation not permitted"),
        Some(32 | 33) => ("EBUSY", "resource busy or locked"),
        Some(206) => ("ENAMETOOLONG", "name too long"),
        Some(267) => ("ENOTDIR", "not a directory"),
        Some(112) => ("ENOSPC", "no space left on device"),
        Some(80 | 183) => ("EEXIST", "file already exists"),
        _ => ("UNKNOWN", "unknown error"),
    };
    format!("{codigo}: {desc}, open '{caminho}'")
}

fn gravar(caminho: &str, conteudo: &str) -> Result<(), String> {
    if caminho.is_empty() {
        return Err("ENOENT: no such file or directory, open ''".into());
    }
    std::fs::write(Path::new(&ns(caminho)), conteudo.as_bytes()).map_err(|e| mensagem_open(&e, caminho))
}

/// `readFile(caminho, "utf-8")`.
fn ler_texto(caminho: &str) -> Option<String> {
    std::fs::read(Path::new(&ns(caminho))).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// `statSync(caminho).mtimeMs`.
fn mtime_ms(caminho: &str) -> Option<f64> {
    let m = std::fs::metadata(Path::new(&ns(caminho))).ok()?;
    let d = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(d.as_secs() as f64 * 1000.0 + f64::from(d.subsec_nanos()) / 1e6)
}

/// `readdirSync`: só os nomes, na ordem do sistema.
fn nomes_da_pasta(pasta: &str) -> Option<Vec<String>> {
    let ler = std::fs::read_dir(Path::new(&ns(pasta))).ok()?;
    Some(ler.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
}

/// `encontrarHandoffMaisRecente`.
fn handoff_mais_recente(pasta: &str) -> Option<String> {
    let mut candidatos: Vec<(String, f64)> = Vec::new();
    for nome in nomes_da_pasta(pasta)? {
        if nome.to_ascii_lowercase().contains("handoff") && nome.to_lowercase().ends_with(".md") {
            let m = mtime_ms(&caminho_win32::join(pasta, &nome))?;
            candidatos.push((nome, m));
        }
    }
    // `sort((a, b) => b.mtime - a.mtime)`: estável, empates na ordem do `readdir`.
    candidatos.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    candidatos.into_iter().next().map(|(n, _)| n)
}

/// `limparArquivosOrfaosBestEffort`.
fn limpar_orfaos(pasta: &str) {
    let Some(nomes) = nomes_da_pasta(pasta) else { return };
    for nome in nomes.iter().filter(|n| eh_orfao(n)) {
        let caminho = caminho_win32::join(pasta, nome);
        let Some(m) = mtime_ms(&caminho) else { continue };
        if agora_ms() as f64 - m > UM_DIA_MS {
            let _ = std::fs::remove_file(Path::new(&ns(&caminho)));
        }
    }
}

/// `search_path` do libuv: `ROOT` primeiro, depois cada pasta do `PATH` (aspas tiradas, vazias
/// puladas, relativas a partir de `ROOT`); em cada uma, o nome, `.com` e `.exe` (só arquivo).
fn achar_programa(nome: &str) -> Option<String> {
    let cwd = raiz().to_string_lossy().into_owned();
    // O libuv procura no PATH do ambiente que o filho vai receber (o `process.env` do Node).
    let path = env_next::valor("PATH", raiz()).unwrap_or_default();
    let mut pastas = vec![cwd.clone()];
    let mut resto = path.as_str();
    while !resto.is_empty() {
        let fim = match resto.chars().next() {
            Some(q @ ('"' | '\'')) => match resto[1..].find(q) {
                Some(i) => resto[1 + i..].find(';').map(|j| 1 + i + j),
                None => None,
            },
            _ => resto.find(';'),
        }
        .unwrap_or(resto.len());
        let mut pasta = &resto[..fim];
        resto = if fim < resto.len() { &resto[fim + 1..] } else { "" };
        if pasta.is_empty() {
            continue;
        }
        if pasta.starts_with(['"', '\'']) {
            pasta = &pasta[1..];
        }
        if pasta.ends_with(['"', '\'']) {
            pasta = &pasta[..pasta.len() - 1];
        }
        if pasta.is_empty() {
            continue;
        }
        pastas.push(caminho_win32::resolve(pasta, &ambiente()));
    }
    let tem_ext = Path::new(nome).extension().is_some_and(|e| !e.is_empty());
    for pasta in pastas {
        let base = caminho_win32::join(&pasta, nome);
        let mut tentativas = Vec::new();
        if tem_ext {
            tentativas.push(base.clone());
        }
        tentativas.push(format!("{base}.com"));
        tentativas.push(format!("{base}.exe"));
        for t in tentativas {
            if caminho_win32::eh_diretorio_em(&t, &ambiente()) == Some(false) {
                return Some(t);
            }
        }
    }
    None
}

fn comando(nome: &str, args: &[&str]) -> Result<Command, String> {
    let exe = achar_programa(nome).ok_or_else(|| format!("spawn {nome} ENOENT"))?;
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.raw_arg(linha_libuv(args));
    }
    #[cfg(not(windows))]
    c.args(args);
    c.current_dir(raiz());
    // O filho do `execFile` herda o `process.env` do Node: o deste processo mais o `.env` e as
    // variáveis do Next (`env_next::do_node`).
    c.env_clear().envs(env_next::do_node(raiz()).iter().map(|(k, v)| (k, v)));
    Ok(c)
}

/// `execFile("powershell.exe", [..., "-File", ps1], { timeout: 5000, windowsHide: true })`:
/// `true` só com saída 0 dentro do prazo.
fn rodar_foco(ps1: &str) -> bool {
    let args = ["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", ps1];
    let Ok(mut c) = comando("powershell.exe", &args) else { return false };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let Ok(mut filho) = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    let inicio = std::time::Instant::now();
    loop {
        match filho.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if inicio.elapsed() < PRAZO_FOCO => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = filho.kill();
                let _ = filho.wait();
                return false;
            }
        }
    }
}

/// `tentarFocarJanela`.
async fn tentar_focar(pid: u64) -> bool {
    tokio::task::spawn_blocking(move || {
        let ps1 = caminho_win32::join(&tmpdir(), &format!("tarefas-foco-{}.ps1", agora_ms()));
        if let Err(e) = gravar(&ps1, &conteudo_foco_ps1(pid)) {
            eprintln!("tentarFocarJanela: falha ao escrever .ps1 temporário pro PID {pid}: {e}");
            return false;
        }
        let ok = rodar_foco(&ps1);
        if !ok {
            eprintln!("tentarFocarJanela: falha ao focar janela do PID {pid}");
        }
        ok
    })
    .await
    .unwrap_or(false)
}

/// Só no Rust (24/12/2026): a extensão Claude in Chrome vive no Chrome de navegação. A janela do
/// app usa outro perfil (`ChromeAppTarefas`), sem a extensão, e não conta. `linhas`: a linha de
/// comando de cada `chrome.exe`, uma por linha.
fn chrome_de_navegacao_aberto(linhas: &str) -> bool {
    linhas
        .lines()
        .map(|l| l.trim().to_lowercase())
        .any(|l| !l.is_empty() && !l.contains("--type=") && !l.contains("--user-data-dir"))
}

/// Com o perfil: sem ele, o Chrome para na tela "Quem está usando o Chrome?", não minimiza e não
/// carrega a extensão (24/12/2026).
#[cfg(windows)]
const ABRIR_CHROME: &str = "/c start \"\" /min chrome.exe --profile-directory=Default";

/// Abre o Chrome de navegação, minimizado, se ele estiver fechado. Melhor esforço: falha só vai
/// ao log. Sem conseguir listar os processos, não abre nada.
#[cfg(windows)]
fn garantir_chrome() {
    use std::os::windows::process::CommandExt;
    let consulta = "$ErrorActionPreference='Stop'; Get-CimInstance Win32_Process -Filter \"Name='chrome.exe'\" | ForEach-Object { $_.CommandLine }";
    let saida = Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", consulta])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    let linhas = match saida {
        Ok(s) if s.status.success() => String::from_utf8_lossy(&s.stdout).into_owned(),
        Ok(s) => return eprintln!("garantirChrome: falha ao listar processos: {}", String::from_utf8_lossy(&s.stderr)),
        Err(e) => return eprintln!("garantirChrome: falha ao listar processos: {e}"),
    };
    if chrome_de_navegacao_aberto(&linhas) {
        return;
    }
    let r = Command::new("cmd.exe")
        .raw_arg(ABRIR_CHROME)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    match r {
        Ok(s) if s.success() => {}
        r => eprintln!("garantirChrome: falha ao abrir o Chrome: {r:?}"),
    }
}

#[cfg(not(windows))]
fn garantir_chrome() {}

/// `execFile("cmd.exe", ["/c", "start", título, "powershell.exe", ..., "-File", ps1])`: espera o
/// `cmd` sair. Erro = a mensagem do Node (`Command failed: <arquivo e args>\n<stderr>`).
fn abrir_janela(titulo: &str, ps1: &str) -> Result<(), String> {
    let args = ["/c", "start", titulo, "powershell.exe", "-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", ps1];
    let mut c = comando("cmd.exe", &args)?;
    // Nada de pipe: a janela herda o handle, e o `output()` só voltaria quando o Claude fechasse.
    // O `stderr` vai a um arquivo, que não prende a espera e guarda a mensagem de erro.
    let erros = format!("{ps1}.err");
    let stderr = std::fs::File::create(&erros).map_or_else(|_| Stdio::null(), Stdio::from);
    let status = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(stderr).status();
    let texto = std::fs::read(&erros).unwrap_or_default();
    let _ = std::fs::remove_file(&erros);
    let status = status
        .map_err(|e| format!("spawn cmd.exe {}", e.raw_os_error().map_or("UNKNOWN".into(), |n| format!("errno {n}"))))?;
    if status.success() {
        return Ok(());
    }
    Err(format!("Command failed: cmd.exe {}\n{}", args.join(" "), String::from_utf8_lossy(&texto)))
}

#[cfg(windows)]
fn uptime_s() -> f64 {
    unsafe extern "system" {
        fn GetTickCount64() -> u64;
    }
    // SAFETY: sem argumentos.
    (unsafe { GetTickCount64() }) as f64 / 1000.0
}

#[cfg(not(windows))]
fn uptime_s() -> f64 {
    0.0
}

/// `capturarSpawnPidBestEffort`.
async fn capturar_pid(pool: &SqlitePool, id: &str, logar_falha: bool) -> bool {
    let caminho = caminho_sidecar(&tmpdir(), id);
    let conteudo = {
        let c = caminho.clone();
        tokio::task::spawn_blocking(move || ler_texto(&c)).await.ok().flatten()
    };
    let Some(conteudo) = conteudo else {
        if logar_falha {
            eprintln!("capturarSpawnPidBestEffort: falha ao ler sidecar de PID ({caminho})");
        }
        return false;
    };
    let Some(pid) = parsear_pid(&conteudo) else {
        eprintln!("capturarSpawnPidBestEffort: conteúdo do sidecar não é um PID válido (claudeSessionId={id})");
        return false;
    };
    let boot = boot_at_arredondado(agora_ms(), uptime_s());
    if let Err(e) = sessoes::gravar_pid(pool, id, pid as i64, Ms(boot)).await {
        eprintln!("registrarSpawnPidBestEffort: falha ao gravar spawnPid/bootAt da SessaoClaude: {e}");
    }
    true
}

/// UUID v4 em minúsculas, como o `crypto.randomUUID()`.
fn uuid_v4() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).unwrap_or(());
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

// ---------------------------------------------------------------------------------------------

pub async fn post(pool: &SqlitePool, req: Request) -> Response {
    let origem_ok = origem_autorizada(req.headers());
    let corpo = match ler_json(req).await {
        Some(Value::Null) | None => return erro400("corpo da requisição não é JSON válido"),
        Some(v) => v,
    };
    let task_id = match corpo.get("taskId") {
        Some(Value::String(s)) if !s.is_empty() => s.clone(),
        _ => return erro400("taskId ausente"),
    };

    let linha = match tasks::para_abrir_claude(pool, &task_id).await {
        Ok(l) => l,
        Err(e) => return erro500_vazio(&e.to_string()),
    };
    let Some((source_path, titulo, descricao)) = linha else {
        return erro400(&format!("tarefa não encontrada: {task_id}"));
    };
    let source_path = source_path.unwrap_or_default();
    if js_trim(&source_path).is_empty() {
        return erro400(&format!("tarefa {task_id} não tem sourcePath registrado"));
    }

    let amb = ambiente();
    let resolvido = caminho_win32::resolve(&source_path, &amb);
    let Some(raiz_workspace) = env_next::valor("TAREFAS_WORKSPACE_ROOT", raiz())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
    else {
        return erro400("defina TAREFAS_WORKSPACE_ROOT (pasta raiz dos seus projetos) para usar este botão");
    };
    if !dentro_do_workspace(&resolvido, &caminho_win32::resolve(&raiz_workspace, &amb)) {
        return erro400("path fora do workspace \u{2014} regras-da-casa não serão carregadas");
    }
    if !caminho_win32::existe(&resolvido, &amb) {
        return erro400(&format!("caminho não existe: {resolvido}"));
    }
    let exe = env_next::valor("TAREFAS_CLAUDE_EXE", raiz()).unwrap_or_else(|| CLAUDE_EXE_PADRAO.to_string());
    if !caminho_win32::existe(&exe, &amb) {
        return erro(StatusCode::INTERNAL_SERVER_ERROR, &format!("claude.exe não encontrado em {exe}"));
    }

    if !origem_ok {
        return erro(StatusCode::FORBIDDEN, "origem não confiável");
    }

    // Sem esperar: a janela do Claude não depende do Chrome para abrir.
    tokio::task::spawn_blocking(garantir_chrome);

    let candidatos = sessoes::abertas_da_task(pool, &task_id).await.unwrap_or_else(|e| {
        eprintln!("buscarSessoesAbertasParaFoco: falha ao consultar SessaoClaude aberta: {e}");
        Vec::new()
    });
    for c in candidatos {
        let sidecar = caminho_sidecar(&tmpdir(), &c.claude_session_id);
        let pid = tokio::task::spawn_blocking(move || ler_texto(&sidecar)).await.ok().flatten().and_then(|t| parsear_pid(&t));
        if let Some(pid) = pid
            && tentar_focar(pid).await
        {
            return json(StatusCode::OK, &Ok { ok: true });
        }
    }

    let Some(eh_pasta) = caminho_win32::eh_diretorio_em(&resolvido, &amb) else {
        return erro500_vazio(&format!("statSync falhou: {resolvido}"));
    };
    let pasta_alvo = if eh_pasta { resolvido.clone() } else { caminho_win32::dirname(&resolvido) };

    if let Err(e) = timeentries::iniciar(pool, &task_id).await {
        eprintln!("startTimeEntryBestEffort: falha ao abrir timer: {e}");
    }

    let claude_session_id = uuid_v4();
    let tmp = tmpdir();
    let (handoff, tmp) = {
        let pasta = pasta_alvo.clone();
        tokio::task::spawn_blocking(move || {
            limpar_orfaos(&tmp);
            (handoff_mais_recente(&pasta), tmp)
        })
        .await
        .unwrap_or((None, tmpdir()))
    };
    let prompt_base = match &handoff {
        Some(h) => format!("Retome o trabalho deste diretorio a partir de {h}."),
        None => PROMPT_RETOMAR.to_string(),
    };
    let prompt = format!("{prompt_base} {} {SUFIXO_METODO_CLAUDE_MD}", foco_tarefa(&titulo, descricao.as_deref()));
    let (titulo_janela, titulo_solto) = titulo_janela(&titulo);

    let ps1 = caminho_win32::join(&tmpdir(), &format!("tarefas-retomar-{}.ps1", agora_ms()));
    let conteudo = conteudo_ps1(
        &ParamsPs1 { pasta_alvo: &pasta_alvo, claude_session_id: &claude_session_id, prompt_retomar: &prompt, titulo_janela: &titulo_janela },
        &exe,
        &tmp,
    );
    let gravado = {
        let (p, c) = (ps1.clone(), conteudo);
        tokio::task::spawn_blocking(move || gravar(&p, &c)).await.unwrap_or_else(|e| Err(e.to_string()))
    };
    if let Err(m) = gravado {
        return erro(StatusCode::INTERNAL_SERVER_ERROR, &format!("falha ao preparar sessão: {m}"));
    }

    let nova = SessaoNova {
        claude_session_id: claude_session_id.clone(),
        task_id: Some(task_id.clone()),
        titulo_janela: titulo_janela.clone(),
        cwd: pasta_alvo.clone(),
        spawn_pid: None,
        boot_at: None,
    };
    if titulo_solto {
        // O Prisma recusa a string com surrogate solto; o Node só registra no log.
        eprintln!("registrarSessaoBestEffort: falha ao registrar SessaoClaude: tituloJanela com surrogate solto");
    } else if let Err(e) = sessoes::criar(pool, nova).await {
        eprintln!("registrarSessaoBestEffort: falha ao registrar SessaoClaude: {e}");
    }

    let aberto = {
        let (t, p) = (titulo_janela, ps1);
        tokio::task::spawn_blocking(move || abrir_janela(&t, &p)).await.unwrap_or_else(|e| Err(e.to_string()))
    };
    if let Err(m) = aberto {
        if let Err(e) = sessoes::encerrar(pool, &claude_session_id, Ms::agora()).await {
            eprintln!("encerrarSessao: falha ao encerrar SessaoClaude: {e}");
        }
        return erro(StatusCode::INTERNAL_SERVER_ERROR, &m);
    }

    let pool = pool.clone();
    tokio::spawn(async move {
        for (i, atraso) in ATRASOS_SIDECAR_MS.iter().enumerate() {
            tokio::time::sleep(Duration::from_millis(*atraso)).await;
            if capturar_pid(&pool, &claude_session_id, i == ATRASOS_SIDECAR_MS.len() - 1).await {
                return;
            }
        }
    });
    json(StatusCode::OK, &Ok { ok: true })
}

#[cfg(test)]
mod testes {
    /// A janela fica viva depois que o `cmd` sai. Se ela herdar um pipe, a rota só responde
    /// quando o Claude fechar e o PID nunca é gravado (produção, 02/12/2026).
    #[cfg(windows)]
    /// O PowerShell fecha a string de aspa simples também com U+2018 a U+201B. O juiz é o
    /// analisador dele: o texto tem de voltar idêntico, num comando só. Nada é executado.
    #[test]
    fn aspas_curvas_nao_fecham_a_string() {
        for c in ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'] {
            let texto = format!("x{c}; Write-Output OUTRO; {c}");
            let pasta = std::env::temp_dir();
            let alvo = pasta.join(format!("tarefas-teste-aspa-{}-{}.txt", std::process::id(), c as u32));
            std::fs::write(&alvo, format!("& echo '{}'", super::escapar_aspa_simples(&texto))).unwrap();
            let verifica = format!(
                "$e=$null;$t=$null;$a=[System.Management.Automation.Language.Parser]::ParseInput([IO.File]::ReadAllText('{}',[Text.Encoding]::UTF8),[ref]$t,[ref]$e);\
                 $s=$a.FindAll({{param($n) $n -is [System.Management.Automation.Language.StringConstantExpressionAst] -and $n.StringConstantType -eq 'SingleQuoted'}},$true);\
                 $k=$a.FindAll({{param($n) $n -is [System.Management.Automation.Language.CommandAst]}},$true).Count;\
                 \"$($e.Count) $k $([Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($s[0].Value)))\"",
                alvo.display()
            );
            let saida = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &verifica]).output().unwrap();
            let _ = std::fs::remove_file(&alvo);
            let esperado = format!("0 1 {}", base64(texto.as_bytes()));
            assert_eq!(String::from_utf8_lossy(&saida.stdout).trim(), esperado, "U+{:04X}", c as u32);
        }
    }

    fn base64(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut r = String::new();
        for p in b.chunks(3) {
            let n = p.iter().enumerate().fold(0u32, |n, (i, &x)| n | (x as u32) << (16 - 8 * i));
            for i in 0..4 {
                r.push(if i <= p.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
            }
        }
        r
    }

    /// Linhas reais de 24/12/2026: só com a janela do app aberta, a extensão não conectava.
    #[test]
    fn janela_do_app_nao_conta_como_chrome_de_navegacao() {
        let app = r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --user-data-dir="C:\Users\X\AppData\Local\ChromeAppTarefas" --app=http://localhost:3010"#;
        let filho = r#""C:\Program Files\Google\Chrome\Application\chrome.exe" --type=renderer --lang=pt-BR"#;
        let normal = r#""C:\Program Files\Google\Chrome\Application\chrome.exe""#;
        let aberto = super::chrome_de_navegacao_aberto;
        assert!(!aberto(""));
        assert!(!aberto(&format!("{app}\r\n{filho}\r\n\r\n")));
        assert!(aberto(&format!("{app}\r\n{filho}\r\n{normal}\r\n")));
        assert!(aberto(&format!("{normal} --profile-directory=Default")));
    }

    #[test]
    fn abrir_janela_nao_espera_a_janela_fechar() {
        let ps1 = std::env::temp_dir().join(format!("tarefas-teste-janela-{}.ps1", std::process::id()));
        std::fs::write(&ps1, "Start-Sleep 6\r\n").unwrap();
        let inicio = std::time::Instant::now();
        let r = super::abrir_janela("teste de janela", ps1.to_str().unwrap());
        let levou = inicio.elapsed();
        std::thread::sleep(std::time::Duration::from_secs(8));
        let _ = std::fs::remove_file(&ps1);
        assert_eq!(r, Ok(()));
        assert!(levou.as_secs() < 4, "abrir_janela esperou a janela: {levou:?}");
    }

    use super::*;

    fn s(v: &Value) -> &str {
        v.as_str().unwrap()
    }

    /// Casos gravados pelo próprio TS (`rust/f3/abrir-claude-casos.mjs`).
    #[test]
    fn igual_ao_ts() {
        let doc: Value = serde_json::from_str(include_str!("../../f3/abrir-claude-casos.json")).expect("json");
        let (exe, temp) = (s(&doc["exe"]), s(&doc["temp"]));
        let mut falhas: Vec<String> = Vec::new();
        let mut confere = |grupo: &str, entrada: &dyn std::fmt::Debug, obtido: String, esperado: &str| {
            if obtido != esperado {
                falhas.push(format!("{grupo} {entrada:?}: obtido {obtido:?}, esperado {esperado:?}"));
            }
        };
        confere("sidecar", &"abc", caminho_sidecar(temp, "abc"), s(&doc["sidecar"]));
        for c in doc["escapar"].as_array().unwrap() {
            confere("aspa", &c["v"], escapar_aspa_simples(s(&c["v"])), s(&c["aspa"]));
            confere("nativo", &c["v"], escapar_para_argumento_nativo(s(&c["v"])), s(&c["nativo"]));
        }
        for c in doc["titulo"].as_array().unwrap() {
            confere("titulo", &c["t"], titulo_janela_seguro(s(&c["t"])), s(&c["r"]));
        }
        for c in doc["ps1"].as_array().unwrap() {
            let p = ParamsPs1 {
                pasta_alvo: s(&c["pastaAlvo"]),
                claude_session_id: s(&c["claudeSessionId"]),
                prompt_retomar: s(&c["promptRetomar"]),
                titulo_janela: s(&c["tituloJanela"]),
            };
            confere("ps1", &c["pastaAlvo"], conteudo_ps1(&p, exe, temp), s(&c["r"]));
        }
        for c in doc["foco"].as_array().unwrap() {
            confere("foco", &c["pid"], conteudo_foco_ps1(c["pid"].as_u64().unwrap()), s(&c["r"]));
        }
        for c in doc["focoTarefa"].as_array().unwrap() {
            confere("focoTarefa", &c["t"], foco_tarefa(s(&c["t"]), c["d"].as_str()), s(&c["r"]));
        }
        for c in doc["pid"].as_array().unwrap() {
            let esperado = c["r"].as_u64().map_or("null".to_string(), |n| n.to_string());
            let obtido = parsear_pid(s(&c["c"])).map_or("null".to_string(), |n| n.to_string());
            confere("pid", &c["c"], obtido, &esperado);
        }
        for c in doc["boot"].as_array().unwrap() {
            let r = boot_at_arredondado(c["agora"].as_i64().unwrap(), c["up"].as_f64().unwrap());
            confere("boot", &(&c["agora"], &c["up"]), r.to_string(), &c["r"].as_i64().unwrap().to_string());
        }
        for c in doc["orfao"].as_array().unwrap() {
            confere("orfao", &c["n"], eh_orfao(s(&c["n"])).to_string(), &c["r"].as_bool().unwrap().to_string());
        }
        for c in doc["tmp"].as_array().unwrap() {
            let amb = &c["amb"];
            let r = tmpdir_de(&|k| amb[k].as_str().map(str::to_string));
            confere("tmp", amb, r, s(&c["r"]));
        }
        let n = falhas.len();
        assert!(falhas.is_empty(), "{n} falhas:\n{}", falhas.into_iter().take(15).collect::<Vec<_>>().join("\n"));
    }

    /// `quote_cmd_arg` do libuv: exemplos do comentário de `src/win/process.c`.
    #[test]
    fn aspas_como_libuv() {
        let casos = [
            (r#""#, r#""""#),
            (r#"hello"#, r#"hello"#),
            (r#"hello world"#, r#""hello world""#),
            (r#"hello"world"#, r#""hello\"world""#),
            (r#"hello""world"#, r#""hello\"\"world""#),
            (r#"hello\world"#, r#"hello\world"#),
            (r#"hello\\world"#, r#"hello\\world"#),
            (r#"hello\"world"#, r#""hello\\\"world""#),
            (r#"hello\\"world"#, r#""hello\\\\\"world""#),
            (r#"hello world\"#, r#""hello world\\""#),
            (r#"a\b c"#, r#""a\b c""#),
        ];
        for (arg, esperado) in casos {
            assert_eq!(aspas_libuv(arg), esperado, "arg {arg:?}");
        }
    }
}
