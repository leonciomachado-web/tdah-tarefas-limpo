// Correlation, liveness and consumption windows for the Claude Code
// sessions dashboard (Phase 6, design 2026-08-23). Joins SessaoClaude
// (Tasks 1/5/6) + WorkLog (pre-existing) + the transcript aggregate (Tasks
// 3/4, lib/transcripts.ts), classifies each session's liveness with the
// strength of evidence it actually has (never claims certainty it didn't
// measure) and sums 5h/7-day sliding windows. This is the module Task 8's
// API calls.
//
// HARD RULE (brief's Global Constraints): `agora` is always a PARAMETER in
// every classification/window function below, never `Date.now()` read
// internally (lesson recorded in commit 44fb094: a test anchored to the
// real clock gets flaky as calendar time passes). `classificarEstado` in
// particular is PURE and SYNCHRONOUS: no OS calls, no internal Date.now()
// -- all external evidence (process identity via Get-CimInstance, the
// current boot instant, transcript mtime) arrives ALREADY RESOLVED by the
// caller. It's the only way to test this phase's most visible state
// machine with fixtures, without depending on powershell.exe or the real
// clock of the machine running the test.

import { execFile } from "node:child_process";
import { readFile, readdir, stat } from "node:fs/promises";
import { homedir, uptime } from "node:os";
import { join } from "node:path";
import { prisma, initPrisma } from "./prisma.ts";
import { lerSessao, listarSessoesRecentes, type ResultadoLeituraSessao } from "./transcripts.ts";
import { somaTokens, custoUsd, DATA_TABELA_PRECOS, type UsoTokens } from "./custoTokens.ts";
import { listWorkLogsBySession, resolveWorkspaceFromCwd } from "./worklog.ts";
import {
  encerrarSessao,
  calcularBootAtArredondado,
  lerPidDoSidecarBestEffort,
  registrarSpawnPidBestEffort,
} from "./sessaoClaude.ts";
import { getSettings } from "./settings.ts";

// ---------------------------------------------------------------------------
// Liveness (design SS3.3): three levels of evidence, never a boolean.
// ---------------------------------------------------------------------------

export type EstadoSessao = "aberta" | "aberta_parada" | "encerrada" | "indeterminada";

// Result of the batch identity check via Get-CimInstance
// (confirmarIdentidadeProcessos, below). "erro" is the external call
// failing (PowerShell unavailable, timeout) -- Global Constraints: never
// becomes "aberta" out of optimism nor "encerrada" out of pessimism,
// always "indeterminada".
export type ResultadoIdentidadeProcesso = "confirmada" | "negada" | "erro";

export interface SessaoParaClassificar {
  encerradaEm: Date | null;
  spawnPid: number | null;
  bootAt: Date | null;
  // The CURRENT boot instant of the machine, measured by the CALLER via
  // calcularBootAtArredondado(Date.now(), uptime()) (lib/sessaoClaude.ts)
  // -- NEVER measured inside here. Compared against `bootAt` (the one
  // recorded at spawn) to decide whether a reboot happened in between
  // (design SS3.3): EARLIER (with tolerance, see TOLERANCIA_BOOT_MS) means
  // the recorded PID no longer points at the same process, and the
  // identity test doesn't even run.
  bootAtual: Date | null;
  // Pre-computed by the caller (confirmarIdentidadeProcessos). null when
  // there was no PID to check -- already covered by branches (b)/(c)
  // before reaching here.
  identidade: ResultadoIdentidadeProcesso | null;
}

// Reason (Important 2 from the Task 7 review): which specific sub-case
// produced the `estado` -- carries the EVIDENCE, not just the conclusion.
// Without this, "identity confirmed, mtime absent" (a new session, no
// first turn yet) and "identity confirmed, mtime recent" (responded
// recently) collapsed into the same `estado: "aberta"`, and Task 9 would
// have no way to write different sentences for each case. It's also what
// makes "error counted in the payload" (brief) possible: without a
// distinct reason for a tool failure, there's no way to count how many
// sessions fell into it in this call (see DiagnosticoSessoes /
// listarSessoes, below).
export type MotivoClassificacao =
  // (a)
  | "encerrada_no_banco"
  // (b): spawnPid or bootAt absent -- a session predating this phase, or
  // the sidecar never captured the PID.
  | "sem_spawn_pid_registrado"
  // (c): bootAtual earlier than the recorded bootAt, outside the
  // tolerance -- a reboot in between invalidated the recorded PID.
  | "reboot_invalidou_pid"
  // (d), identity null/"erro": Get-CimInstance unavailable, timeout, or
  // the output didn't parse -- a MEASUREMENT FAILURE, never evidence of
  // anything.
  | "identidade_falhou_ferramenta"
  // (d), identity "negada": PID vanished, or exists but isn't the same
  // process (name or CreationDate don't match).
  | "identidade_rejeitada"
  // (e): identity confirmed, with the 3 distinct mtime sub-cases.
  | "identidade_confirmada_mtime_recente"
  | "identidade_confirmada_mtime_ausente"
  | "identidade_confirmada_mtime_antigo";

export interface AgregadoParaLiveness {
  // Most recent mtime (epoch ms) among this session's transcript files
  // (main thread OR subagent) -- level B (design SS3.3). null when there's
  // no transcript at all yet (a freshly opened session, the Stop hook
  // hasn't run even once, OR the session is older than
  // listarSessoesRecentes's scan scope -- a rare case, see comment in
  // classificarEstado).
  mtimeMaisRecenteMs: number | null;
}

export interface ResultadoClassificacao {
  estado: EstadoSessao;
  motivo: MotivoClassificacao;
}

// "Stalled" threshold (level B, design SS3.3), 30 min: deliberately
// DIFFERENT from TOLERANCIA_TIMER_MS (6h, lib/timeEntries.ts) -- here the
// question is "is it working RIGHT NOW?" (a forgotten-window alarm), there
// it's "did they forget to stop the timer?" (a silent hour-tracking cutoff).
// Distinct constants because they answer distinct questions, even though
// both are "how long has it been since X".
export const LIMIAR_TRANSCRIPT_PARADO_MS = 30 * 60 * 1000;

// Boot comparison tolerance (Important 3 from the Task 7 review): 1
// minute. `bootAtual` and `bootAt` are two values ALREADY rounded to the
// minute (calcularBootAtArredondado), measured at DIFFERENT instants
// (spawn vs. the current poll) by different processes -- `os.uptime()`
// returns whole seconds, so there's rounding jitter on the order of 1s
// before the rounding itself. Near a minute boundary, two measurements of
// the SAME boot can round to neighboring minutes. Comparing with `!==`
// makes this flip between "same boot" and "different boot" on every poll,
// with nothing having actually changed -- exactly the class of bug from
// commit 44fb094 (the real clock leaking into a comparison whose result
// should be stable). The right question is "is bootAt EARLIER than the
// current boot?", not "are they different?" -- hence the comparison
// becomes `<` with margin, never `!==`.
const TOLERANCIA_BOOT_MS = 60_000;

