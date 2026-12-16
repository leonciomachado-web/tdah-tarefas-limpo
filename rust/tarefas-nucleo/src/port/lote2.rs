//! Batch 2: calendar signatures, case chains, check-in, paths, origin guard, PowerShell text,
//! sidecar, process identity, task graph, transcripts, IP ranges and workspace lookup.

use super::datas;
use super::dynv::{self, J, get, js_trim, kind, strict_eq, to_num, to_str, truthy};
use super::pagina;
use super::pinned;
use crate::js;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::collections::HashSet;
use std::sync::OnceLock;

/// `Number.MAX_SAFE_INTEGER`.
const MAX_SEGURO: f64 = ((1u64 << 53) - 1) as f64;

fn range_error() -> String {
    "RangeError: Invalid time value".into()
}

/// A key that makes two JS values equal exactly when a `Set` (SameValueZero) holds them as one.
fn set_key(v: &Value, uniq: &mut usize) -> String {
    match kind(v) {
        J::Undef => "u".into(),
        J::Null => "l".into(),
        J::Bool(b) => format!("b{b}"),
        J::Num(n) => format!("n{}", js::number_to_string(if n == 0.0 { 0.0 } else { n })),
        J::Str(s) => format!("s{s}"),
        J::Date(_) | J::Arr(_) | J::Obj(_) => {
            *uniq += 1;
            format!("o{uniq}")
        }
    }
}

// ---- assinaturaCalendario ----

