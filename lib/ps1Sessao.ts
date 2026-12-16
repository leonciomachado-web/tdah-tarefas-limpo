// Extracted from app/api/abrir-claude/route.ts (Critical, Task 5 review,
// 2026-08-23): route.ts is a special Next App Router file — at `next
// build` time it generates a type guard asserting that the file's only
// exports are the allowed handlers (GET/POST/... plus a few config
// exports). Any OTHER export (like these pure functions used to be)
// fails that assertion (`checkFields<...never>()`) during the build's
// type-check phase — it doesn't show up in an isolated `tsc --noEmit`
// because `.next/types` only exists after a build has already run, but it
// breaks the NEXT real `npm run build` (the one `iniciar.bat` triggers on
// its own whenever files in app/ or lib/ are newer than
// .next/BUILD_ID). Same logic as before, just moved to another file —
// nothing was rewritten.
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CLAUDE_EXE_PATH } from "./config.ts";

// Every value interpolated into the .ps1 goes inside a single-quoted
// string (literal; no PowerShell "$" or backtick interpolation). The only
// remaining escape rule is doubling internal single quotes ('' inside
// '...'), otherwise a folder like "Client's" would close the string too
// early.
export function escaparAspaSimples(valor: string): string {
  // PowerShell also treats U+2018..U+201B as single quotes.
  return valor.replace(/['\u2018\u2019\u201A\u201B]/g, "$&$&");
}

// Real-usage finding (2026-08-27): task title/description are free text
// and can carry literal double quotes (e.g. an external finding called
// "Investigar"). escaparAspaSimples() protects the .ps1's READING by the
// PowerShell parser (a single quote would close the string early in the
// script's SYNTAX), but doesn't protect EXECUTION: when the value becomes
// an argument to a NATIVE PROCESS (claude.exe, via `& '...'` below),
// Windows PowerShell 5.1 (the "Legacy" native-argument-passing mode, same
// version as the BOM_UTF8 above) builds the real command line without
// escaping embedded double quotes; the Windows parser (CommandLineToArgvW)
// sees that quote as the end of the argument, and everything after it
// becomes new arguments split at the next space (reproduced live: the
// title "Avaliar D5+D8 - ORGAO/UF (PNCP 000001/2099)" reached Claude Code
// cut down to "Avaliar", the rest of the prompt lost). This only applies
// to values that become native-process arguments (the `& claude.exe ...`
// call below); a pure PowerShell cmdlet (Set-Location, $Host.UI...)
// doesn't have this problem, a double quote inside '...' there is always
// literal.
//
// The full CommandLineToArgvW rule (security review, 2026-08-27: a naive
// `\"` isn't enough). Windows counts the run of `\` that comes IMMEDIATELY
// before each `"` (or the end of the string, where the closing double
// quote PowerShell appends to close the whole argument goes): 2N
// backslashes followed by a quote == N literal backslashes + the quote
// closes/opens; 2N+1 backslashes followed by a quote == N literal
// backslashes + a literal quote. A plain `.replace(/"/g, '\\"')` ignores
// backslashes that already precede the quote (e.g. a description citing a
// path like `C:\folder"name"` with no space) and also doesn't double
// backslashes that end the string with no quote after them; both cases
// break silently the same way the unprotected double quote used to break.
// So it doubles EVERY run of backslashes before a quote-or-end-of-string,
// and only then adds the quote's escape when there actually is one.
export function escaparParaArgumentoNativo(valor: string): string {
  return valor.replace(/(\\*)("|$)/g, (_match, barras, aspa) => barras + barras + (aspa === '"' ? '\\"' : ""));
}

// BOM (U+FEFF) in front of the content so Windows PowerShell 5.1 (which,
// unlike pwsh 7+, doesn't assume BOM-less UTF-8) reads accented characters
// correctly; without this mark, an accented prompt would get corrupted the
// same way the legacy cmd.exe codepage issue that motivated the old
// "no accents" version did. Written as an escape (not as a literal
// character in the source) so an editor or git can't risk corrupting an
// invisible character.
export const BOM_UTF8 = String.fromCharCode(0xfeff);

// Path to the PID sidecar (Task 6, design §3.3, liveness level A):
// unique per session because claudeSessionId is already the UUID naming
// everything else at this stage (the transcript's .jsonl,
// WorkLog.sessionId). SINGLE point that decides that name: the .ps1
// (montarConteudoPs1 below) and the route's best-effort read ~2s later
// (lib/sessaoClaude.ts, capturarSpawnPidBestEffort) both use this same
// function, neither ever reconstructs the name its own way. The path is
// resolved here on the Node side (tmpdir()) and embedded as a string
// literal in the .ps1, instead of letting PowerShell recompute it via
// $env:TEMP: this guarantees the route reads back exactly the file the
// script wrote, without depending on os.tmpdir() (the Next server
// process) and $env:TEMP (the child powershell.exe process, inherited via
// cmd.exe /c start) matching by environment coincidence instead of by
// construction.
export function caminhoSidecarPid(claudeSessionId: string): string {
  return join(tmpdir(), `tarefas-sessao-${claudeSessionId}.pid`);
}

// Builds the temporary .ps1's content: extracted from the route (Phase 6)
// just so it's testable in isolation, with plain strings, without needing
// a real writeFile/execFile. scripts/test-abrir-rotas.ts can't send a POST
// with a trusted origin end-to-end, since that would reach a real
// execFile and open a real window with an INTERACTIVE Claude Code session
// (see the origin gate's comment inside POST); so the .ps1's content
// (escaped quotes, --session-id, Set-Location, Remove-Item) is only
// verifiable by testing this pure function directly. No I/O here, no side
// effects, just string concatenation.
//
// Automatic Remote Control (real-usage finding, 2026-08-26): '--remote-
// control' with an optional name (confirmed live via `claude --help` on
// this machine, not assumed; an earlier search about this feature turned
// up fabricated commands that were discarded) enables the session for
// remote monitoring (phone/web) from the moment it opens, with no manual
// step afterward. Reuses `tituloJanela` (the SAME text that already
// becomes the WindowTitle), not a new name. It's placed BEFORE
// '--session-id' on purpose: the Remote Control name is an OPTIONAL
// argument that the flag consumes from the next token if it isn't another
// recognized flag; placed at the end (near the prompt, which never starts
// with '-') it would "swallow" the whole prompt as if it were the
// session's name.
export function montarConteudoPs1(params: {
  pastaAlvo: string;
  claudeSessionId: string;
  promptRetomar: string;
  // Sets the window's REAL title via the console API ($Host.UI.RawUI.
  // WindowTitle), no longer via a `cmd.exe start` argument (which Windows
  // Terminal ignores/corrupts). Purely for the user's VISUAL identification
  // (Alt+Tab, taskbar, with several sessions open at once); since the 2nd
  // root cause of the window-focus issue (2026-08-26, see
  // montarConteudoFocoPs1) this is NO LONGER the key the focus mechanism
  // uses to reach the window afterward (claude.exe rewrites this title
  // shortly after coming up; that correlation is now done via PID, through
  // the sidecar).
  tituloJanela: string;
}): string {
  // M-2: without the `Remove-Item $PSCommandPath` line, this .ps1 was
  // never deleted; it stayed in %TEMP% forever. claude.exe runs in the
  // foreground inside the script itself (the `&` call is blocking), so
  // Remove-Item only runs AFTER the interactive session is closed; no
  // timer or second cleanup process needed. `$PSCommandPath` is
  // PowerShell's equivalent of batch's `%~f0`: the script's own full path.
  // Fix 3: every interpolated value goes through escaparAspaSimples and
  // lands inside a single-quoted string; PowerShell doesn't expand "$" or
  // backticks in there, so it doesn't have cmd.exe's "%var%" problem. The
  // values that become the native claude.exe process's arguments (the `&`
  // call below) ALSO go through escaparParaArgumentoNativo; see that
  // function's comment for the real bug that motivated it (2026-08-27).
  //
  // Task 6 (design §3.3, liveness level A): the script writes its own
  // $PID to the sidecar BEFORE calling claude.exe, and the call sits
  // inside a try/finally so the sidecar disappears even when claude.exe
  // exits with an error (the `finally` runs either way); just closing the
  // window's X (kills the process tree without running the finally) still
  // leaks the sidecar, and that leak is exactly what
  // limparArquivosOrfaosBestEffort (lib/limpezaOrfaos.ts) sweeps up
  // afterward. The sidecar's `Set-Content` has its OWN try/catch, separate
  // from the try/finally below: if writing the sidecar fails (disk
  // denied, %TEMP% inaccessible), that can NEVER stop claude.exe from
  // running; it only loses that session's strong liveness signal, exactly
  // the kind of best-effort degradation this route already practices
  // everywhere. `$ErrorActionPreference = 'Stop'` at the top of the
  // script promotes even normally non-terminating cmdlet errors (like a
  // Set-Content failure) to terminating within the try/catch's scope, so
  // the empty catch here IS reachable and intentional: it doesn't silence
  // anything that should break the session, it only keeps the sidecar
  // write from breaking the whole script. `$Error.Clear()` in the catch is
  // just hygiene (keeps the swallowed error from sitting in the
  // PowerShell session's $Error collection), not logging: anyone who
  // wants to know the sidecar failed has to rely on the route's
  // best-effort read (which already treats "sidecar missing" as a normal
  // result, not an exceptional one).
  // Security review (2026-08-27): the `& claude.exe ...` line below does
  // NOT use a `--` separator before the positional prompt to block flag
  // injection (a title/prompt starting with "-" being reinterpreted by
  // claude.exe's CLI parser as an option instead of text). A deliberate
  // decision, not an oversight: the 4 arguments here all have a FIXED
  // prefix guaranteed by the code, they can never start with "-";
  // CLAUDE_EXE_PATH is a constant, tituloJanela always starts with
  // "Claude - " (tituloJanelaSeguro in route.ts), claudeSessionId is
  // randomUUID() (first char always hex), promptRetomar always starts
  // with "Retome o trabalho..." (PROMPT_RETOMAR or route.ts's fixed
  // promptBase template). A synthetic `--` here would be an untested
  // change against claude.exe's real parser, live (a regression risk with
  // no upside, since the injection isn't reachable today); if any of
  // these 4 values loses its guaranteed fixed prefix in the future, this
  // comment stops holding and the `--` becomes necessary.
  const sidecar = escaparAspaSimples(caminhoSidecarPid(params.claudeSessionId));
  return (
    BOM_UTF8 +
    `$ErrorActionPreference = 'Stop'\r\n` +
    `$Host.UI.RawUI.WindowTitle = '${escaparAspaSimples(params.tituloJanela)}'\r\n` +
    `Set-Location -LiteralPath '${escaparAspaSimples(params.pastaAlvo)}'\r\n` +
    `$sidecar = '${sidecar}'\r\n` +
    `try { Set-Content -LiteralPath $sidecar -Value $PID -Encoding ascii } catch { $Error.Clear() }\r\n` +
    `try {\r\n` +
    `  & '${escaparAspaSimples(escaparParaArgumentoNativo(CLAUDE_EXE_PATH))}' '--remote-control' '${escaparAspaSimples(escaparParaArgumentoNativo(params.tituloJanela))}' '--session-id' '${escaparAspaSimples(escaparParaArgumentoNativo(params.claudeSessionId))}' '${escaparAspaSimples(escaparParaArgumentoNativo(params.promptRetomar))}'\r\n` +
    `} finally {\r\n` +
    `  Remove-Item -LiteralPath $sidecar -Force -ErrorAction SilentlyContinue\r\n` +
    `  Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n` +
    `}\r\n`
  );
}

// Focus an existing window (design 2026-08-25, docs/superpowers/specs/
// 2026-08-25-foco-sessao-existente-design.md): replaces the duplicate-
// session warning merged 2026-08-25. Generates a short, disposable .ps1
// (runs and exits, opens no window of its own) that tries to bring the
// process with the given PID to the front via Windows'
// SetForegroundWindow, restoring it first if minimized (ShowWindowAsync
// with SW_RESTORE = 9).
//
// `exit $codigo` is the LAST line, with no earlier `exit` inside the
// try/catch: in PowerShell, `exit` terminates the process IMMEDIATELY and
// does NOT run pending `finally` blocks; calling `exit` from inside the
// try would leak the temporary .ps1 itself in %TEMP% (the same class of
// leak montarConteudoPs1's self-cleanup avoids). That's why the pattern
// here is different: a $codigo variable (pessimistic by default, 1 =
// didn't focus) that only the try/catch updates, cleanup as a normal
// statement (not in finally, because there's no early exit that would
// pull it away), and only the script's LAST line calls exit; by that
// point nothing pending is left to run.
//
// The exit code is how Node knows whether it focused: execFile treats a
// non-zero exit as an error (a non-null err in the callback), exactly how
// the rest of this route already uses execFile's error to decide what
// happened.
//
// 4th version of this function (2nd root cause discovered live,
// 2026-08-26; full history in _historico/): the 3rd version (focus by
// TITLE) was the fix for root cause #1 (Windows Terminal intercepting
// console creation; resolved by switching the machine's "Default terminal
// application" to "Windows Console Host"). But the 1st true end-to-end
// check through the app's real flow (2026-08-26, with a real claude.exe
// in the mix, not a synthetic .ps1) reproduced a 2nd root cause,
// completely different: claude.exe ITSELF REWRITES the console title
// shortly after coming up (an activity indicator `✳`/`◐` plus a dynamic
// conversation summary), overwriting the `$Host.UI.RawUI.WindowTitle`
// that `montarConteudoPs1` had set BEFORE calling it. Confirmed by
// comparing `SessaoClaude.tituloJanela` in the database against `Get-
// Process | Where MainWindowTitle` for the real window, same session: no
// text overlap. Title (exact or partial) has no stable string to compare
// against once the session is running; a structural problem, not an
// implementation bug.
//
// PID doesn't have this problem: it identifies the PROCESS, not the text
// it draws in the title bar, so it stays valid even after claude.exe
// rewrites the title. Root cause #1 (Windows Terminal) was already fixed
// by the time this 2nd root cause was found; confirmed live that
// `Get-Process -Id <spawnPid>).MainWindowHandle` resolves correctly under
// the classic console, including with claude.exe actually running inside
// the process (not just in a synthetic .ps1). The caller doesn't use the
// `SessaoClaude.spawnPid` cached in the database (captured ~2s after the
// spawn, fire-and-forget, can be `null` from a pure race under load; see
// `capturarSpawnPidBestEffort`); instead it reads the PID sidecar LIVE at
// the instant of the click (`lerPidDoSidecarBestEffort`,
// lib/sessaoClaude.ts), which doesn't have that race window because the
// file has already existed for much longer than 2s by that point.
//
// 6th version (3rd root cause, NOT fully confirmed, 2026-08-26): a second
// click on "resume" for a task with an already-open session opened a new
// window again, hours after the fix above was already in production and
// confirmed by the user. Investigated live: sidecar/PID correct, target
// process alive with a valid MainWindowHandle, and the SetForegroundWindow
// call reproduced in isolation (including with another window forced to
// the foreground beforehand, to simulate the real condition) worked in
// testing; the failure couldn't be reproduced on purpose. The most likely
// explanation, even without a reproduction: `SetForegroundWindow` has a
// known, documented Windows restriction (the "foreground lock" heuristic)
// that silently denies the request when the caller isn't the process
// already in the foreground at the exact instant of the call; it doesn't
// depend on the code, it's OS behavior, inherently intermittent. Standard
// mitigation (not a root-cause fix, since the cause was never 100%
// confirmed): `AttachThreadInput` attaches this process's thread to the
// thread of the process THAT'S ALREADY in the foreground before calling
// `SetForegroundWindow`; it grants this process the same "permission" the
// already-focused process has, working around the restriction without
// needing to simulate a keypress or touch any global system setting.
// Always detaches afterward (`finally`), even if `SetForegroundWindow`
// fails. Success is now verified by checking `GetForegroundWindow() -eq
// $hwnd` AFTER the call (evidence of what actually happened), not just
// `SetForegroundWindow`'s return value; the same method used to confirm
// this investigation's isolated tests.
export function montarConteudoFocoPs1(params: { pid: number }): string {
  if (!Number.isSafeInteger(params.pid) || params.pid <= 0) {
    throw new Error(`montarConteudoFocoPs1: PID inválido (${params.pid})`);
  }
  return (
    `$ErrorActionPreference = 'Stop'\r\n` +
    `$codigo = 1\r\n` +
    `try {\r\n` +
    `  $proc = Get-Process -Id ${params.pid} -ErrorAction SilentlyContinue\r\n` +
    `  if ($proc) {\r\n` +
    `    $hwnd = $proc.MainWindowHandle\r\n` +
    `    if ($hwnd -ne [IntPtr]::Zero) {\r\n` +
    `      Add-Type -Name Win32Foco -Namespace Tarefas -MemberDefinition '\r\n` +
    `        [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);\r\n` +
    `        [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);\r\n` +
    `        [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();\r\n` +
    `        [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);\r\n` +
    `        [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);\r\n` +
    `        [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();\r\n` +
    `        [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);\r\n` +
    `      '\r\n` +
    `      [Tarefas.Win32Foco]::ShowWindowAsync($hwnd, 9) | Out-Null\r\n` +
    `      $fgAtual = [Tarefas.Win32Foco]::GetForegroundWindow()\r\n` +
    `      $threadAtualId = [Tarefas.Win32Foco]::GetCurrentThreadId()\r\n` +
    `      $threadFgId = 0\r\n` +
    `      $anexou = $false\r\n` +
    `      if ($fgAtual -ne [IntPtr]::Zero) {\r\n` +
    `        $dummy = 0\r\n` +
    `        $threadFgId = [Tarefas.Win32Foco]::GetWindowThreadProcessId($fgAtual, [ref]$dummy)\r\n` +
    `        if ($threadFgId -ne 0 -and $threadFgId -ne $threadAtualId) {\r\n` +
    `          $anexou = [Tarefas.Win32Foco]::AttachThreadInput($threadAtualId, $threadFgId, $true)\r\n` +
    `        }\r\n` +
    `      }\r\n` +
    // 25/11/2026: AttachThreadInput sozinho NAO bastou. Reproduzido a partir de um
    // processo Node (mesmo contexto da rota): SetForegroundWindow negado, codigo 1,
    // e a rota abriu uma sessao nova em vez de focar a existente. Um toque de Alt
    // (keybd_event 0x12, sem outra tecla) libera o bloqueio de foreground, e ate 5
    // tentativas com espera de 120 ms cobrem a corrida. Testado: 4 de 4 janelas vivas.
    `      try {\r\n` +
    `        for ($i = 0; $i -lt 5 -and $codigo -ne 0; $i++) {\r\n` +
    `          [Tarefas.Win32Foco]::keybd_event(0x12, 0, 0, [UIntPtr]::Zero)\r\n` +
    `          [Tarefas.Win32Foco]::keybd_event(0x12, 0, 2, [UIntPtr]::Zero)\r\n` +
    `          [Tarefas.Win32Foco]::SetForegroundWindow($hwnd) | Out-Null\r\n` +
    `          Start-Sleep -Milliseconds 120\r\n` +
    `          if ([Tarefas.Win32Foco]::GetForegroundWindow() -eq $hwnd) { $codigo = 0 }\r\n` +
    `        }\r\n` +
    `      } finally {\r\n` +
    `        if ($anexou) {\r\n` +
    `          [Tarefas.Win32Foco]::AttachThreadInput($threadAtualId, $threadFgId, $false) | Out-Null\r\n` +
    `        }\r\n` +
    `      }\r\n` +
    `    }\r\n` +
    `  }\r\n` +
    `} catch {\r\n` +
    `  $Error.Clear()\r\n` +
    `}\r\n` +
    `Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue\r\n` +
    `exit $codigo\r\n`
  );
}

// Focus on the specific task (real-usage finding, 2026-08-26): the
// handoff that promptRetomar (route.ts) builds can have more than one
// pending item; without this, the session could start dealing with the
// wrong pending item, not the task the user clicked. Extracted to here (not
// route.ts) for the same reason montarConteudoPs1 lives here: route.ts
// can only export HTTP handlers, and this function has conditional
// branching (with/without description) that needs a real test, not just
// visual reading. No accents/em dashes, same convention as
// PROMPT_RETOMAR/SUFIXO_METODO_CLAUDE_MD in route.ts. Title and
// description go through escaparAspaSimples AFTERWARD, when the prompt's
// whole text (route.ts) is interpolated inside montarConteudoPs1; this
// function only concatenates plain text, it doesn't escape anything on
// its own.
export function focoTarefa(titulo: string, descricao: string | null): string {
  const tituloLimpo = titulo.trim();
  const descricaoLimpa = descricao?.trim();
  if (descricaoLimpa) {
    return `Voce esta retomando especificamente a tarefa "${tituloLimpo}". Descricao: ${descricaoLimpa}.`;
  }
  return `Voce esta retomando especificamente a tarefa "${tituloLimpo}".`;
}