// EXACT order (brief Step 2 / design SS3.3), do not swap:
//   (a) encerradaEm filled in -> encerrada
//   (b) no spawnPid OR no bootAt -> indeterminada (a session predating this
//       phase, or the sidecar never captured the PID)
//   (c) bootAtual != recorded bootAt -> indeterminada (a reboot in
//       between: the recorded PID is worthless now, NEVER "encerrada" out
//       of pessimism)
//   (d) identity null or "erro" -> indeterminada (Get-CimInstance
//       unavailable/timeout); identity "negada" -> encerrada (PID vanished,
//       or exists but isn't the same process -- PID recycling, the central
//       finding the v2 review exists to make sure never slips through
//       again)
//   (e) identity "confirmada": mtime recent (within the threshold), OR
//       absent (a new session, no transcript written yet) -> aberta; old
//       mtime -> aberta_parada. Absence of mtime is treated as "no
//       evidence of being stalled" (never as "stalled for a long time" by
//       omission) -- the only case where this errs the wrong way is a
//       session older than listarSessoesRecentes's scan scope (Task 7,
//       ESCOPO_MTIME_MINIMO_DIAS) that still has a live PID with confirmed
//       identity, which would require the machine to have stayed on,
//       without a reboot, for longer than the scan scope -- extremely
//       rare, and documented here on purpose instead of hidden.
export function classificarEstado(
  sessao: SessaoParaClassificar,
  agregado: AgregadoParaLiveness,
  agora: Date
): ResultadoClassificacao {
  if (sessao.encerradaEm !== null) {
    return { estado: "encerrada", motivo: "encerrada_no_banco" };
  }
  if (sessao.spawnPid === null || sessao.bootAt === null) {
    return { estado: "indeterminada", motivo: "sem_spawn_pid_registrado" };
  }
  // (c): "earlier than", not "different from" (Important 3) -- see TOLERANCIA_BOOT_MS.
  if (sessao.bootAtual === null || sessao.bootAt.getTime() < sessao.bootAtual.getTime() - TOLERANCIA_BOOT_MS) {
    return { estado: "indeterminada", motivo: "reboot_invalidou_pid" };
  }
  if (sessao.identidade === null || sessao.identidade === "erro") {
    return { estado: "indeterminada", motivo: "identidade_falhou_ferramenta" };
  }
  if (sessao.identidade === "negada") {
    return { estado: "encerrada", motivo: "identidade_rejeitada" };
  }

  const mtime = agregado.mtimeMaisRecenteMs;
  if (mtime === null) {
    return { estado: "aberta", motivo: "identidade_confirmada_mtime_ausente" };
  }
  if (agora.getTime() - mtime <= LIMIAR_TRANSCRIPT_PARADO_MS) {
    return { estado: "aberta", motivo: "identidade_confirmada_mtime_recente" };
  }
  return { estado: "aberta_parada", motivo: "identidade_confirmada_mtime_antigo" };
}

// ---------------------------------------------------------------------------
// Batch identity confirmation (design SS3.3, v2 review fix): PID existence
// isn't enough, it has to be identity (name + CreationDate).
// ---------------------------------------------------------------------------

export interface CandidatoIdentidade {
  claudeSessionId: string;
  pid: number;
  // Spawn instant (SessaoClaude.spawnedAt) -- compared against the
  // process's real CreationDate, tolerance TOLERANCIA_IDENTIDADE_MS.
  spawnedAt: Date;
}

// 2 min (design SS3.3): `cmd /c start` plus loading powershell.exe take
// seconds, not minutes -- a larger tolerance would accept recycling that
// happened minutes after the original spawn.
const TOLERANCIA_IDENTIDADE_MS = 2 * 60 * 1000;

interface ProcessoWin32 {
  ProcessId?: number;
  Name?: string;
  CreationDate?: string;
}

// Cheap pre-filter (design SS3.3): process.kill(pid, 0) only tests
// EXISTENCE (signal 0 is never actually sent), never decides "confirmada"
// on its own -- it only filters out the cheapest "negada" cases before the
// external call.
//
// Important 1 from the Task 7 review, extracted into its own function
// (testable without powershell.exe, just with hand-picked real PIDs): the
// original catch treated ANY error (including EPERM) as "process dead".
// EPERM means the OPPOSITE -- "the process exists, I just don't have
// permission to signal it" (an elevated process, a system PID, another
// user/session). A real, stable example on this machine:
// `process.kill(4, 0)` (PID 4 = System on Windows) always throws EPERM
// without elevation, never ESRCH -- living proof that "exists but I can't
// signal it" is a DIFFERENT error from "doesn't exist". Only ESRCH (the
// process genuinely doesn't exist) becomes "negada" here; EPERM lets the
// candidate pass through to Get-CimInstance (which decides with
// name+CreationDate, real evidence); any other unexpected code is a
// MEASUREMENT failure, not evidence of death -- "erro", never "negada"
// (Global Constraints: never "encerrada" out of pessimism).
export function avaliarPreFiltroPid(pid: number): "vivo" | "negada" | "erro" {
  try {
    process.kill(pid, 0);
    return "vivo";
  } catch (err) {
    const codigo = (err as NodeJS.ErrnoException)?.code;
    if (codigo === "ESRCH") return "negada";
    if (codigo === "EPERM") return "vivo";
    return "erro";
  }
}

// A single PowerShell call per poll, for ALL candidate PIDs at once (brief
// Step 2), not one per session. Best-effort (Global Constraints): the call
// failing (PowerShell unavailable, timeout) marks ALL pre-filter survivors
// as "erro", never throws.
export async function confirmarIdentidadeProcessos(
  candidatos: CandidatoIdentidade[]
): Promise<Map<string, ResultadoIdentidadeProcesso>> {
  const resultado = new Map<string, ResultadoIdentidadeProcesso>();
  if (candidatos.length === 0) return resultado;

  const vivos: CandidatoIdentidade[] = [];
  for (const candidato of candidatos) {
    const veredito = avaliarPreFiltroPid(candidato.pid);
    if (veredito === "vivo") vivos.push(candidato);
    else resultado.set(candidato.claudeSessionId, veredito);
  }
  if (vivos.length === 0) return resultado;

  // Critical from the Task 7 review: Windows PowerShell 5.1's
  // `ConvertTo-Json` (ALWAYS 5.1 when the invoked executable is
  // `powershell.exe`, never `pwsh`, on this machine) serializes `DateTime`
  // in the legacy "/Date(1787232724026)/" format, which Node's
  // `Date.parse`/`new Date(...)` CANNOT parse (becomes NaN). Instead of
  // trusting the default serializer, the command explicitly converts
  // `CreationDate` to an ISO 8601 string -- `Date.parse` always
  // understands .NET's "o" format.
  const filtro = vivos.map((c) => `ProcessId = ${c.pid}`).join(" OR ");
  const comando = `Get-CimInstance Win32_Process -Filter "${filtro}" | Select-Object ProcessId, Name, @{n='CreationDate';e={$_.CreationDate.ToUniversalTime().ToString('o')}} | ConvertTo-Json -Compress`;

  let saida: string;
  try {
    saida = await new Promise<string>((resolvePromise, rejectPromise) => {
      execFile(
        "powershell.exe",
        ["-NoLogo", "-NoProfile", "-Command", comando],
        { timeout: 5000 },
        (err, stdout) => {
          if (err) rejectPromise(err);
          else resolvePromise(stdout);
        }
      );
    });
  } catch (err) {
    console.error("confirmarIdentidadeProcessos: chamada Get-CimInstance falhou, sessoes ficam indeterminadas", err);
    for (const candidato of vivos) resultado.set(candidato.claudeSessionId, "erro");
    return resultado;
  }

  let processos: ProcessoWin32[];
  try {
    const texto = saida.trim();
    const parseado: unknown = texto === "" ? [] : JSON.parse(texto);
    processos = Array.isArray(parseado) ? (parseado as ProcessoWin32[]) : [parseado as ProcessoWin32];
  } catch (err) {
    console.error("confirmarIdentidadeProcessos: saida do PowerShell nao parseou como JSON", err);
    for (const candidato of vivos) resultado.set(candidato.claudeSessionId, "erro");
    return resultado;
  }

  const porPid = new Map<number, ProcessoWin32>();
  for (const processo of processos) {
    if (typeof processo?.ProcessId === "number") porPid.set(processo.ProcessId, processo);
  }

  for (const candidato of vivos) {
    const processo = porPid.get(candidato.pid);
    resultado.set(
      candidato.claudeSessionId,
      avaliarIdentidadeProcesso(processo, candidato.spawnedAt, TOLERANCIA_IDENTIDADE_MS)
    );
  }

  return resultado;
}