fn assinatura(t: &Value) -> Result<String, String> {
    let deadline = get(t, "deadline")?;
    let deadline = match kind(&deadline) {
        J::Date(ms) => {
            if ms.is_nan() {
                return Err(range_error());
            }
            Value::String(datas::to_iso(ms))
        }
        _ => deadline,
    };
    let dados = Value::Array(vec![
        get(t, "title")?,
        get(t, "workspace")?,
        deadline,
        get(t, "deadlineTime")?,
    ]);
    let hash = Sha1::digest(pagina::stringify(&dados).as_bytes());
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn tarefas_alteradas(tarefas: &[Value], estado: &Value) -> Result<Vec<Value>, String> {
    let mut saida = Vec::new();
    for t in tarefas {
        let id = to_str(&get(t, "id")?);
        let guardado = get(estado, &id)?;
        let atual = Value::String(assinatura(t)?);
        if !strict_eq(&guardado, &atual) {
            saida.push(t.clone());
        }
    }
    Ok(saida)
}

// ---- casos ----

pub fn ultima_da_cadeia(tarefas: &[Value]) -> Result<Option<Value>, String> {
    if tarefas.is_empty() {
        return Ok(None);
    }
    let mut raiz = None;
    for t in tarefas {
        if matches!(kind(&get(t, "parentId")?), J::Null) {
            raiz = Some(t);
            break;
        }
    }
    let raiz = raiz.unwrap_or(&tarefas[0]);
    let raiz_id = get(raiz, "id")?;
    let mut uniq = 0;
    let mut visitados: HashSet<String> = HashSet::new();
    let mut atual = raiz;
    loop {
        let id = get(atual, "id")?;
        if visitados.contains(&set_key(&id, &mut uniq)) {
            return Ok(Some(atual.clone()));
        }
        visitados.insert(set_key(&id, &mut uniq));
        let mut proximo = None;
        for t in tarefas {
            if strict_eq(&get(t, "dependsOnId")?, &get(atual, "id")?) {
                proximo = Some(t);
                break;
            }
        }
        match proximo {
            None => {
                if strict_eq(&get(atual, "id")?, &raiz_id) {
                    return Ok(None);
                }
                return Ok(Some(atual.clone()));
            }
            Some(p) => atual = p,
        }
    }
}

// ---- checkinNoite ----

pub fn montar_mensagem_checkin_noite_envio(p: &Value) -> Result<Option<String>, String> {
    let pendentes = get(&get(p, "pendentes")?, "length")?;
    if strict_eq(&pendentes, &js::number(0.0)) {
        return Ok(None);
    }
    let previstas = get(&get(p, "previstas")?, "length")?;
    Ok(Some(format!(
        "Fim do expediente: {} de {} tarefas de hoje ainda não marcadas como feitas.",
        to_str(&pendentes),
        to_str(&previstas)
    )))
}

pub fn hora_local_hhmm(now: &Value) -> Result<String, String> {
    let ms = if matches!(kind(now), J::Undef) {
        pinned::now_ms()
    } else {
        datas::time_clip(to_num(now))
    };
    datas::hhmm_in_sao_paulo(ms).ok_or_else(range_error)
}

// ---- path.win32 and os.tmpdir ----

fn sep(c: u16) -> bool {
    c == 47 || c == 92
}

fn drive_root(c: u16) -> bool {
    (65..=90).contains(&c) || (97..=122).contains(&c)
}

fn index_of(path: &[u16], c: u16, from: usize) -> Option<usize> {
    path.get(from..)?
        .iter()
        .position(|&x| x == c)
        .map(|p| p + from)
}

/// Node's `isWindowsReservedName(path, colonIndex)`, `colonIndex` being `-1` when absent (the
/// `slice(0, -1)` then drops the last unit, as in Node).
fn reserved(path: &[u16], colon: Option<usize>) -> bool {
    let fim = colon
        .unwrap_or(path.len().saturating_sub(1))
        .min(path.len());
    let nome = String::from_utf16_lossy(&path[..fim]).to_uppercase();
    const FIXOS: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    FIXOS.contains(&nome.as_str())
        || ["COM", "LPT"].iter().any(|p| {
            ["\u{b9}", "\u{b2}", "\u{b3}"]
                .iter()
                .any(|s| nome == format!("{p}{s}"))
        })
}

fn normalize_string(path: &[u16], allow_above_root: bool) -> Vec<u16> {
    let mut res: Vec<u16> = Vec::new();
    let mut last_segment_length = 0usize;
    let mut last_slash: isize = -1;
    let mut dots: i32 = 0;
    let mut code: u16 = 0;
    for i in 0..=path.len() {
        if i < path.len() {
            code = path[i];
        } else if sep(code) {
            break;
        } else {
            code = 47;
        }
        if sep(code) {
            if last_slash == i as isize - 1 || dots == 1 {
            } else if dots == 2 {
                let acima = res.len() < 2
                    || last_segment_length != 2
                    || res[res.len() - 1] != 46
                    || res[res.len() - 2] != 46;
                if acima && !res.is_empty() {
                    if res.len() > 2 {
                        let ultimo = res.len() as isize - last_segment_length as isize - 1;
                        if ultimo == -1 {
                            res.clear();
                            last_segment_length = 0;
                        } else {
                            res.truncate(ultimo as usize);
                            last_segment_length = res
                                .iter()
                                .rposition(|&c| c == 92)
                                .map_or(res.len(), |p| res.len() - 1 - p);
                        }
                    } else {
                        res.clear();
                        last_segment_length = 0;
                    }
                    last_slash = i as isize;
                    dots = 0;
                    continue;
                }
                if allow_above_root {
                    if !res.is_empty() {
                        res.push(92);
                    }
                    res.extend([46, 46]);
                    last_segment_length = 2;
                }
            } else {
                if !res.is_empty() {
                    res.push(92);
                }
                res.extend_from_slice(&path[(last_slash + 1) as usize..i]);
                last_segment_length = (i as isize - last_slash - 1) as usize;
            }
            last_slash = i as isize;
            dots = 0;
        } else if code == 46 && dots != -1 {
            dots += 1;
        } else {
            dots = -1;
        }
    }
    res
}

fn win32_normalize(path: &[u16]) -> Vec<u16> {
    let len = path.len();
    if len == 0 {
        return vec![46];
    }
    let code = path[0];
    if len == 1 {
        return if code == 47 { vec![92] } else { path.to_vec() };
    }
    let mut root_end = 0usize;
    let mut device: Option<Vec<u16>> = None;
    let mut is_absolute = false;
    if sep(code) {
        is_absolute = true;
        if sep(path[1]) {
            let mut j = 2;
            let mut last = j;
            while j < len && !sep(path[j]) {
                j += 1;
            }
            if j < len && j != last {
                let primeira = &path[last..j];
                last = j;
                while j < len && sep(path[j]) {
                    j += 1;
                }
                if j < len && j != last {
                    last = j;
                    while j < len && !sep(path[j]) {
                        j += 1;
                    }
                    if j == len || j != last {
                        let eh_dispositivo = primeira == [46] || primeira == [63];
                        let mut d: Vec<u16> = vec![92, 92];
                        d.extend_from_slice(primeira);
                        if eh_dispositivo {
                            root_end = 4;
                            let colon = index_of(path, 58, 0);
                            let possivel = path
                                .get(4..colon.map_or(0, |c| c + 1))
                                .unwrap_or(&[])
                                .to_vec();
                            if !possivel.is_empty() && reserved(&possivel, Some(possivel.len() - 1))
                            {
                                d = vec![92, 92, 63, 92];
                                d.extend_from_slice(&possivel);
                                root_end = 4 + possivel.len();
                            }
                        } else if j == len {
                            d.push(92);
                            d.extend_from_slice(&path[last..]);
                            d.push(92);
                            return d;
                        } else {
                            d.push(92);
                            d.extend_from_slice(&path[last..j]);
                            root_end = j;
                        }
                        device = Some(d);
                    }
                }
            }
        } else {
            root_end = 1;
        }
    } else if let Some(colon) = index_of(path, 58, 0).filter(|&c| c > 0) {
        if drive_root(code) && colon == 1 {
            device = Some(path[..2].to_vec());
            root_end = 2;
            if len > 2 && sep(path[2]) {
                is_absolute = true;
                root_end = 3;
            }
        } else if reserved(path, Some(colon)) {
            device = Some(path[..=colon].to_vec());
            root_end = colon + 1;
        }
    }
    let mut tail = if root_end < len {
        normalize_string(&path[root_end..], !is_absolute)
    } else {
        Vec::new()
    };
    if tail.is_empty() && !is_absolute {
        tail = vec![46];
    }
    if !tail.is_empty() && sep(path[len - 1]) {
        tail.push(92);
    }
    let barra_ponto = |t: &[u16]| {
        let mut o: Vec<u16> = vec![46, 92];
        o.extend_from_slice(t);
        o
    };
    if !is_absolute && device.is_none() && path.contains(&58) {
        if tail.len() >= 2 && drive_root(tail[0]) && tail[1] == 58 {
            return barra_ponto(&tail);
        }
        let mut index = index_of(path, 58, 0);
        while let Some(i) = index {
            if i == len - 1 || sep(path[i + 1]) {
                return barra_ponto(&tail);
            }
            index = index_of(path, 58, i + 1);
        }
    }
    if reserved(path, index_of(path, 58, 0)) {
        let mut o = device.unwrap_or_default();
        o.extend(tail);
        return barra_ponto(&o);
    }
    let mut out: Vec<u16> = Vec::new();
    match device {
        None => {
            if is_absolute {
                out.push(92);
            }
        }
        Some(d) => {
            out.extend(d);
            if is_absolute {
                out.push(92);
            }
        }
    }
    out.extend(tail);
    out
}

/// `path.win32.join(...partes)`.
fn win32_join(partes: &[&str]) -> String {
    let nao_vazias: Vec<Vec<u16>> = partes
        .iter()
        .map(|p| p.encode_utf16().collect::<Vec<u16>>())
        .filter(|u| !u.is_empty())
        .collect();
    let Some(primeira) = nao_vazias.first() else {
        return ".".into();
    };
    let mut joined: Vec<u16> = nao_vazias.join(&92u16);
    let mut precisa = true;
    let mut barras = 0usize;
    if sep(primeira[0]) {
        barras += 1;
        if primeira.len() > 1 && sep(primeira[1]) {
            barras += 1;
            if primeira.len() > 2 {
                if sep(primeira[2]) {
                    barras += 1;
                } else {
                    precisa = false;
                }
            }
        }
    }
    if precisa {
        while barras < joined.len() && sep(joined[barras]) {
            barras += 1;
        }
        if barras >= 2 {
            let mut resto = vec![92];
            resto.extend_from_slice(&joined[barras..]);
            joined = resto;
        }
    }
    let reservado = joined
        .split(|&c| c == 92)
        .filter(|p| !p.is_empty())
        .any(|p| index_of(p, 58, 0).is_some_and(|c| reserved(p, Some(c))));
    if reservado {
        let trocado: Vec<u16> = joined
            .iter()
            .map(|&c| if c == 47 { 92 } else { c })
            .collect();
        return String::from_utf16_lossy(&trocado);
    }
    String::from_utf16_lossy(&win32_normalize(&joined))
}

/// `os.tmpdir()` on Windows.
fn tmpdir() -> String {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut path = env("TEMP").or_else(|| env("TMP")).unwrap_or_else(|| {
        let raiz = env("SystemRoot").or_else(|| env("windir"));
        format!("{}\\temp", raiz.unwrap_or_else(|| "undefined".into()))
    });
    if path.len() > 1 && path.ends_with('\\') && !path.ends_with(":\\") {
        path.pop();
    }
    path
}

pub fn resolver_pastas(base: &str) -> Value {
    json!({
        "entrada": win32_join(&[base, "entrada"]),
        "pendentes": win32_join(&[base, "pendentes"]),
        "processadosAudio": win32_join(&[base, "processados-audio"]),
        "processadosTexto": win32_join(&[base, "processados-texto"]),
        "falhou": win32_join(&[base, "falhou"]),
    })
}

pub fn caminho_sidecar_pid(id: &str) -> String {
    win32_join(&[&tmpdir(), &format!("tarefas-sessao-{id}.pid")])
}

// ---- originGuard ----

/// The port the valid origin points at, or `None` when the origin is not accepted.
fn origem_valida(origin: &Value, referer: &Value) -> Option<f64> {
    let bruto = if truthy(origin) && !dynv::is_str(origin, "null") {
        origin
    } else {
        referer
    };
    if !truthy(bruto) {
        return None;
    }
    let url = url::Url::parse(&to_str(bruto)).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    if !matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")) {
        return None;
    }
    Some(url.port().map_or(80.0, f64::from))
}

