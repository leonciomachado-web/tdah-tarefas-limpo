import { readdirSync, statSync, unlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

// Extracted from app/api/abrir-claude/route.ts (Phase 6, Task 6) for the
// same reason documented at the top of lib/ps1Sessao.ts: route.ts can only
// export its HTTP handlers (a Critical finding from the Task 5 review), so
// any logic that needs to be tested in isolation lives here, and the route
// just imports and calls it. `limparArquivosOrfaosBestEffort` takes the
// folder as a parameter (default tmpdir()) just so the test can isolate it
// in its own directory (mkdtempSync) instead of touching the machine's real
// %TEMP%, without changing production behavior (called with no argument).

export const UM_DIA_MS = 24 * 60 * 60 * 1000;

// Decides, from the NAME alone, whether a file is a candidate leftover from
// a previous session, testable with zero I/O. Three patterns coexist:
// - tarefas-retomar-*.ps1 (current format) and .cmd (the format before the
//   switch to PowerShell, still scanned so it doesn't leave old junk lying around);
// - tarefas-sessao-*.pid (Task 6): the sidecar the .ps1 itself writes at
//   the start and deletes in the `finally`. If the window is killed via X
//   (kills the process tree without running the finally, the same leak
//   path that already applied to the .ps1 before this phase, see the big
//   comment on the function below), the sidecar leaks for the same reason.
// - tarefas-foco-*.ps1 (whole-branch review, 2026-08-26): the short .ps1
//   from tentarFocarJanela (app/api/abrir-claude/route.ts), which
//   self-deletes at the end of every successful run; but any path where
//   the script never runs to completion (PowerShell fails to start, system
//   policy blocks it, the process gets killed, or the Fix 3 5s timeout
//   from the same review runs out) leaks the file in %TEMP% forever, the
//   same class of leak as the other two patterns.
// Age (older than 1 day) is the caller's responsibility, not this
// function's: it would need a statSync of a real file, and the name alone
// is already decidable without touching disk.
export function ehNomeDeArquivoOrfao(nome: string): boolean {
  if (nome.startsWith("tarefas-retomar-") && (nome.endsWith(".ps1") || nome.endsWith(".cmd"))) {
    return true;
  }
  if (nome.startsWith("tarefas-foco-") && nome.endsWith(".ps1")) {
    return true;
  }
  return nome.startsWith("tarefas-sessao-") && nome.endsWith(".pid");
}

// Best-effort cleanup of leftover files (fix 5, 2026-08-12 audit; extended
// in Task 6 for the PID sidecar): if a previous session got stuck between
// creating the file and the self-cleanup never running (e.g. the terminal
// window was closed, or claude.exe crashed before the finally), the file
// stays stuck in %TEMP% forever. This must never break creating the new
// file nor the route's response, so a listing failure and a per-file
// deletion failure are swallowed separately.
export function limparArquivosOrfaosBestEffort(pasta: string = tmpdir()): void {
  let arquivos: string[];
  try {
    arquivos = readdirSync(pasta);
  } catch {
    return;
  }
  for (const nome of arquivos) {
    if (!ehNomeDeArquivoOrfao(nome)) continue;
    const caminho = join(pasta, nome);
    try {
      const idadeMs = Date.now() - statSync(caminho).mtimeMs;
      if (idadeMs > UM_DIA_MS) {
        unlinkSync(caminho);
      }
    } catch {
      // Best-effort: the file may have already been deleted (a concurrent
      // self-delete from another session), a permission issue, etc. Move on.
    }
  }
}