// Extracted from the Task 7 review (Important 4): "raw Get-CimInstance
// response -> verdict" was inline logic inside the loop above, and
// because of that was NEVER exercised by a test (the real integration test
// uses the script's own Node process, which already exits via the `Name
// !== "powershell.exe"` branch before reaching CreationDate parsing --
// exactly how the Critical bug slipped through). Pure and synchronous,
// testable with fixtures, no powershell.exe or real Get-CimInstance needed.
//
// `processo` can be undefined (the PID didn't show up in the batch
// response). `!processo`/wrong name -> "negada" (identity rejected, there's
// positive evidence to the contrary). CreationDate absent or unparseable ->
// "erro" (a MEASUREMENT failure -- Critical from the review: this is NOT
// evidence of death, it can never become "negada"). CreationDate parseable
// but outside the tolerance -> "negada" (recycling: the process exists, the
// name matches, but it was born at a different instant).
export function avaliarIdentidadeProcesso(
  processo: ProcessoWin32 | undefined,
  spawnedAt: Date,
  toleranciaMs: number = TOLERANCIA_IDENTIDADE_MS
): ResultadoIdentidadeProcesso {
  if (!processo || processo.Name !== "powershell.exe") return "negada";
  if (typeof processo.CreationDate !== "string") return "erro";
  const criadoEmMs = Date.parse(processo.CreationDate);
  if (Number.isNaN(criadoEmMs)) return "erro";
  if (Math.abs(criadoEmMs - spawnedAt.getTime()) > toleranciaMs) return "negada";
  return "confirmada";
}

// ---------------------------------------------------------------------------
// "Aguardando aprovacao" (Marco 1 do /sessoes). O hook Notification
// (matcher permission_prompt, _sistema\claude-home\hooks\sidecar-aprovacao.ps1)
// grava hooks\estado\aguardando-aprovacao\<session_id>.json quando a sessao
// pede aprovacao de permissao. NAO e um valor novo de `estado` (isso quebraria
// as colunas do kanban e a maquina de estados pura): e um campo a parte,
// `aguardandoAprovacao`, que convive com o estado de liveness. Sem migration:
// a evidencia vive so no arquivo.
// ---------------------------------------------------------------------------

export interface SidecarAprovacao {
  // `at` gravado pelo hook (ISO); se ausente/invalido, o mtime do arquivo.
  desdeMs: number;
  // mtime do PROPRIO arquivo sidecar: e o relogio que o transcript precisa
  // ultrapassar para o estado sumir.
  mtimeMs: number;
  mensagem: string | null;
  // `transcript_path` que o hook registrou: evidencia de que a sessao seguiu
  // quando a varredura de mtime (janela de 8 dias) nao enxerga a sessao.
  transcriptPath?: string | null;
}

export interface AguardandoAprovacao {
  desde: Date;
  mensagem: string | null;
}

const PADRAO_SESSION_ID_SIDECAR = /^[A-Za-z0-9-]{8,64}$/;

// Mesmo caminho que o hook usa ($PSScriptRoot\estado\aguardando-aprovacao,
// com $PSScriptRoot = <config do claude>\hooks). Sobrescrevivel por env para
// o caso do servidor Next nao herdar CLAUDE_CONFIG_DIR.
export function diretorioSidecarsAprovacao(): string {
  const override = process.env.TAREFAS_SIDECAR_APROVACAO_DIR;
  if (override && override !== "") return override;
  const base = process.env.CLAUDE_CONFIG_DIR && process.env.CLAUDE_CONFIG_DIR !== "" ? process.env.CLAUDE_CONFIG_DIR : join(homedir(), ".claude");
  return join(base, "hooks", "estado", "aguardando-aprovacao");
}

// Sidecar SEM transcript (transcript apagado, ou caminho que nao existe mais):
// sem evidencia de que a sessao seguiu, mas um sidecar com mais de 24 h e
// resto de sessao morta, nao pedido de aprovacao vivo. Decisao do usuário
// (recomendacao registrada, 25/11/2026): esse caso NAO conta como "aguardando".
export const LIMITE_SIDECAR_SEM_TRANSCRIPT_MS = 24 * 60 * 60 * 1000;

// PURA (sem I/O; `agoraMs` e parametro, nunca o relogio do sistema): a sessao
// esta aguardando aprovacao enquanto existir sidecar E o transcript nao tiver
// sido escrito depois dele. Qualquer escrita posterior no transcript (a pessoa
// aprovou/negou e a sessao seguiu) encerra o estado. Sem transcript (mtime
// null): continua aguardando so se o sidecar tiver ate 24 h (idade medida
// pelo mtime do proprio sidecar); mais velho que isso nao conta.
export function avaliarAguardandoAprovacao(
  sidecar: SidecarAprovacao | null,
  mtimeTranscriptMs: number | null,
  agoraMs: number
): AguardandoAprovacao | null {
  if (sidecar === null) return null;
  if (mtimeTranscriptMs !== null) {
    if (mtimeTranscriptMs > sidecar.mtimeMs) return null;
  } else if (agoraMs - sidecar.mtimeMs > LIMITE_SIDECAR_SEM_TRANSCRIPT_MS) {
    return null;
  }
  return { desde: new Date(sidecar.desdeMs), mensagem: sidecar.mensagem };
}

// Best-effort: sidecar ausente, ilegivel ou JSON invalido = null, nunca lanca
// (mesma postura de lerPidDoSidecarBestEffort).
export async function lerSidecarAprovacaoBestEffort(
  claudeSessionId: string,
  diretorio: string = diretorioSidecarsAprovacao()
): Promise<SidecarAprovacao | null> {
  if (!PADRAO_SESSION_ID_SIDECAR.test(claudeSessionId)) return null;
  const caminho = join(diretorio, `${claudeSessionId}.json`);
  try {
    const [conteudo, info] = await Promise.all([readFile(caminho, "utf-8"), stat(caminho)]);
    const bruto: unknown = JSON.parse(conteudo.replace(/^﻿/, ""));
    const obj = (bruto !== null && typeof bruto === "object" ? bruto : {}) as {
      at?: unknown;
      message?: unknown;
      transcript_path?: unknown;
    };
    const atMs = typeof obj.at === "string" ? Date.parse(obj.at) : NaN;
    return {
      desdeMs: Number.isNaN(atMs) ? info.mtimeMs : atMs,
      mtimeMs: info.mtimeMs,
      mensagem: typeof obj.message === "string" && obj.message !== "" ? obj.message : null,
      transcriptPath: typeof obj.transcript_path === "string" && obj.transcript_path !== "" ? obj.transcript_path : null,
    };
  } catch (err) {
    if ((err as NodeJS.ErrnoException)?.code !== "ENOENT") {
      console.error("lerSidecarAprovacaoBestEffort: sidecar ilegivel, ignorado", err);
    }
    return null;
  }
}

// mtime do transcript apontado pelo proprio sidecar (o mesmo que o job usa).
// null = sidecar sem caminho, ou arquivo inexistente/ilegivel.
export async function mtimeTranscriptDoSidecar(sidecar: SidecarAprovacao | null): Promise<number | null> {
  if (sidecar === null || !sidecar.transcriptPath) return null;
  try {
    return (await stat(sidecar.transcriptPath)).mtimeMs;
  } catch {
    return null;
  }
}

// Varredura LEVE para o job (nao usa listarSessoes, que le o transcript de
// todas as sessoes so para calcular consumo e leva minutos): percorre so a
// pasta de sidecars e confere o mtime do transcript que o proprio hook
// registrou (`transcript_path`). Best-effort: pasta ausente = lista vazia.
export interface PendenteAprovacao {
  claudeSessionId: string;
  desde: Date;
  mensagem: string | null;
  cwd: string | null;
}