fn pega_header(headers: &Value, nome: &str) -> Result<Value, String> {
    let valor = get(headers, nome)?;
    Ok(match kind(&valor) {
        J::Arr(a) => a.first().cloned().unwrap_or_else(js::undefined),
        _ => valor,
    })
}

pub fn origem_permitida(headers: &Value, porta: &Value) -> Result<bool, String> {
    let origin = pega_header(headers, "origin")?;
    let referer = pega_header(headers, "referer")?;
    Ok(origem_valida(&origin, &referer).is_some_and(|p| strict_eq(&js::number(p), porta)))
}

fn porta_servidor() -> f64 {
    static PORTA: OnceLock<f64> = OnceLock::new();
    *PORTA.get_or_init(|| {
        let args: Vec<String> = std::env::args().collect();
        let texto = match args.iter().position(|a| a == "-p") {
            Some(i) => args.get(i + 1).cloned(),
            None => Some(std::env::var("PORT").unwrap_or_else(|_| "3010".into())),
        };
        texto.map_or(f64::NAN, |t| to_num(&Value::String(t)))
    })
}

pub fn origem_autorizada_na_rota(origin: Option<String>, referer: Option<String>) -> bool {
    let v = |o: Option<String>| o.map_or_else(js::undefined, Value::String);
    origem_valida(&v(origin), &v(referer)).is_some_and(|p| p == porta_servidor())
}

