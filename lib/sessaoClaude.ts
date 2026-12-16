import { readFile } from "node:fs/promises";
import { uptime } from "node:os";
import { prisma, initPrisma } from "./prisma.ts";
import { caminhoSidecarPid } from "./ps1Sessao.ts";

// A Claude Code session window opened BY THE APP (app/api/abrir-claude),
// design 2026-08-23 §3.2/§4.1, prisma/schema.prisma (model SessaoClaude).
// This module only writes/closes the row; reading/classifying liveness
// (levels A/B/C from §3.3, the /clear caveat from §3.5) is the
// responsibility of Task 7 (lib/sessoes.ts), not here.

export interface RegistrarSessaoParams {
  // UUID that the route GENERATES and enforces via `claude --session-id`.
  // It's the name of the <claudeSessionId>.jsonl file and the Stop hook's
  // WorkLog.sessionId.
  claudeSessionId: string;
  taskId: string | null;
  // Snapshot of the task title at the instant of spawn (not the "live"
  // task.title): if the task is later renamed or deleted, the panel still
  // shows what was written when the window was opened.
  tituloJanela: string;
  cwd: string;
  // PID of the hosting powershell.exe plus the boot instant at the moment
  // of spawn (liveness level A, §3.3). The route always passes `null` here
  // at create time (the record is written before the process actually
  // exists); both fields get filled in later by the sidecar's best-effort
  // read, with retries (capturarSpawnPidComRetentativasBestEffort, below),
  // on a SEPARATE path (a direct update, not another create).
  spawnPid?: number | null;
  bootAt?: Date | null;
}

// Best-effort, same philosophy as `startTimeEntryBestEffort`
// (lib/timeEntries.ts): opening the Claude Code session is what the user asked
// for by clicking; recording the row for the dashboard is secondary.
// Failure here must NEVER stop the session from opening, but it also never
// stays silent: it always logs via console.error (Task 11's final gate
// specifically looks for a bare `catch {}` with no logging inside).
export async function registrarSessaoBestEffort(params: RegistrarSessaoParams): Promise<void> {
  try {
    await initPrisma();
    await prisma.sessaoClaude.create({
      data: {
        claudeSessionId: params.claudeSessionId,
        taskId: params.taskId,
        tituloJanela: params.tituloJanela,
        cwd: params.cwd,
        spawnPid: params.spawnPid ?? null,
        bootAt: params.bootAt ?? null,
      },
    });
  } catch (err) {
    console.error("registrarSessaoBestEffort: falha ao registrar SessaoClaude", err);
  }
}

// Marks the end of a session (today's caller is the abrir-claude route
// itself, on execFile's error branch, see route.ts; Task 7's poll will
// call this too, once liveness level A detects the process is gone).
// Best-effort for the same reason: it can never break its caller, even for
// a claudeSessionId that no longer exists (row already deleted, a race
// with another call, etc.).
// Minor note from the Task 7 review (atomic encerrarSessao via
// updateMany): EVALUATED AND REVERTED. `updateMany({ where: {
// claudeSessionId, encerradaEm: null } })` would make the "only close if
// still null" guard atomic, but it changes this function's observable
// contract: a plain `update` THROWS (P2025) when the row doesn't exist,
// and it's that throw that the catch below converts into console.error;
// that's exactly what scripts/test-sessao-claude.ts checks ("nonexistent
// claudeSessionId is logged via console.error, never thrown"). A 0-rows-
// affected `updateMany` throws nothing, so it would become a silent no-op
// for that case and break that existing best-effort guarantee. Kept as a
// plain `update`; the "only if still null" guard stays correct because
// today's only caller (lib/sessoes.ts) only invokes this after reading
// `encerradaEm === null` in that same read.
export async function encerrarSessao(claudeSessionId: string, quando: Date): Promise<void> {
  try {
    await initPrisma();
    await prisma.sessaoClaude.update({
      where: { claudeSessionId },
      data: { encerradaEm: quando },
    });
  } catch (err) {
    console.error("encerrarSessao: falha ao encerrar SessaoClaude", err);
  }
}

// ---- Task 6: PID sidecar (design §3.3, liveness level A) -----------------

// Parses the sidecar's content as a valid PID: it must be digits only
// (aside from edge whitespace: Set-Content writes the value plus a
// trailing newline) and a positive integer. Anything else (empty,
// negative, text, decimal) is an unreliable sidecar, returns null, never
// throws. Exported so it's testable with plain strings, without having to
// write a real file for every edge case.
export function parsearPidDoSidecar(conteudo: string): number | null {
  const texto = conteudo.trim();
  if (!/^[0-9]+$/.test(texto)) return null;
  const pid = Number(texto);
  return Number.isSafeInteger(pid) && pid > 0 ? pid : null;
}

const UM_MINUTO_MS = 60_000;