export async function listarPendentesAprovacao(
  diretorio: string = diretorioSidecarsAprovacao(),
  agora: Date = new Date()
): Promise<PendenteAprovacao[]> {
  let nomes: string[];
  try {
    nomes = await readdir(diretorio);
  } catch {
    return [];
  }
  const pendentes: PendenteAprovacao[] = [];
  for (const nome of nomes) {
    if (!nome.endsWith(".json")) continue;
    const id = nome.slice(0, -".json".length);
    const sidecar = await lerSidecarAprovacaoBestEffort(id, diretorio);
    if (sidecar === null) continue;
    let cwd: string | null = null;
    try {
      const bruto = JSON.parse((await readFile(join(diretorio, nome), "utf-8")).replace(/^﻿/, "")) as { cwd?: unknown };
      if (typeof bruto.cwd === "string" && bruto.cwd !== "") cwd = bruto.cwd;
    } catch {
      // ja validado por lerSidecarAprovacaoBestEffort; corrida de gravacao: ignora
    }
    const aguardando = avaliarAguardandoAprovacao(sidecar, await mtimeTranscriptDoSidecar(sidecar), agora.getTime());
    if (aguardando) pendentes.push({ claudeSessionId: id, desde: aguardando.desde, mensagem: aguardando.mensagem, cwd });
  }
  return pendentes;
}

// ---------------------------------------------------------------------------
// Correlation: SessaoClaude + WorkLog + transcript aggregate (design SS3.4,
// SS4, SS6). Workspace with fallback (design SS6, v2 review fix).
// ---------------------------------------------------------------------------

// Scan scope for mtime/orphan discovery (liveness level B + the "not
// opened by Tarefas" group), same floor as design SS5.4 (7d window + 1 day
// of margin). Known sessions (SessaoClaude) older than this still show up
// in the list (the DB row doesn't disappear), they just don't get a level
// B mtime -- see the comment in classificarEstado about this rare case.
export const ESCOPO_MTIME_MINIMO_DIAS = 8;

// Never an empty string (Global Constraints): an absent workspace is
// always this explicit text, never "".
export const FORA_DOS_WORKSPACES = "fora dos workspaces";

// Resolution order (design SS6, v2 review fix): WorkLog.workspace first
// (already resolved by the MCP process, which has TAREFAS_WORKSPACE_ROOT;
// works today with no configuration needed), resolveWorkspaceFromCwd(cwd)
// as a second attempt (only works if the env var is set in the Next
// process, which today it is NOT), FORA_DOS_WORKSPACES if neither
// resolves.
function resolverWorkspace(cwd: string | null, worklogWorkspace: string | null): string {
  if (worklogWorkspace !== null && worklogWorkspace !== "") return worklogWorkspace;
  if (cwd !== null) {
    const inferido = resolveWorkspaceFromCwd(cwd);
    if (inferido !== null) return inferido;
  }
  return FORA_DOS_WORKSPACES;
}

interface ConsumoSessao {
  tokens: number | null;
  tokensSubagentes: number | null;
  custoUsd: number | null;
  modelosNaoTabelados: string[];
}

// null (never a silent 0) when there's no transcript at all for this
// session yet (design SS3.4: "no turn recorded yet" is the sibling of
// "tokens not measured yet"). custoUsd becomes null when ANY model used in
// the session isn't in the price table (design 4.4: "model not in price
// table" never becomes a guessed cost or a silent partial cost).
function calcularConsumoSessao(leitura: ResultadoLeituraSessao | null): ConsumoSessao {
  if (leitura === null) {
    return { tokens: null, tokensSubagentes: null, custoUsd: null, modelosNaoTabelados: [] };
  }

  const tokens = somaTokens(leitura.tokensPrincipal) + somaTokens(leitura.tokensSubagentes);
  const tokensSubagentes = somaTokens(leitura.tokensSubagentes);

  let somaUsd = 0;
  const modelosNaoTabelados: string[] = [];
  for (const [modelo, uso] of leitura.modelos) {
    const custo = custoUsd(uso, modelo);
    if (custo === null) modelosNaoTabelados.push(modelo);
    else somaUsd += custo.usd;
  }

  // Minor (Task 7 review): `leitura.modelos.size === 0` is a session with
  // an existing transcript but NO assistant turn measured yet (e.g., just
  // the user's initial message) -- design SS3.4 forbids rendering "$0.00"
  // for an absent measurement, so this is null, not 0, for the same reason
  // `modelosNaoTabelados.length > 0` is already null.
  const custoNaoMedido = leitura.modelos.size === 0;

  // Important B (Task 7 review): `somarUso` (lib/transcripts.ts) drops
  // `serviceTier` when combining multiple lines -- every `UsoTokens` inside
  // `leitura.modelos` arrives here with `serviceTier: undefined`, so
  // `custoUsd` (lib/custoTokens.ts) NEVER sees the real tier and would
  // normally return a tabled price, even when the session has a line with
  // a non-standard tier (design 4.2: that's forbidden, "cost not
  // estimable" has to win, never a number computed at the wrong price).
  // `temServiceTierNaoStandard` is the boolean Task 4 already exposed
  // specifically to make up for this loss of information during
  // aggregation -- this module just needed to read it.
  const custoNaoEstimavel =
    custoNaoMedido || modelosNaoTabelados.length > 0 || leitura.temServiceTierNaoStandard;

  return {
    tokens,
    tokensSubagentes,
    custoUsd: custoNaoEstimavel ? null : somaUsd,
    modelosNaoTabelados,
  };
}

export interface SessaoDashboard {
  claudeSessionId: string;
  // true = has a SessaoClaude (the window was opened by the app). false =
  // only shows up in the transcript -- the "not opened by Tarefas" group
  // (design SS6): no task, no window state, just cwd/workspace/consumption.
  origemApp: boolean;
  taskId: string | null;
  tituloJanela: string | null;
  cwd: string | null;
  workspace: string;
  spawnedAt: Date | null;
  encerradaEm: Date | null;
  estado: EstadoSessao | null;
  // Important 2 from the Task 7 review: null only for orphan sessions
  // (origemApp===false), which never go through classificarEstado. Every
  // session with a SessaoClaude has motivo filled in, the same sub-case
  // name classificarEstado used to decide `estado`.
  motivo: MotivoClassificacao | null;
  // /clear caveat (design SS3.5, feature approved 2026-08-22): filled in by
  // the 3rd pass `anotarRessalvaClear` when this row (a SessaoClaude with
  // confirmed identity) has a recent orphan session with the SAME cwd --
  // probably the same window after a /clear. null when not applicable.
  ressalva: string | null;
  // Marco 1: non-null while the session sits on a permission prompt (see
  // avaliarAguardandoAprovacao). Independent of `estado`.
  aguardandoAprovacao: AguardandoAprovacao | null;
  // Important D (Task 7 review): the same `mtimeMaisRecenteMs` already
  // computed internally for `classificarEstado` (liveness level B), now
  // exposed on the row -- without this Task 9 (UI) has NO number to write
  // "stalled for Xh" or the "last turn" column with, only the `motivo`
  // string. null when there's no transcript at all yet (the same honesty
  // as `turnos` below: "no turn recorded yet", never a fabricated date).
  // It's also the evidence the /clear caveat (Important A,
  // `anotarRessalvaClear`) uses to decide recency -- see the comment there.
  ultimoTurnoEm: Date | null;
  // null = "no turn recorded yet" (design SS3.4): the Stop hook only runs
  // at the end of a turn, never 0 as a silent substitute.
  turnos: number | null;
  ultimoTurnoResumo: string | null;
  tokens: number | null;
  tokensSubagentes: number | null;
  custoUsd: number | null;
  modelosNaoTabelados: string[];
}

// Diagnostics for the call (Important 2 from the Task 7 review): "error
// counted in the payload" -- the brief explicitly asked that an
// identity-check failure not stay mute inside the array. Same idiom as
// `linhasDescartadas`/`arquivosComErro` in lib/transcripts.ts: exposed
// counters, never hidden behind a `console.error` that only shows up in the
// server log. Counts only sessions WITH a SessaoClaude (origemApp true) in
// this call -- that's the universe where `motivo` exists.
// Important C (Task 7 review): lib/transcripts.ts already exposed these
// anomaly counters (invalid line, line with no dedup key, a file that
// couldn't be read, a subagent with a mismatched sessionId, a cache gap
// with no breakdown) since Task 4 -- but `lerSessao` was called here only
// for the token totals, and the rest was thrown away at this module's
// boundary. Design SS5.3: "if this number grows, the parser is wrong and
// the user sees it" -- a counter that never leaves lib/transcripts.ts doesn't
// keep that promise. Summed across ALL sessions read in one call (same
// idiom as DiagnosticoSessoes below: a POLL-level aggregate, not per
// individual session).
export interface DiagnosticoAnomaliasTranscript {
  linhasDescartadas: number;
  linhasSemChave: number;
  arquivosComErro: number;
  divergenciasSessionId: number;
  linhasSemQuebraDeCache: number;
  tokensCacheSemQuebra: number;
}