// ---- ps1Sessao ----

pub fn escapar_aspa_simples(valor: &str) -> String {
    let mut r = String::with_capacity(valor.len());
    for c in valor.chars() {
        r.push(c);
        // O PowerShell trata U+2018 a U+201B como aspa simples.
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            r.push(c);
        }
    }
    r
}

pub fn escapar_para_argumento_nativo(valor: &str) -> String {
    let u: Vec<u16> = valor.encode_utf16().collect();
    let mut out: Vec<u16> = Vec::with_capacity(u.len());
    let mut i = 0;
    while i < u.len() {
        let mut j = i;
        while j < u.len() && u[j] == 92 {
            j += 1;
        }
        if j < u.len() && u[j] == 34 {
            out.extend_from_slice(&u[i..j]);
            out.extend_from_slice(&u[i..j]);
            out.extend([92, 34]);
            i = j + 1;
        } else if j == u.len() {
            out.extend_from_slice(&u[i..j]);
            out.extend_from_slice(&u[i..j]);
            i = j;
        } else {
            out.push(u[i]);
            i += 1;
        }
    }
    String::from_utf16_lossy(&out)
}

pub fn montar_conteudo_foco_ps1(params: &Value) -> Result<String, String> {
    let pid = get(params, "pid")?;
    let ok = match kind(&pid) {
        J::Num(n) => n.is_finite() && n.fract() == 0.0 && n.abs() <= MAX_SEGURO && n > 0.0,
        _ => false,
    };
    if !ok {
        return Err(format!(
            "Error: montarConteudoFocoPs1: PID inválido ({})",
            to_str(&pid)
        ));
    }
    let pid = to_str(&pid);
    let linhas: [String; 38] = [
        "$ErrorActionPreference = 'Stop'".into(),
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
    ];
    let fim = [
        "          [Tarefas.Win32Foco]::AttachThreadInput($threadAtualId, $threadFgId, $false) | Out-Null",
        "        }",
        "      }",
        "    }",
        "  }",
        "} catch {",
        "  $Error.Clear()",
        "}",
        "Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue",
        "exit $codigo",
    ];
    let mut out = String::new();
    for l in linhas.iter().map(String::as_str).chain(fim) {
        out.push_str(l);
        out.push_str("\r\n");
    }
    Ok(out)
}