// bootAt (§3.3): the instant of the machine's last boot, rounded to the
// minute so it doesn't turn into millisecond noise in the database (what
// matters for Task 7's poll comparison is "was there a reboot in
// between?", not instant-level precision). Measured in the NEXT SERVER
// process (via node:os uptime), not in the sidecar's powershell.exe: both
// processes run on the same machine, from the same boot, so the boot
// instant is identical either way; measuring it here avoids having to make
// the .ps1 return extra information through the sidecar. Exported just so
// it's testable with a fixed `agoraMs`/`uptimeSegundos`, without depending
// on the real clock of the machine running the test.
export function calcularBootAtArredondado(agoraMs: number, uptimeSegundos: number): Date {
  const bootAtMs = agoraMs - uptimeSegundos * 1000;
  return new Date(Math.round(bootAtMs / UM_MINUTO_MS) * UM_MINUTO_MS);
}

// Writes spawnPid/bootAt onto an already-existing SessaoClaude (the route
// already ran registrarSessaoBestEffort before this, with both null). A
// SEPARATE write, after the original create: that's why it's a partial
// `update` with only these two fields, not a read-then-write of the whole
// record. Prisma generates a direct `UPDATE ... SET spawnPid = ?, bootAt =
// ?` against the database, so even if this write lands close in time to
// another one (encerrarSessao's `update`, for example, if the user closes the
// window quickly), neither overwrites the field the other touched: each
// write only affects the columns it lists. Still best-effort, same
// philosophy as `registrarSessaoBestEffort`: never throws, always logs via
// console.error.
export async function registrarSpawnPidBestEffort(params: {
  claudeSessionId: string;
  spawnPid: number;
  bootAt: Date;
}): Promise<void> {
  try {
    await initPrisma();
    await prisma.sessaoClaude.update({
      where: { claudeSessionId: params.claudeSessionId },
      data: { spawnPid: params.spawnPid, bootAt: params.bootAt },
    });
  } catch (err) {
    console.error("registrarSpawnPidBestEffort: falha ao gravar spawnPid/bootAt da SessaoClaude", err);
  }
}

// Best-effort read of the PID sidecar (Task 6, design §3.3, v2 review
// fix): this is what the abrir-claude route schedules (now with retries,
// see capturarSpawnPidComRetentativasBestEffort below) after the spawn,
// WITHOUT waiting on it (fire-and-forget). The route itself captures the
// PID, not the /sessoes page's poll, because a session opened and closed
// while the panel is closed would otherwise never get another chance to
// gain a PID. Missing sidecar (process died at launch, disk denied, not
// enough time to write yet), invalid content, or the database write
// failing: all of this is best-effort, never throws, and the row stays
// indeterminate (spawnPid/bootAt stay null) instead of blocking anything.
//
// `logarFalha` (improvement 4.1 from the herdr review, docs/superpowers/
// specs/2026-08-26-consulta-herdr-dashboard-sessoes.md): with retries,
// "sidecar doesn't exist yet" stops being always a real error — it's the
// EXPECTED state of a too-early attempt, and logging on every intermediate
// attempt would be exactly the kind of alarm that teaches people to ignore
// it (same diagnosis as the ICM plan, cited in that same review). Only the
// FINAL attempt logs that case; invalid content (sidecar exists but
// doesn't parse) keeps logging always, on any attempt — it isn't transient
// like "hasn't written yet", it's a sign of real corruption that retrying
// won't fix. Default `true` preserves the always-log behavior for callers
// that invoke this in isolation (a single attempt, no retries).
export async function capturarSpawnPidBestEffort(
  claudeSessionId: string,
  logarFalha: boolean = true
): Promise<boolean> {
  try {
    const caminho = caminhoSidecarPid(claudeSessionId);
    const conteudo = await readFile(caminho, "utf-8");
    const spawnPid = parsearPidDoSidecar(conteudo);
    if (spawnPid === null) {
      console.error(
        `capturarSpawnPidBestEffort: conteúdo do sidecar não é um PID válido (claudeSessionId=${claudeSessionId})`
      );
      return false;
    }
    const bootAt = calcularBootAtArredondado(Date.now(), uptime());
    await registrarSpawnPidBestEffort({ claudeSessionId, spawnPid, bootAt });
    return true;
  } catch (err) {
    if (logarFalha) {
      console.error("capturarSpawnPidBestEffort: falha ao ler sidecar de PID", err);
    }
    return false;
  }
}

// Default delays for the retries below: ~1s/2s/5s since the previous
// attempt (the same order of magnitude herdr uses for process detection,
// PROCESS_ACQUISITION_FAST_WINDOW; see the review cited above).
const ATRASOS_RETENTATIVA_SIDECAR_MS = [1000, 2000, 5000];