function zeroDiagnosticoAnomalias(): DiagnosticoAnomaliasTranscript {
  return {
    linhasDescartadas: 0,
    linhasSemChave: 0,
    arquivosComErro: 0,
    divergenciasSessionId: 0,
    linhasSemQuebraDeCache: 0,
    tokensCacheSemQuebra: 0,
  };
}

function somarDiagnosticoAnomalias(
  acumulado: DiagnosticoAnomaliasTranscript,
  leitura: ResultadoLeituraSessao
): void {
  acumulado.linhasDescartadas += leitura.linhasDescartadas;
  acumulado.linhasSemChave += leitura.linhasSemChave;
  acumulado.arquivosComErro += leitura.arquivosComErro;
  acumulado.divergenciasSessionId += leitura.divergenciasSessionId;
  acumulado.linhasSemQuebraDeCache += leitura.linhasSemQuebraDeCache;
  acumulado.tokensCacheSemQuebra += leitura.tokensCacheSemQuebra;
}

export interface DiagnosticoSessoes {
  identidadeErro: number;
  identidadeRejeitada: number;
  semSpawnPidRegistrado: number;
  rebootInvalidouPid: number;
  // Important C: aggregate of lib/transcripts.ts's anomaly counters,
  // summed across ALL sessions (known + orphan) read in this call.
  anomaliasTranscript: DiagnosticoAnomaliasTranscript;
  // Task 11 gate finding 3 (2026-09-08): same field as
  // JanelasDeConsumoResultado, here for listarSessoes's universe (affects
  // mtimeMaisRecenteMs of every known session when false).
  raizTranscriptsAcessivel: boolean;
}

export interface ListarSessoesResultado {
  sessoes: SessaoDashboard[];
  diagnostico: DiagnosticoSessoes;
}

export interface ListarSessoesOpts {
  // Reference "now" for classification (Global Constraints: never an
  // internal Date.now()). Defaults to new Date() only for
  // production/manual scripts -- every test passes this explicitly.
  agora?: Date;
  raizTranscripts?: string;
  // Test injection (never needs a real powershell.exe in a unit test):
  // defaults to the real implementation above.
  confirmarIdentidade?: (
    candidatos: CandidatoIdentidade[]
  ) => Promise<Map<string, ResultadoIdentidadeProcesso>>;
  // Test injection (Important 3 from the Task 7 review): the machine's
  // CURRENT boot instant. Default (production/manual scripts): measured
  // for real via calcularBootAtArredondado(Date.now(), uptime()) --
  // exactly as before. A test that needs to exercise the "identity
  // confirmed" branch (branch (e)) passes a FIXED value here, so it isn't
  // coupled to the real clock of the machine running the test (the same
  // lesson from commit 44fb094, now also at the injection point, not just
  // in the comparison).
  bootAtual?: Date;
  // Test injection: where the approval sidecars live. Default:
  // diretorioSidecarsAprovacao().
  diretorioAprovacao?: string;
}