pub fn foco_tarefa(titulo: &str, descricao: Option<&str>) -> String {
    let titulo = js_trim(titulo);
    match descricao.map(js_trim).filter(|d| !d.is_empty()) {
        Some(d) => {
            format!("Voce esta retomando especificamente a tarefa \"{titulo}\". Descricao: {d}.")
        }
        None => format!("Voce esta retomando especificamente a tarefa \"{titulo}\"."),
    }
}

// ---- sessaoClaude ----

pub fn parsear_pid_do_sidecar(conteudo: &str) -> Option<f64> {
    let texto = js_trim(conteudo);
    if texto.is_empty() || !texto.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let pid = texto.parse::<f64>().ok()?;
    (pid <= MAX_SEGURO && pid > 0.0).then_some(pid)
}

pub fn calcular_boot_at_arredondado(agora_ms: f64, uptime: f64) -> Value {
    let boot = agora_ms - uptime * 1000.0;
    let ms = js::math_round(boot / 60_000.0) * 60_000.0;
    dynv::date_value(datas::time_clip(ms))
}

// ---- sessoes ----

pub fn avaliar_identidade_processo(
    processo: Option<&Value>,
    spawned_at: &Value,
    tolerancia: Option<f64>,
) -> Result<String, String> {
    let negada = || Ok("negada".to_string());
    let Some(p) = processo.filter(|p| truthy(p)) else {
        return negada();
    };
    if !dynv::is_str(&get(p, "Name")?, "powershell.exe") {
        return negada();
    }
    let criacao = get(p, "CreationDate")?;
    let J::Str(criacao) = kind(&criacao) else {
        return Ok("erro".into());
    };
    let criado = datas::parse(&criacao.encode_utf16().collect::<Vec<_>>());
    if criado.is_nan() {
        return Ok("erro".into());
    }
    let tol = tolerancia.unwrap_or(120_000.0);
    if (criado - dynv::get_time(spawned_at)?).abs() > tol {
        return negada();
    }
    Ok("confirmada".into())
}