// Improvement 4.1 from the herdr review: before, the route scheduled only
// ONE read, ~2s after the spawn; if it failed (process slow to come up
// under load, confirmed live on 2026-08-26 while investigating window
// focus's 2nd root cause: several MCP sessions coming up at once delay
// powershell.exe past the 2s mark), the row was born indeterminate
// FOREVER, unless the /sessoes panel happened to be open (the only other
// path that retries, Task 7's poll). Tries several times with growing
// delay, stopping at the first successful capture; the sequential `for`
// loop (not `Promise.all`) is deliberate: it wouldn't make sense for the
// 2nd attempt to fire before the 1st finishes. The `atrasosMs` parameter
// is exposed just for tests (real multi-second delays would make the
// suite slow); production always uses the default. Still purely
// best-effort: never throws (that's delegated to
// capturarSpawnPidBestEffort), returns `false` if every attempt fails.
export async function capturarSpawnPidComRetentativasBestEffort(
  claudeSessionId: string,
  atrasosMs: number[] = ATRASOS_RETENTATIVA_SIDECAR_MS
): Promise<boolean> {
  for (let i = 0; i < atrasosMs.length; i++) {
    await new Promise<void>((resolvePromise) => setTimeout(resolvePromise, atrasosMs[i]));
    const ultimaTentativa = i === atrasosMs.length - 1;
    if (await capturarSpawnPidBestEffort(claudeSessionId, ultimaTentativa)) {
      return true;
    }
  }
  return false;
}

// ---- Focus an existing window (design 2026-08-25) -------------------------
//
// Replaces the duplicate-session warning (merged 2026-08-25, commits
// 62c1c41/491fe91): a real-usage finding, the user expected the already-open
// window to come to the front, not for the app to ask whether he wanted to
// open another one. See
// docs/superpowers/specs/2026-08-25-foco-sessao-existente-design.md.

export interface SessaoAbertaCandidata {
  claudeSessionId: string;
  // The exact text written as the real window's $Host.UI.RawUI.WindowTitle
  // (see lib/ps1Sessao.ts montarConteudoPs1); only for VISUAL
  // identification (Alt+Tab, taskbar). It's NO LONGER the key the focus
  // mechanism uses to reach the window (2nd root cause discovered live,
  // 2026-08-26: claude.exe rewrites this title shortly after coming up,
  // see montarConteudoFocoPs1 for the full history); the caller of
  // buscarSessoesAbertasParaFoco uses claudeSessionId, below, to read the
  // live PID from the sidecar (lerPidDoSidecarBestEffort). Never null
  // (it's NOT NULL in the schema, filled in at create).
  tituloJanela: string;
  // Instant of the click that created this SessaoClaude (the schema's
  // spawnedAt, not bootAt; they're different concepts: bootAt is the
  // instant of the MACHINE's last boot, used by another liveness level in
  // lib/sessoes.ts).
  spawnedAt: Date;
}

// Focus candidates for a taskId: every SessaoClaude "presumed open"
// (encerradaEm IS NULL); doesn't filter by the spawnPid cached in the
// database (that value can be null from a capture race, or become stale;
// see lerPidDoSidecarBestEffort). The caller reads each candidate's PID
// LIVE from the sidecar, by claudeSessionId, at the instant of the click,
// not here. Ordered from most recent to oldest (spawnedAt desc); the
// caller tries to focus in that order, most recent first (the user's decision
// when asked directly: "the most recent one; if it fails, try the others
// in order"). Best-effort, same philosophy as the rest of this file:
// a query failure (Prisma down, etc.) returns an empty list, never throws;
// it degrades to "no focusable session", which is exactly the right
// behavior when it's unknown whether one exists (falls back to the open-
// a-new-one flow).
export async function buscarSessoesAbertasParaFoco(taskId: string): Promise<SessaoAbertaCandidata[]> {
  try {
    await initPrisma();
    return await prisma.sessaoClaude.findMany({
      where: { taskId, encerradaEm: null },
      orderBy: { spawnedAt: "desc" },
      select: { claudeSessionId: true, tituloJanela: true, spawnedAt: true },
    });
  } catch (err) {
    console.error("buscarSessoesAbertasParaFoco: falha ao consultar SessaoClaude aberta", err);
    return [];
  }
}

// Reads the LIVE PID from the sidecar (Task 6, the same file
// capturarSpawnPidBestEffort reads ~2s after the spawn), at the instant of
// clicking "resume" — not the `SessaoClaude.spawnPid` cached in the
// database. The create-time capture is fire-and-forget with a fixed 2s
// timeout and can fail from a pure race (process slow to come up under
// load: confirmed live on 2026-08-26, a genuinely open, healthy session
// with a null spawnPid in the database), leaving a live session with no
// PID recorded. Reading again here doesn't have that race window: the
// caller of this is the focus mechanism (app/api/abrir-claude/route.ts),
// typically well after the spawn — by that point the sidecar has existed
// for much longer than 2s, or has already been removed (the session
// really closed, in the opening .ps1's own `finally`). That's why a
// missing sidecar here is a NORMAL best-effort result, not an error: never
// throws, returns null, and the caller treats that as "this candidate
// isn't focusable", tries the next one.
export async function lerPidDoSidecarBestEffort(claudeSessionId: string): Promise<number | null> {
  try {
    const conteudo = await readFile(caminhoSidecarPid(claudeSessionId), "utf-8");
    return parsearPidDoSidecar(conteudo);
  } catch {
    return null;
  }
}