export async function listarSessoes(opts?: ListarSessoesOpts): Promise<ListarSessoesResultado> {
  const agora = opts?.agora ?? new Date();
  const raiz = opts?.raizTranscripts;
  const confirmarIdentidade = opts?.confirmarIdentidade ?? confirmarIdentidadeProcessos;

  await initPrisma();

  const linhas = await prisma.sessaoClaude.findMany({ orderBy: { spawnedAt: "desc" } });

  // Safety net (live finding, 2026-08-26): spawnPid capture at create-time
  // (retries at 1s/2s/5s, route.ts) is best-effort and can, for a reason
  // not yet fully explained, never complete -- a genuinely open session was
  // left with spawnPid null for 275+s in production, only fixed by manual
  // intervention (see the memory
  // tarefas-foco-janela-windows-terminal-conhost for the full account).
  // This poll already runs every 20s (the /sessoes panel calls
  // listarSessoes); instead of only READING spawnPid to classify, it tries
  // to fill it in here when it's missing and the sidecar still exists --
  // the same sidecar route.ts writes, read by the same
  // lerPidDoSidecarBestEffort, just now with a second chance on every poll
  // instead of only in the first few seconds after spawn. Mutates `linha`
  // in memory (not just the DB) so this SAME poll already classifies
  // correctly, without waiting for the next cycle. Best-effort end to end:
  // a missing sidecar (a session with no PID captured for some other
  // reason, or genuinely closed) is a normal result, never throws; only
  // tries for rows presumed open AND still without a spawnPid -- a row
  // that already has a spawnPid is never overwritten here.
  for (const linha of linhas) {
    if (linha.encerradaEm !== null || linha.spawnPid !== null) continue;
    const pid = await lerPidDoSidecarBestEffort(linha.claudeSessionId);
    if (pid === null) continue;
    const bootAt = calcularBootAtArredondado(Date.now(), uptime());
    await registrarSpawnPidBestEffort({ claudeSessionId: linha.claudeSessionId, spawnPid: pid, bootAt });
    linha.spawnPid = pid;
    linha.bootAt = bootAt;
  }

  const worklogsPorSessao = await listWorkLogsBySession();
  const worklogPorSessaoId = new Map(worklogsPorSessao.map((w) => [w.sessionId, w]));

  // CURRENT boot instant: injectable for tests (Important 3), measured for
  // real by default -- it's an OS fact, independent of the fictitious
  // `agora` used for classification/window math (the machine's real boot
  // doesn't change because a test pretends to be on another date).
  const bootAtual = opts?.bootAtual ?? calcularBootAtArredondado(Date.now(), uptime());

  const candidatosIdentidade: CandidatoIdentidade[] = [];
  for (const linha of linhas) {
    if (linha.encerradaEm !== null) continue;
    if (linha.spawnPid === null || linha.bootAt === null) continue;
    // Same tolerance as classificarEstado (Important 3): without this, a
    // session within the rounding tolerance would be excluded from the
    // identity batch HERE (by a strict "!==") and would reach
    // classificarEstado with `identidade: null`, falling into error branch
    // (d) for a reason that doesn't really exist -- no reboot happened, just
    // jitter.
    if (linha.bootAt.getTime() < bootAtual.getTime() - TOLERANCIA_BOOT_MS) continue;
    candidatosIdentidade.push({ claudeSessionId: linha.claudeSessionId, pid: linha.spawnPid, spawnedAt: linha.spawnedAt });
  }
  const identidades =
    candidatosIdentidade.length > 0
      ? await confirmarIdentidade(candidatosIdentidade)
      : new Map<string, ResultadoIdentidadeProcesso>();

  // A single walk through the transcripts serves TWO purposes (design SS3.4
  // reuses Task 4 Step 2): level B mtime for whoever has a SessaoClaude,
  // AND discovery of the "not opened by Tarefas" group (a sessionId in the
  // transcript with no matching row).
  const { sessoes: recentes, raizAcessivel } = await listarSessoesRecentes(ESCOPO_MTIME_MINIMO_DIAS, {
    raiz,
    agoraMs: agora.getTime(),
  });
  const mtimePorSessao = new Map(recentes.map((r) => [r.sessionId, r.mtimeMaisRecenteMs]));
  const sessionIdsConhecidos = new Set(linhas.map((l) => l.claudeSessionId));

  const resultado: SessaoDashboard[] = [];

  // /clear caveat (design SS3.5): needs to know, per KNOWN session, what
  // this call's identity verdict was -- `anotarRessalvaClear` runs after
  // the two loops below, over the already-built array.
  const identidadePorSessaoConhecida = new Map<string, ResultadoIdentidadeProcesso | null>();

  // DiagnosticoSessoes (Important 2): "error counted in the payload".
  const diagnostico: DiagnosticoSessoes = {
    identidadeErro: 0,
    identidadeRejeitada: 0,
    semSpawnPidRegistrado: 0,
    rebootInvalidouPid: 0,
    anomaliasTranscript: zeroDiagnosticoAnomalias(),
    raizTranscriptsAcessivel: raizAcessivel,
  };

  for (const linha of linhas) {
    const worklog = worklogPorSessaoId.get(linha.claudeSessionId) ?? null;
    const turnos = worklog ? worklog.turnos.length : null;
    const ultimoTurnoResumo = worklog && worklog.turnos.length > 0 ? worklog.turnos[0].summary : null;

    const leitura = await lerSessao(linha.claudeSessionId, { raiz });
    const consumo = calcularConsumoSessao(leitura);
    // Important C: adds this read's anomaly counters into the call's
    // diagnostics, before any `continue`/early return.
    if (leitura !== null) somarDiagnosticoAnomalias(diagnostico.anomaliasTranscript, leitura);

    const sessaoParaClassificar: SessaoParaClassificar = {
      encerradaEm: linha.encerradaEm,
      spawnPid: linha.spawnPid,
      bootAt: linha.bootAt,
      bootAtual,
      identidade:
        linha.spawnPid !== null && linha.bootAt !== null
          ? identidades.get(linha.claudeSessionId) ?? null
          : null,
    };
    const mtimeMaisRecenteMs = mtimePorSessao.get(linha.claudeSessionId) ?? null;
    const classificacao = classificarEstado(sessaoParaClassificar, { mtimeMaisRecenteMs }, agora);

    identidadePorSessaoConhecida.set(linha.claudeSessionId, sessaoParaClassificar.identidade);
    switch (classificacao.motivo) {
      case "identidade_falhou_ferramenta":
        diagnostico.identidadeErro++;
        break;
      case "identidade_rejeitada":
        diagnostico.identidadeRejeitada++;
        break;
      case "sem_spawn_pid_registrado":
        diagnostico.semSpawnPidRegistrado++;
        break;
      case "reboot_invalidou_pid":
        diagnostico.rebootInvalidouPid++;
        break;
      default:
        break;
    }

    // Step 3 + resolving the carry-forward (encerrarSessao has no "only if
    // still null" guard -- see report): the filter sits HERE, calling
    // encerrarSessao ONLY when the DB row still had encerradaEm===null at
    // this read. A 2nd detection of the same already-closed session never
    // calls it again, because `linha.encerradaEm` already comes filled in
    // from the DB starting the 2nd time -- the state stays stable and the
    // detected instant doesn't advance on every poll.
    if (linha.encerradaEm === null && classificacao.estado === "encerrada") {
      await encerrarSessao(linha.claudeSessionId, agora);
    }

    const workspace = resolverWorkspace(linha.cwd, worklog?.workspace ?? null);

    // Marco 1: a closed session is never "waiting for approval", whatever a
    // stale sidecar says.
    // Fora da janela de varredura de mtime (sessao > 8 dias) o mtime vem null;
    // cai no transcript_path do sidecar, a mesma evidencia que o job usa.
    let aguardandoAprovacao: AguardandoAprovacao | null = null;
    if (classificacao.estado !== "encerrada") {
      const sidecarAprov = await lerSidecarAprovacaoBestEffort(linha.claudeSessionId, opts?.diretorioAprovacao);
      aguardandoAprovacao = avaliarAguardandoAprovacao(
        sidecarAprov,
        mtimeMaisRecenteMs ?? (await mtimeTranscriptDoSidecar(sidecarAprov)),
        agora.getTime()
      );
    }

    resultado.push({
      claudeSessionId: linha.claudeSessionId,
      origemApp: true,
      taskId: linha.taskId,
      tituloJanela: linha.tituloJanela,
      cwd: linha.cwd,
      workspace,
      spawnedAt: linha.spawnedAt,
      // DETECTION instant (design SS3.3: "detected as closed at", never
      // "closed at" -- nobody measured the real end instant), not the
      // window's real closing instant.
      encerradaEm: linha.encerradaEm ?? (classificacao.estado === "encerrada" ? agora : null),
      estado: classificacao.estado,
      motivo: classificacao.motivo,
      ressalva: null,
      aguardandoAprovacao,
      ultimoTurnoEm: mtimeMaisRecenteMs !== null ? new Date(mtimeMaisRecenteMs) : null,
      turnos,
      ultimoTurnoResumo,
      ...consumo,
    });
  }

  for (const recente of recentes) {
    if (sessionIdsConhecidos.has(recente.sessionId)) continue;

    const worklog = worklogPorSessaoId.get(recente.sessionId) ?? null;
    const turnos = worklog ? worklog.turnos.length : null;
    const ultimoTurnoResumo = worklog && worklog.turnos.length > 0 ? worklog.turnos[0].summary : null;

    const leitura = await lerSessao(recente.sessionId, { raiz });
    const consumo = calcularConsumoSessao(leitura);
    // Important C: same aggregation as the known-sessions loop above -- the
    // "not opened by Tarefas" group also reads the transcript, and its
    // anomalies count toward the same poll-level diagnostics.
    if (leitura !== null) somarDiagnosticoAnomalias(diagnostico.anomaliasTranscript, leitura);
    const cwd = leitura?.cwd ?? worklog?.cwd ?? null;
    const workspace = resolverWorkspace(cwd, worklog?.workspace ?? null);

    resultado.push({
      claudeSessionId: recente.sessionId,
      origemApp: false,
      taskId: null,
      tituloJanela: null,
      cwd,
      workspace,
      spawnedAt: null,
      encerradaEm: null,
      estado: null,
      motivo: null,
      ressalva: null,
      aguardandoAprovacao: avaliarAguardandoAprovacao(
        await lerSidecarAprovacaoBestEffort(recente.sessionId, opts?.diretorioAprovacao),
        recente.mtimeMaisRecenteMs,
        agora.getTime()
      ),
      // recente.mtimeMaisRecenteMs is never null (a SessaoRecente only
      // exists for files that passed listarSessoesRecentes's mtime cutoff).
      ultimoTurnoEm: new Date(recente.mtimeMaisRecenteMs),
      turnos,
      ultimoTurnoResumo,
      ...consumo,
    });
  }

  // /clear caveat (design SS3.5, feature approved 2026-08-22): a 3rd pass,
  // IN MEMORY, over the already-built array -- see the comment on
  // anotarRessalvaClear. Runs last on purpose: it needs the complete array
  // (both halves, known + orphan) and this call's identity map.
  anotarRessalvaClear(resultado, identidadePorSessaoConhecida, agora);

  return { sessoes: resultado, diagnostico };
}

// ---------------------------------------------------------------------------
// /clear caveat (design SS3.5, feature approved by the human 2026-08-22 in
// the Task 7 review): actually implemented now, not just a reserved field.
// Deliberately a SEPARATE step from classificarEstado -- the purity of the
// state machine (a-e) stays untouched, and this is independently testable
// with simple fixtures (an array of SessaoDashboard + an identity map),
// without needing to set up listarSessoes's whole scenario.
// ---------------------------------------------------------------------------

export const RESSALVA_POSSIVEL_CLEAR = "possivelmente a mesma janela apos /clear";