// ---- tasks ----

/// `allTasks.find((t) => t.id === alvo)`.
fn acha_por_id<'a>(tasks: &'a Value, alvo: &Value) -> Result<Option<&'a Value>, String> {
    let J::Arr(lista) = kind(tasks) else {
        get(tasks, "find")?;
        return Err("TypeError: allTasks.find is not a function".into());
    };
    for t in lista {
        if strict_eq(&get(t, "id")?, alvo) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

pub fn is_blocked(task: &Value, todas: &Value) -> Result<bool, String> {
    let dep = get(task, "dependsOnId")?;
    if !truthy(&dep) {
        return Ok(false);
    }
    match acha_por_id(todas, &dep)? {
        Some(d) => Ok(!dynv::is_str(&get(d, "status")?, "done")),
        None => Ok(false),
    }
}

pub fn would_create_cycle(
    task_id: &str,
    novo: &str,
    todas: &Value,
    campo: &Value,
) -> Result<bool, String> {
    let por_dependencia = matches!(kind(campo), J::Undef) || dynv::is_str(campo, "dependsOnId");
    let mut atual = acha_por_id(todas, &Value::String(novo.into()))?;
    let mut uniq = 0;
    let mut visitados: HashSet<String> = HashSet::new();
    while let Some(a) = atual {
        let id = get(a, "id")?;
        if dynv::is_str(&id, task_id) {
            return Ok(true);
        }
        if !visitados.insert(set_key(&id, &mut uniq)) {
            return Ok(false);
        }
        let proximo = get(
            a,
            if por_dependencia {
                "dependsOnId"
            } else {
                "parentId"
            },
        )?;
        atual = if truthy(&proximo) {
            acha_por_id(todas, &proximo)?
        } else {
            None
        };
    }
    Ok(false)
}

// ---- transcripts ----

pub fn bucket_hora_utc(iso: &str) -> Result<Option<String>, String> {
    let ms = datas::parse(&iso.encode_utf16().collect::<Vec<_>>());
    if ms.is_nan() {
        return Ok(None);
    }
    let hora = datas::time_clip(ms - ms.rem_euclid(3_600_000.0));
    if hora.is_nan() {
        return Err(range_error());
    }
    Ok(Some(datas::to_iso(hora)))
}

pub fn session_id_valido(id: &str) -> bool {
    let u: Vec<u16> = id.encode_utf16().collect();
    u.len() == 36
        && u.iter()
            .all(|&c| c < 128 && (c as u8).is_ascii_hexdigit() || c == 45)
}

// ---- urlSafety ----

fn to_int32(n: f64) -> i32 {
    if !n.is_finite() {
        return 0;
    }
    (n.trunc().rem_euclid(4_294_967_296.0) as u64) as u32 as i32
}

fn ipv4_para_int(ip: &str) -> u32 {
    let parte = |i: usize| {
        ip.split('.')
            .nth(i)
            .map_or(f64::NAN, |p| to_num(&Value::String(p.into())))
    };
    let v = to_int32(parte(0)).wrapping_shl(24)
        | to_int32(parte(1)).wrapping_shl(16)
        | to_int32(parte(2)).wrapping_shl(8)
        | to_int32(parte(3));
    v as u32
}

const FAIXAS_V4: [(&str, u32); 8] = [
    ("0.0.0.0", 8),
    ("10.0.0.0", 8),
    ("100.64.0.0", 10),
    ("127.0.0.0", 8),
    ("169.254.0.0", 16),
    ("172.16.0.0", 12),
    ("192.168.0.0", 16),
    ("224.0.0.0", 3),
];

pub fn eh_ip_privada_ou_reservada_v4(ip: &str) -> bool {
    FAIXAS_V4.iter().any(|(base, bits)| {
        let mascara = if *bits == 0 {
            0
        } else {
            (-1i32).wrapping_shl(32 - bits) as u32
        };
        ipv4_para_int(ip) & mascara == ipv4_para_int(base) & mascara
    })
}

/// The leftmost match of `/(\d+\.\d+\.\d+\.\d+)$/`.
fn v4_no_fim(s: &str) -> Option<&str> {
    let b = s.as_bytes();
    let ini = b
        .iter()
        .rposition(|c| !(c.is_ascii_digit() || *c == b'.'))
        .map_or(0, |p| p + 1);
    (ini..b.len())
        .filter(|&i| b[i].is_ascii_digit())
        .map(|i| &s[i..])
        .find(|t| {
            let p: Vec<&str> = t.split('.').collect();
            p.len() == 4
                && p.iter()
                    .all(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()))
        })
}