// Same cwd normalization resolveWorkspaceFromCwd (lib/worklog.ts) already
// uses: forward slash -> backslash, lowercase. Reused here (not imported
// from worklog.ts because that one requires a configured WORKSPACE_ROOT,
// which has nothing to do with this comparison) to avoid introducing a
// second path-comparison convention in the same module.
function normalizarCwdParaComparacao(cwd: string): string {
  return cwd.replace(/\//g, "\\").toLowerCase();
}

// Annotates the /clear caveat: for every ORPHAN session (no SessaoClaude)
// whose cwd matches that of a SessaoClaude with "confirmada" identity in
// this call, marks the OLD row (the one with confirmed identity) with the
// caveat, and promotes it from `aberta_parada` -> `aberta` (its own
// transcript went quiet, but the activity continues, it just changed
// sessionId -- "parada" would be a lie). MUTATES the received array
// in-place (the same idiom of "an extra pass over an already-built array"
// the rest of the module avoids doing with unnecessary defensive copies,
// given `resultado` inside listarSessoes never escapes before this call).
//
// Important A (Task 7 review): the original version matched by cwd alone,
// without checking the orphan's own recency at all -- the orphan pool is
// EVERYTHING `listarSessoesRecentes(8 days)` returns, so an orphan whose
// transcript had been quiet for DAYS at the same cwd would stamp the caveat
// on a live row and promote `aberta_parada` -> `aberta`, turning off this
// phase's real alarm (a forgotten window) based on stale evidence. Design
// SS3.5 says "a RECENT orphan session" -- that's what the function checks
// now, with two criteria (both must hold):
//   1. `orfa.ultimoTurnoEm` (Important D) within LIMIAR_TRANSCRIPT_PARADO_MS
//      of `agora` -- the SAME window used in classificarEstado for "is this
//      being worked on right now?".
//   2. `orfa.ultimoTurnoEm` later than the old row's `spawnedAt` -- the
//      orphan needs to be a PLAUSIBLE continuation after that window
//      opened, never something that already existed before it (which
//      wouldn't be "the same window after /clear" at all).
//
// Minor (Task 7 review, thrown in for free here): only rows still
// `aberta_parada` enter the candidate pool -- a row that's already `aberta`
// needs no explanation for the state it already has, and stamping the
// caveat on it is pure noise (a risk design SS3.5 itself already names: too
// predictable an alarm trains the user to ignore the panel).
//
// Accepted and NOT resolved case (design SS3.5, explicit): two different
// `aberta_parada` windows with the SAME cwd, both with a plausible recent
// orphan, produce a false positive here -- there's no available evidence to
// disambiguate, so the function doesn't try; it just doesn't crash or
// misbehave (marks both, if that's the case).
export function anotarRessalvaClear(
  sessoes: SessaoDashboard[],
  identidadePorSessaoConhecida: Map<string, ResultadoIdentidadeProcesso | null>,
  agora: Date
): void {
  const confirmadasPorCwd = new Map<string, SessaoDashboard[]>();
  for (const s of sessoes) {
    if (!s.origemApp || s.cwd === null) continue;
    if (identidadePorSessaoConhecida.get(s.claudeSessionId) !== "confirmada") continue;
    if (s.estado !== "aberta_parada") continue;
    const chave = normalizarCwdParaComparacao(s.cwd);
    const lista = confirmadasPorCwd.get(chave);
    if (lista) lista.push(s);
    else confirmadasPorCwd.set(chave, [s]);
  }
  if (confirmadasPorCwd.size === 0) return;

  for (const orfa of sessoes) {
    if (orfa.origemApp || orfa.cwd === null) continue;
    // Criterion 1: the orphan itself needs RECENT activity -- without this,
    // an old orphan (but still within the 8-day scan scope) would "confirm"
    // a /clear that never happened, based on stale evidence.
    if (orfa.ultimoTurnoEm === null) continue;
    if (agora.getTime() - orfa.ultimoTurnoEm.getTime() > LIMIAR_TRANSCRIPT_PARADO_MS) continue;

    const candidatas = confirmadasPorCwd.get(normalizarCwdParaComparacao(orfa.cwd));
    if (!candidatas) continue;
    for (const alvo of candidatas) {
      // Criterion 2: the orphan needs to be a PLAUSIBLE continuation of the
      // old window -- activity strictly AFTER its spawn, never before
      // (otherwise there's no chronological order to support "the same
      // window after /clear").
      if (alvo.spawnedAt !== null && orfa.ultimoTurnoEm.getTime() <= alvo.spawnedAt.getTime()) continue;
      alvo.ressalva = RESSALVA_POSSIVEL_CLEAR;
      alvo.estado = "aberta";
    }
  }
}

// ---------------------------------------------------------------------------
// 5h/7-day sliding windows (design SS5.4): anchored to full civil
// hours/days, never "168 hours back" -- the label has to tell the truth
// about the quantization (v2 review finding 9).
// ---------------------------------------------------------------------------

const FUSO_UI = "America/Sao_Paulo";

function zeroUso(): UsoTokens {
  return { input: 0, output: 0, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0 };
}

function somarUsoLocal(a: UsoTokens, b: UsoTokens): UsoTokens {
  return {
    input: a.input + b.input,
    output: a.output + b.output,
    cacheRead: a.cacheRead + b.cacheRead,
    cacheWrite5m: a.cacheWrite5m + b.cacheWrite5m,
    cacheWrite1h: a.cacheWrite1h + b.cacheWrite1h,
  };
}

// "YYYY-MM-DD" in the display timezone (America/Sao_Paulo) -- the 7-day
// window's civil-day bucket. Intl with timeZone honors the timezone with
// no new dependency (no date library beyond what's already in
// package.json); locale "en-CA" returns the ISO format directly.
function diaCivil(data: Date): string {
  const partes = new Intl.DateTimeFormat("en-CA", {
    timeZone: FUSO_UI,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).formatToParts(data);
  const mapa = Object.fromEntries(partes.map((p) => [p.type, p.value]));
  return `${mapa.year}-${mapa.month}-${mapa.day}`;
}

function horaERotulo(data: Date): string {
  return new Intl.DateTimeFormat("pt-BR", {
    timeZone: FUSO_UI,
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).format(data);
}

function horaFlorada(data: Date): Date {
  const copia = new Date(data.getTime());
  copia.setUTCMinutes(0, 0, 0);
  return copia;
}

function somarSeIncluido(
  combinado: Map<string, Map<string, UsoTokens>>,
  incluir: (horaMs: number) => boolean
): { total: UsoTokens; porModelo: Map<string, UsoTokens> } {
  let total = zeroUso();
  const porModelo = new Map<string, UsoTokens>();
  for (const [horaIso, porModeloDoBucket] of combinado) {
    const horaMs = Date.parse(horaIso);
    if (Number.isNaN(horaMs) || !incluir(horaMs)) continue;
    for (const [modelo, uso] of porModeloDoBucket) {
      total = somarUsoLocal(total, uso);
      porModelo.set(modelo, somarUsoLocal(porModelo.get(modelo) ?? zeroUso(), uso));
    }
  }
  return { total, porModelo };
}

export interface JanelaConsumo {
  tokens: number;
  // null = "cost not estimable" (some model used in the window isn't in
  // the price table, OR some session that contributed to this window has a
  // non-standard service_tier, Important B below) -- never a silent
  // partial cost.
  custoUsd: number | null;
  modelosNaoTabelados: string[];
  porModelo: Map<string, UsoTokens>;
  // Label deliberately written with the same quantization as the sum
  // (design SS5.4, finding 9): never promises minute-level precision the
  // sum doesn't have.
  rotulo: string;
}

export interface JanelasDeConsumoResultado {
  cincoHoras: JanelaConsumo;
  seteDias: JanelaConsumo;
  // Always true (Step 6/design SS7.5): the fixed "this machine only"
  // footer can't become a boolean someone forgets to set.
  parcial: true;
  dataTabelaPrecos: string;
  // the user's goals (Settings), null by default (design SS7.3): a null goal
  // comes out null here, the UI is what decides not to draw a progress bar.
  meta5hUsd: number | null;
  meta7dUsd: number | null;
  metaTokens5h: number | null;
  // Important C: the same DiagnosticoSessoes.anomaliasTranscript
  // aggregate, summed across all sessions read in this janelasDeConsumo
  // call (the same lerSessao runs here, over a different universe of
  // sessions than listarSessoes's -- see the function's comment).
  anomaliasTranscript: DiagnosticoAnomaliasTranscript;
  // Task 11 gate finding 3 (2026-09-08): false only when
  // ~/.claude/projects's own root couldn't be listed in this call --
  // distinguishes "no recent session" (a real zero) from "couldn't
  // measure".
  raizTranscriptsAcessivel: boolean;
}

// Important B: `temServiceTierNaoStandard` arrives here FROM OUTSIDE
// `total`/`porModelo` (both already went through `somarUsoLocal`, which
// drops the tier just like `somarUso` in lib/transcripts.ts) -- see
// `janelasDeConsumo` for how that boolean is computed per window.
function montarJanelaConsumo(
  total: UsoTokens,
  porModelo: Map<string, UsoTokens>,
  rotulo: string,
  temServiceTierNaoStandard: boolean
): JanelaConsumo {
  let somaUsd = 0;
  const modelosNaoTabelados: string[] = [];
  for (const [modelo, uso] of porModelo) {
    // Task 11 gate finding 1 (2026-09-08): a model with ZERO tokens (e.g.
    // "<synthetic>") can't cost anything, so it doesn't enter the
    // "not tabled" list nor void the window -- without this, a single
    // zero-count model alone knocked "cost not estimable" onto the whole
    // window.
    if (somaTokens(uso) === 0) continue;
    const custo = custoUsd(uso, modelo);
    if (custo === null) modelosNaoTabelados.push(modelo);
    else somaUsd += custo.usd;
  }
  return {
    tokens: somaTokens(total),
    custoUsd: modelosNaoTabelados.length > 0 || temServiceTierNaoStandard ? null : somaUsd,
    modelosNaoTabelados,
    porModelo,
    rotulo,
  };
}

export interface JanelasDeConsumoOpts {
  raizTranscripts?: string;
}

// Sums hourly buckets (Task 4) within [agora-5h, agora] and [agora-7d,
// agora], broken down by model. `agora` is ALWAYS a parameter (never an
// internal Date.now()). Scope pruning (design SS5.4): only scans
// transcripts with a REAL mtime within ESCOPO_MTIME_MINIMO_DIAS -- doesn't
// pay for the entire history.
export async function janelasDeConsumo(
  agora: Date,
  opts?: JanelasDeConsumoOpts
): Promise<JanelasDeConsumoResultado> {
  const raiz = opts?.raizTranscripts;

  const settings = await getSettings();

  const { sessoes: recentes, raizAcessivel } = await listarSessoesRecentes(ESCOPO_MTIME_MINIMO_DIAS, {
    raiz,
    agoraMs: agora.getTime(),
  });

  // Both windows' bounds computed BEFORE the read loop (they only depend
  // on `agora`) -- Important B needs them here to know whether a session
  // with a non-standard service_tier actually CONTRIBUTES to each window,
  // instead of contaminating both just for having been read in this call.
  //
  // 5h: anchored to FULL hours (design SS5.4). "Last 5 hours" at 19:10
  // means the 14h-18h buckets plus the partial ongoing 19h bucket -- 6
  // buckets total, [florada(agora)-5h, florada(agora)] inclusive.
  const fimHoraMs = horaFlorada(agora).getTime();
  const inicioHoraMs = fimHoraMs - 5 * 60 * 60 * 1000;

  // 7 days: anchored to full civil days (America/Sao_Paulo), not 168 hours
  // back (design SS5.4) -- the buckets are per UTC hour, so each one is
  // reclassified into its local civil day before summing.
  const diaHoje = diaCivil(agora);
  const diaLimite = diaCivil(new Date(agora.getTime() - 7 * 24 * 60 * 60 * 1000));

  // Combines porHoraEModelo from ALL sessions in scope (app-opened and
  // orphan alike: consumption is the machine's whole pocket, design
  // SS4/SS7.5), into a single hour->model->usage map.
  const combinado = new Map<string, Map<string, UsoTokens>>();
  // Important B: per window, not per whole session -- a session with a
  // non-standard service_tier only makes a window "cost not estimable" if
  // SOME of its buckets fall INSIDE that specific window.
  let temServiceTierNaoStandard5h = false;
  let temServiceTierNaoStandard7d = false;
  // Important C: aggregate of lib/transcripts.ts's anomaly counters across
  // ALL sessions read in this call (same idiom as
  // DiagnosticoSessoes.anomaliasTranscript in listarSessoes).
  const anomaliasTranscript = zeroDiagnosticoAnomalias();
  for (const recente of recentes) {
    const leitura = await lerSessao(recente.sessionId, { raiz });
    if (leitura === null) continue;
    somarDiagnosticoAnomalias(anomaliasTranscript, leitura);

    let contribui5h = false;
    let contribui7d = false;
    for (const [hora, porModeloDoBucket] of leitura.porHoraEModelo) {
      const horaMs = Date.parse(hora);
      if (!Number.isNaN(horaMs)) {
        if (horaMs >= inicioHoraMs && horaMs <= fimHoraMs) contribui5h = true;
        const dia = diaCivil(new Date(horaMs));
        if (dia >= diaLimite && dia <= diaHoje) contribui7d = true;
      }
      const destino = combinado.get(hora) ?? new Map<string, UsoTokens>();
      for (const [modelo, uso] of porModeloDoBucket) {
        destino.set(modelo, somarUsoLocal(destino.get(modelo) ?? zeroUso(), uso));
      }
      combinado.set(hora, destino);
    }
    if (leitura.temServiceTierNaoStandard) {
      if (contribui5h) temServiceTierNaoStandard5h = true;
      if (contribui7d) temServiceTierNaoStandard7d = true;
    }
  }

  const { total: total5h, porModelo: porModelo5h } = somarSeIncluido(
    combinado,
    (horaMs) => horaMs >= inicioHoraMs && horaMs <= fimHoraMs
  );

  const { total: total7d, porModelo: porModelo7d } = somarSeIncluido(combinado, (horaMs) => {
    const dia = diaCivil(new Date(horaMs));
    return dia >= diaLimite && dia <= diaHoje;
  });

  // Task 11 gate finding 4 (2026-09-08): the "in progress" bucket (the
  // current hour, or today's still-partial day) ALWAYS enters the sum via
  // fimHoraMs/diaHoje above -- that's on purpose, documented in
  // `janelasDeConsumo`'s comment ("6 buckets total"). The label, though,
  // named the SAME bucket twice: once as the interval's endpoint ("at
  // 19:00"), again as "plus the hour in progress" -- as if they were two
  // different buckets. The fix is text-only: the label's endpoint becomes
  // the bucket BEFORE the in-progress one, which is what "plus X in
  // progress" actually adds.
  const fimHoraLabelMs = fimHoraMs - 60 * 60 * 1000;
  const diaAnteriorAHoje = diaCivil(new Date(agora.getTime() - 24 * 60 * 60 * 1000));

  return {
    cincoHoras: montarJanelaConsumo(
      total5h,
      porModelo5h,
      `${horaERotulo(new Date(inicioHoraMs))} as ${horaERotulo(new Date(fimHoraLabelMs))}, mais a hora em curso`,
      temServiceTierNaoStandard5h
    ),
    seteDias: montarJanelaConsumo(
      total7d,
      porModelo7d,
      `${diaLimite} as ${diaAnteriorAHoje}, mais o dia em curso (fuso ${FUSO_UI})`,
      temServiceTierNaoStandard7d
    ),
    parcial: true,
    dataTabelaPrecos: DATA_TABELA_PRECOS,
    meta5hUsd: settings.metaCusto5hUsd,
    meta7dUsd: settings.metaCusto7dUsd,
    metaTokens5h: settings.metaTokens5h,
    anomaliasTranscript,
    // Task 11 gate finding 3: without this, "root inaccessible" and "root
    // OK but no sessions at all" produced the same payload (tokens: 0,
    // custoUsd: 0) -- the UI had no way to tell an absence of measurement
    // apart from a real measurement of zero.
    raizTranscriptsAcessivel: raizAcessivel,
  };
}