pub fn eh_ip_privada_ou_reservada_v6(ip: &str) -> bool {
    let baixo = ip.to_lowercase();
    let n = baixo.split('%').next().unwrap_or("");
    if let Some(v4) = v4_no_fim(n)
        && eh_ip_privada_ou_reservada_v4(v4)
    {
        return true;
    }
    if n == "::1" || n == "::" {
        return true;
    }
    let b = n.as_bytes();
    (b.len() >= 3 && b[0] == b'f' && b[1] == b'e' && matches!(b[2], b'8' | b'9' | b'a' | b'b'))
        || (b.len() >= 2 && b[0] == b'f' && matches!(b[1], b'c' | b'd'))
}

pub fn eh_ip_privada_ou_reservada(ip: &str) -> bool {
    if ip.contains(':') {
        eh_ip_privada_ou_reservada_v6(ip)
    } else {
        eh_ip_privada_ou_reservada_v4(ip)
    }
}

// ---- worklog ----

const WORKSPACES: [&str; 6] = [
    "financas",
    "atelier",
    "musica",
    "produtos",
    "comercial",
    "pessoal",
];

fn workspace_root() -> Option<&'static str> {
    static RAIZ: OnceLock<Option<String>> = OnceLock::new();
    RAIZ.get_or_init(|| {
        std::env::var("TAREFAS_WORKSPACE_ROOT")
            .ok()
            .filter(|v| !v.is_empty())
    })
    .as_deref()
}

pub fn resolve_workspace_from_cwd(cwd: &str) -> Option<String> {
    let raiz = workspace_root()?;
    let normalizado: Vec<u16> = cwd
        .replace('/', "\\")
        .to_lowercase()
        .encode_utf16()
        .collect();
    let mut raiz_norm = raiz.replace('/', "\\").to_lowercase();
    if !raiz_norm.ends_with('\\') {
        raiz_norm.push('\\');
    }
    for ws in WORKSPACES {
        if ws == "pessoal" {
            continue;
        }
        let ws_path: Vec<u16> = format!("{raiz_norm}{ws}")
            .to_lowercase()
            .encode_utf16()
            .collect();
        if normalizado.starts_with(&ws_path) {
            match normalizado.get(ws_path.len()) {
                None | Some(92) => return Some(ws.to_string()),
                _ => {}
            }
        }
    }
    None
}
