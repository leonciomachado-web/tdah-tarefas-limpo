// Claude Code JSONL transcript parser, with dedup and hourly bucketing.
// Disk only (readline over a stream), never Prisma: see design 2026-08-23 SS4.2.
//
// HARD PRIVACY RULE: this module NEVER reads `message.content`. The
// transcript can contain the user's private work, and the only use of the file
// here is to count tokens, not to read what was said. The fields read, and
// only these, are: type, timestamp, sessionId, cwd, isSidechain, agentId,
// requestId, message.id, message.model, message.usage. If a new field is
// added here, it has to be on this list.

// Central fix (design SS4.2): one API response becomes N `assistant` lines
// in the JSONL (one per thinking/text/tool_use block), and the N lines
// repeat the same `usage`. Summing every assistant line without
// deduplicating inflates the total by 1.75x (measured). Dedup runs by
// `message.id` (fallback `requestId`), per file.
//
// Subagent fix (design SS4.3): subagent turns today live in separate
// `<sessionId>/subagents/agent-*.jsonl` files, each line carrying the
// PARENT session's `sessionId` (not a new id) and `isSidechain: true`. The
// old format (`isSidechain: true` inline in the main file) can still exist
// in older folders and is counted the same way.
//
// Task 11 gate finding 2 (2026-09-08), a CORRECTION of a false premise that
// was written here until this date ("a message.id never appears in both
// formats at the same time"): the turn that DISPATCHES a subagent is
// recorded in the main thread AND, again, in the 1st line of its
// `agent-*.jsonl` -- same `message.id`. Per-file dedup
// (`processarLinhaAssistant`) doesn't catch this, because each file only
// knows about the keys IT has already seen. `lerSessao` (below) is what
// cross-checks `mensagensVistas` ACROSS a session's files after reading all
// of them, and undoes the extra contribution of any repeated key.

import { createReadStream, existsSync, readdirSync, statSync } from "node:fs";
import type { Dirent } from "node:fs";
import { createInterface } from "node:readline";
import { homedir } from "node:os";
import path from "node:path";
import { modeloDeCobranca, type UsoTokens } from "./custoTokens.ts";

export interface AgregadoTranscript {
  // cwd and sessionId are read from the FIRST line (of any type, not just
  // assistant) that has the field, because the first line of the file can
  // be a summary without either field (the "sujo" fixture).
  cwd: string | null;
  // Generic name because the same field (the line's `sessionId`) serves
  // both the main file (where it's the session's own id) and a subagent
  // file (where it's the PARENT session's id, never inferred from the path).
  sessionIdPai: string | null;
  // Key = civil UTC hour truncated, ISO format ("2026-08-10T12:00:00.000Z").
  // Conversion to the user's timezone happens in the UI (same pattern as
  // app/worklog/page.tsx's FORMATADOR_DATA), not here.
  porHora: Map<string, UsoTokens>;
  // Token sum per `message.model`.
  modelos: Map<string, UsoTokens>;
  // SIMULTANEOUS breakdown by hour AND model (civil UTC hour bucket ->
  // model -> usage). Added by Task 7 (lib/sessoes.ts): the 5h/7d sliding
  // window needs the per-model breakdown WITHIN a time slice (design
  // 2026-08-23 SS5.4), and neither `porHora` (model-agnostic) nor `modelos`
  // (time-agnostic) answer that alone -- a session that switches models
  // partway through, with some activity inside the window and some outside,
  // would need this third view to avoid inflating or losing tokens for the
  // wrong model. Strictly ADDITIVE: `porHora` and `modelos` keep their
  // usual meaning (Task 3/4), no existing test depends on this field.
  porHoraEModelo: Map<string, Map<string, UsoTokens>>;
  // Deduplicated turns that are NOT from a subagent (isSidechain
  // absent/false).
  turnos: number;
  // Deduplicated turns that ARE from a subagent (isSidechain === true),
  // whether from an agent-*.jsonl file or the old inline format.
  subagentes: number;
  // Lines that didn't become usable data: invalid JSON, or an assistant
  // line without `message.usage`. Counted, never silently swallowed.
  linhasDescartadas: number;
  // Assistant lines with usage but WITHOUT `message.id` or `requestId`:
  // can't be deduplicated, so the line is counted directly (never
  // discarded).
  linhasSemChave: number;
  // Assistant lines with `usage.cache_creation_input_tokens` (aggregate) >
  // 0 but WITHOUT the `usage.cache_creation` breakdown (absent, or present
  // with both ephemeral_5m/1h sub-fields absent/zero while the aggregate
  // isn't zero). Known gap in older CLI versions: that line's cache-write
  // tokens are left out of the total (we never invent how to split 5m/1h
  // without data), but the gap is exposed here instead of turning into a
  // silent zero.
  linhasSemQuebraDeCache: number;
  // Exact sum of usage.cache_creation_input_tokens on those lines -- how
  // much was left out of `total`, not just the line count. Helps the
  // consumer (Task 7) say "cost underestimated by up to N tokens" instead
  // of just "N lines with a gap".
  tokensCacheSemQuebra: number;
  // Sum of everything (turns + subagents) in this file.
  total: UsoTokens;
  // The slice of `total` that came only from subagent turns (a subset of
  // total, not an additional value).
  totalSubagentes: UsoTokens;
  // At least one line came in with a `service_tier` other than "standard".
  // Signal for the consumer (Task 7): the cost of these lines isn't
  // reliable from the price table (design SS4.2), even if the token counts
  // are correct.
  temServiceTierNaoStandard: boolean;
  // Keys (message.id or requestId) already counted in this file, with each
  // one's exact contribution. Exposed on purpose: Task 4 (incremental
  // cache) needs to know what's already been summed to decide what to read
  // anew in a file that grew -- and since Task 11 gate finding 2
  // (2026-09-08), `lerSessao` also uses this to undo the double count of a
  // key that appears in MORE THAN ONE file of the same session (the turn
  // that dispatches a subagent is recorded in the main thread AND in the
  // 1st line of its agent-*.jsonl, with the SAME message.id -- this
  // module's old premise, that a key never appears in both formats at the
  // same time, was false against real data).
  mensagensVistas: Map<string, InfoMensagem>;
}

export interface InfoMensagem {
  uso: UsoTokens;
  ehSubagente: boolean;
  modelo: string;
  hora: string | null;
}

function usoZero(): UsoTokens {
  return { input: 0, output: 0, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0 };
}

function somarUso(a: UsoTokens, b: UsoTokens): UsoTokens {
  return {
    input: a.input + b.input,
    output: a.output + b.output,
    cacheRead: a.cacheRead + b.cacheRead,
    cacheWrite5m: a.cacheWrite5m + b.cacheWrite5m,
    cacheWrite1h: a.cacheWrite1h + b.cacheWrite1h,
  };
}

// a minus b, field by field. Used in `lerSessao` to remove the subagent
// slice (`ag.totalSubagentes`) from inside `ag.total` for ANY file (design:
// see comment above `lerSessao`) -- never sums raw `ag.total` as "main
// tokens", because `ag.total` includes the subagent slice in any file
// (inline-sidechain mixed into a main file, or a dedicated agent-*.jsonl
// where the difference naturally comes out to zero).
function subtrairUso(a: UsoTokens, b: UsoTokens): UsoTokens {
  return {
    input: a.input - b.input,
    output: a.output - b.output,
    cacheRead: a.cacheRead - b.cacheRead,
    cacheWrite5m: a.cacheWrite5m - b.cacheWrite5m,
    cacheWrite1h: a.cacheWrite1h - b.cacheWrite1h,
  };
}

// Truncates an ISO timestamp to the start of the civil UTC hour. Returns
// null if the timestamp isn't a valid date, so a bad line doesn't break
// bucketing for the rest of the file.
export function bucketHoraUTC(timestampIso: string): string | null {
  const data = new Date(timestampIso);
  if (Number.isNaN(data.getTime())) return null;
  data.setUTCMinutes(0, 0, 0);
  return data.toISOString();
}

function novoAgregado(): AgregadoTranscript {
  return {
    cwd: null,
    sessionIdPai: null,
    porHora: new Map(),
    modelos: new Map(),
    porHoraEModelo: new Map(),
    turnos: 0,
    subagentes: 0,
    linhasDescartadas: 0,
    linhasSemChave: 0,
    linhasSemQuebraDeCache: 0,
    tokensCacheSemQuebra: 0,
    total: usoZero(),
    totalSubagentes: usoZero(),
    temServiceTierNaoStandard: false,
    mensagensVistas: new Map(),
  };
}

// Processes ONE raw JSONL line against an in-progress aggregate, mutating
// `agregado` in place. Extracted from the original body of
// `parseTranscriptStream` (Task 3) without changing any behavior -- just
// `continue` became `return` -- so that Task 4 (incremental tail reading,
// below) can feed the SAME parse/dedup logic line by line starting from
// any offset, without duplicating (or risking diverging from) the
// `message.id` dedup rule.
function processarLinhaAssistant(agregado: AgregadoTranscript, linhaBruta: string): void {
  if (linhaBruta.trim() === "") return; // an empty line isn't an error

  let linha: Record<string, unknown>;
  try {
    const parseado: unknown = JSON.parse(linhaBruta);
    // Valid JSON doesn't guarantee an object: "null", "42", "\"text\"" also
    // parse fine. Treated as discarded, otherwise accessing `.cwd` a few
    // lines below throws (null.cwd) and the parser drops the whole file
    // because of one bad line (would violate "never throws").
    if (parseado === null || typeof parseado !== "object") {
      agregado.linhasDescartadas++;
      return;
    }
    linha = parseado as Record<string, unknown>;
  } catch {
    agregado.linhasDescartadas++;
    return;
  }

  // cwd and sessionId can come from any line type (a file's first line can
  // be a "summary" with neither field).
  if (agregado.cwd === null && typeof linha.cwd === "string") {
    agregado.cwd = linha.cwd;
  }
  if (agregado.sessionIdPai === null && typeof linha.sessionId === "string") {
    agregado.sessionIdPai = linha.sessionId;
  }

  if (linha.type !== "assistant") return; // only an assistant line has token usage

  const message = linha.message as Record<string, unknown> | undefined;
  const usage = message?.usage as Record<string, unknown> | undefined;
  if (!usage) {
    // An assistant line without usage doesn't become usable data. Counted
    // as discarded, not silently swallowed.
    agregado.linhasDescartadas++;
    return;
  }

  const messageId = typeof message?.id === "string" ? message.id : undefined;
  const requestId = typeof linha.requestId === "string" ? linha.requestId : undefined;
  const chave = messageId ?? requestId ?? null;

  if (chave === null) {
    // No message.id and no requestId: no way to know if it's a repeat.
    // Counted directly (never discarded for lack of a key) and the case is
    // exposed. Never enters `mensagensVistas` (there's no key to index by),
    // so it also never takes part in the cross-file dedup that `lerSessao`
    // does on top of this.
    agregado.linhasSemChave++;
  } else if (agregado.mensagensVistas.has(chave)) {
    return; // already counted (the 1.75x fix), within this same file
  }

  const cacheCreation = usage.cache_creation as Record<string, unknown> | undefined;
  const uso: UsoTokens = {
    input: typeof usage.input_tokens === "number" ? usage.input_tokens : 0,
    output: typeof usage.output_tokens === "number" ? usage.output_tokens : 0,
    cacheRead: typeof usage.cache_read_input_tokens === "number" ? usage.cache_read_input_tokens : 0,
    cacheWrite5m:
      typeof cacheCreation?.ephemeral_5m_input_tokens === "number"
        ? cacheCreation.ephemeral_5m_input_tokens
        : 0,
    cacheWrite1h:
      typeof cacheCreation?.ephemeral_1h_input_tokens === "number"
        ? cacheCreation.ephemeral_1h_input_tokens
        : 0,
    serviceTier: typeof usage.service_tier === "string" ? usage.service_tier : undefined,
  };
  if (uso.serviceTier !== undefined && uso.serviceTier !== "standard") {
    agregado.temServiceTierNaoStandard = true;
  }

  // Cache gap with no breakdown: the aggregate says there was a cache
  // write, but neither ephemeral_5m nor ephemeral_1h came filled in
  // (object absent, or present with both zeroed). Doesn't try to guess the
  // 5m/1h split: just flags the gap so Task 4 knows those cache-write
  // tokens are missing from the total, honestly, instead of vanishing as a
  // silent zero.
  const cacheCreationAgregado =
    typeof usage.cache_creation_input_tokens === "number" ? usage.cache_creation_input_tokens : 0;
  if (cacheCreationAgregado > 0 && uso.cacheWrite5m === 0 && uso.cacheWrite1h === 0) {
    agregado.linhasSemQuebraDeCache++;
    agregado.tokensCacheSemQuebra += cacheCreationAgregado;
  }

  const ehSubagente = linha.isSidechain === true;
  if (ehSubagente) {
    agregado.subagentes++;
    agregado.totalSubagentes = somarUso(agregado.totalSubagentes, uso);
  } else {
    agregado.turnos++;
  }
  agregado.total = somarUso(agregado.total, uso);

  // Price tier is decided here, per request, before any summing. A cache write without the
  // 5m/1h breakdown still counts toward the prompt length.
  const tokensDoPrompt = uso.input + uso.cacheRead + Math.max(uso.cacheWrite5m + uso.cacheWrite1h, cacheCreationAgregado);
  const modelo = modeloDeCobranca(typeof message?.model === "string" ? message.model : "desconhecido", tokensDoPrompt);
  agregado.modelos.set(modelo, somarUso(agregado.modelos.get(modelo) ?? usoZero(), uso));

  let hora: string | null = null;
  if (typeof linha.timestamp === "string") {
    hora = bucketHoraUTC(linha.timestamp);
    if (hora !== null) {
      agregado.porHora.set(hora, somarUso(agregado.porHora.get(hora) ?? usoZero(), uso));

      const porModeloNoBucket = agregado.porHoraEModelo.get(hora) ?? new Map<string, UsoTokens>();
      porModeloNoBucket.set(modelo, somarUso(porModeloNoBucket.get(modelo) ?? usoZero(), uso));
      agregado.porHoraEModelo.set(hora, porModeloNoBucket);
    }
  }

  // Only real keys enter the map (a keyless line doesn't take part in the
  // cross-file dedup, see comment above). The info stored here is exactly
  // what was summed above, so `lerSessao` can precisely undo it if the same
  // key shows up again in ANOTHER file of this session (Task 11 gate
  // finding 2).
  if (chave !== null) {
    agregado.mensagensVistas.set(chave, { uso, ehSubagente, modelo, hora });
  }
}

// Reads a whole .jsonl via stream (never readFileSync: 54 MB is the worst
// case measured) and returns the token/turn aggregate, deduplicated by
// `message.id` (fallback `requestId`). Stream errors (file deleted midway,
// permission denied) propagate as a Promise rejection: the caller (Task
// 4/5) decides whether that becomes "no data" at the route level, not this
// module.
export async function parseTranscriptStream(caminhoArquivo: string): Promise<AgregadoTranscript> {
  const agregado = novoAgregado();

  const stream = createReadStream(caminhoArquivo, { encoding: "utf8" });
  // crlfDelay: Infinity treats \r\n as a single line break instead of
  // risking a phantom empty line; it's the value node:readline's docs
  // recommend for consuming a file line by line.
  const rl = createInterface({ input: stream, crlfDelay: Infinity });

  for await (const linhaBruta of rl) {
    processarLinhaAssistant(agregado, linhaBruta);
  }

  return agregado;
}

// ---------------------------------------------------------------------------
// Task 4: file discovery by sessionId (never by cwd) + incremental read
// cache. See design 2026-08-23 SS5.1-SS5.4.
// ---------------------------------------------------------------------------

// Configurable root, same pattern as CLAUDE_EXE_PATH in lib/config.ts: the
// repo is public, so the user's disk path can't be hardcoded. TAREFAS_CLAUDE_PROJECTS_DIR
// overrides it; without it, falls back to Claude Code's real default
// (~/.claude/projects). This is what lets the test point at a temp folder
// instead of touching the user's real data.
export const TAREFAS_CLAUDE_PROJECTS_DIR =
  process.env.TAREFAS_CLAUDE_PROJECTS_DIR ?? path.join(homedir(), ".claude", "projects");

// sessionId comes from the database (Task.workspace/WorkLog), but is still
// used to build a file path. Validating before any path.join costs nothing
// and blocks path traversal via a malformed id (e.g. "../../etc/passwd").
const REGEX_SESSION_ID = /^[0-9a-f-]{36}$/i;

export function sessionIdValido(sessionId: string): boolean {
  return REGEX_SESSION_ID.test(sessionId);
}

interface ArquivoCandidato {
  caminho: string;
  tipo: "principal" | "subagente";
}

// Finds a session's files via TWO globs, never one (fix 4 from the brief):
// `*/<sessionId>.jsonl` (main thread) and `*/<sessionId>/subagents/*.jsonl`
// (its subagents). The project folder name is NEVER derived from `cwd`
// (design SS5.1: the encoding is lossy -- `_` also becomes `-`, and drive
// case varies between folders on the same machine). Here the subagent
// directory name is only used to find CANDIDATES; what confirms the link
// to the requested session is the `sessionId` field inside the line, after
// the file is read (done by the caller, `lerSessao` below).
// DISCOVERY cache (which files exist for a session), separate from the
// CONTENT cache (lerArquivoIncremental above). Measured on 2026-08-23
// against a real ~/.claude/projects (196 candidate sessions in an 8-day
// window, ~60 project folders): without this, a 2nd call to `lerSessao` for
// all 196 sessions -- with EVERY byte of content already cached (0 bytes
// read) -- still took ~1.7-2.1s, because `descobrirArquivos` redoes the walk
// over the ~60 project folders EVERY TIME (existsSync + an attempted
// readdir of subagents in each one, for every session). The bottleneck was
// discovery, not content reading.
//
// FIX (Task 4 review, Important finding): the key is (root, sessionId), so
// a TTL shorter than the panel's poll cycle (20s, see design 6) doesn't
// help at all in the real case -- within one poll, each open session is
// queried ONCE (not repeated within the same poll), so the first version
// (TTL 15s, deliberately SHORTER than the poll) always missed the cache on
// the next poll too, and the measured ~1.7-2.1s was the cost of EVERY poll,
// not just the first. The real benefit only shows up if the TTL is LONGER
// than the poll interval: that way a session (same root+sessionId, still
// open) queried on the next poll hits the discovery cache, and only each
// session's first query pays for the folder walk. Hence 30s (> 20s poll,
// with margin), not 15s.
// 2026-11-21 (task syw6mf): GET /api/sessoes levava ~4 min. Causa medida: a
// descoberta por sessao (descobrirArquivos) faz 2 existsSync em CADA pasta de
// projeto, e a raiz hoje tem ~1100 pastas (eram ~60 em 08/2026) x ~350
// sessoes recentes = ~770 mil stats por chamada, ~60 s, repetidos em
// listarSessoes e de novo em janelasDeConsumo. O conteudo ja vinha do cache
// incremental (2a passada: ~0 bytes lidos). Correcao: UMA varredura da raiz
// monta um indice sessionId -> arquivos, reaproveitado por todas as sessoes
// ate o TTL vencer. Mesmo resultado de descobrirArquivos (mesma ordem:
// pasta por pasta, principal antes dos subagentes).
interface IndiceDescoberta {
  porSessao: Map<string, ArquivoCandidato[]>;
  vistoEm: number;
}
const TTL_DESCOBERTA_MS = 30_000;
// Sessao nao achada no indice: refaz a varredura se o indice tiver mais que
// isto (sessao nova criada depois da varredura), no maximo 1x por janela.
const REFRESCO_MISS_DESCOBERTA_MS = 5_000;
const cacheDescoberta = new Map<string, IndiceDescoberta>();

function construirIndiceDescoberta(raiz: string): Map<string, ArquivoCandidato[]> {
  const porSessao = new Map<string, ArquivoCandidato[]>();
  const adicionar = (sessionId: string, candidato: ArquivoCandidato): void => {
    const chave = sessionId.toLowerCase();
    const lista = porSessao.get(chave);
    if (lista) lista.push(candidato);
    else porSessao.set(chave, [candidato]);
  };

  let pastasDeProjeto: string[];
  try {
    pastasDeProjeto = readdirSync(raiz, { withFileTypes: true })
      .filter((e) => e.isDirectory())
      .map((e) => path.join(raiz, e.name));
  } catch {
    return porSessao; // raiz ausente/sem permissao: best-effort, nada encontrado
  }

  for (const pasta of pastasDeProjeto) {
    let entradas: Dirent[];
    try {
      entradas = readdirSync(pasta, { withFileTypes: true });
    } catch {
      continue;
    }
    // Principais antes dos subagentes dentro da mesma pasta (mesma ordem de descobrirArquivos).
    for (const entrada of entradas) {
      if (!entrada.isFile() || !entrada.name.endsWith(".jsonl")) continue;
      const sessionId = entrada.name.slice(0, -".jsonl".length);
      if (!sessionIdValido(sessionId)) continue;
      adicionar(sessionId, { caminho: path.join(pasta, entrada.name), tipo: "principal" });
    }
    for (const entrada of entradas) {
      if (!entrada.isDirectory() || !sessionIdValido(entrada.name)) continue;
      const subagentsDir = path.join(pasta, entrada.name, "subagents");
      let arquivosSubagente: Dirent[];
      try {
        arquivosSubagente = readdirSync(subagentsDir, { withFileTypes: true }).filter(
          (e) => e.isFile() && e.name.endsWith(".jsonl")
        );
      } catch {
        continue;
      }
      for (const arquivo of arquivosSubagente) {
        adicionar(entrada.name, { caminho: path.join(subagentsDir, arquivo.name), tipo: "subagente" });
      }
    }
  }
  return porSessao;
}

function descobrirArquivosComCache(sessionId: string, raiz: string): ArquivoCandidato[] {
  const agora = Date.now();
  const chaveSessao = sessionId.toLowerCase();
  let indice = cacheDescoberta.get(raiz);
  if (!indice || agora - indice.vistoEm >= TTL_DESCOBERTA_MS) {
    indice = { porSessao: construirIndiceDescoberta(raiz), vistoEm: agora };
    cacheDescoberta.set(raiz, indice);
  }
  let achados = indice.porSessao.get(chaveSessao);
  if (achados === undefined && agora - indice.vistoEm >= REFRESCO_MISS_DESCOBERTA_MS) {
    indice = { porSessao: construirIndiceDescoberta(raiz), vistoEm: agora };
    cacheDescoberta.set(raiz, indice);
    achados = indice.porSessao.get(chaveSessao);
  }
  return achados ?? [];
}

interface EntradaCache {
  size: number;
  mtimeMs: number;
  offset: number; // how far the file has been processed so far (bytes, not chars)
  agregado: AgregadoTranscript;
}

// LRU cap. Measured on 2026-08-23 against this machine's real
// ~/.claude/projects (ad hoc script, numbers in the report/HANDOFF): an
// 8-day window touches 488 .jsonl files (main + agent-*, ~469MB) spread
// across 196 sessions, against the entire history tree (all project
// folders). The brief's original suggestion (200) was calculated over less
// than half the real universe -- it would evict active entries on every 20s
// poll. 800 gave headroom then, but on 2026-11-22 the same 8-day window
// already touched ~714 distinct sessions (plus agent-* files), and listarSessoes
// reads them cyclically (DB rows, then orphans, then janelasDeConsumo): with
// the cap below the working set, LRU evicts every entry just before its reuse
// and each poll re-parses ~all transcripts (/api/sessoes: ~16 s warm). With
// 4000 the warm call fell to ~3 s, heap stayed ~42 MB (measured). Raise again
// if the working set approaches this.
const CACHE_MAX_ENTRADAS = 4000;

// Map preserves insertion order: reinserting a key (delete + set) moves it
// to the end, giving "free" LRU without a dedicated heap/linked list. The
// first item in iteration is always the least recently touched.
const cacheArquivos = new Map<string, EntradaCache>();

function tocarCache(caminho: string, entrada: EntradaCache): void {
  cacheArquivos.delete(caminho);
  cacheArquivos.set(caminho, entrada);
  if (cacheArquivos.size > CACHE_MAX_ENTRADAS) {
    const maisAntiga = cacheArquivos.keys().next().value;
    if (maisAntiga !== undefined) cacheArquivos.delete(maisAntiga);
  }
}

// Clones an aggregate (new Maps/Set, new UsoTokens) before mutating the
// copy while reusing a cache entry (the file "grew"). Without this, an I/O
// error partway through reading the tail would leave the ALREADY-CACHED
// aggregate mutated into a state that doesn't match any known offset (some
// lines counted, offset not advanced) -- the next read would either
// reprocess those lines or lose them, depending on where the offset landed.
// Cloning guarantees an incremental read only "commits" (overwrites the
// cache) if it finishes in full; if it fails, the original cache (valid for
// the previous offset) stays intact.
function clonarAgregado(a: AgregadoTranscript): AgregadoTranscript {
  return {
    cwd: a.cwd,
    sessionIdPai: a.sessionIdPai,
    porHora: new Map(a.porHora),
    modelos: new Map(a.modelos),
    porHoraEModelo: new Map([...a.porHoraEModelo].map(([hora, porModelo]) => [hora, new Map(porModelo)])),
    turnos: a.turnos,
    subagentes: a.subagentes,
    linhasDescartadas: a.linhasDescartadas,
    linhasSemChave: a.linhasSemChave,
    linhasSemQuebraDeCache: a.linhasSemQuebraDeCache,
    tokensCacheSemQuebra: a.tokensCacheSemQuebra,
    total: { ...a.total },
    totalSubagentes: { ...a.totalSubagentes },
    temServiceTierNaoStandard: a.temServiceTierNaoStandard,
    mensagensVistas: new Map(a.mensagensVistas),
  };
}

// Reads the file's tail from `offsetInicial` (bytes) to the end, as a raw
// Buffer (not a string): the on-disk offset is always in bytes, and
// decoding to a UTF-16 string before looking for the line break would
// break the offset arithmetic on any file with a multibyte character (an
// accent, for instance).
async function lerCaudaBruta(caminho: string, offsetInicial: number): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const pedacos: Buffer[] = [];
    const stream = createReadStream(caminho, { start: offsetInicial });
    stream.on("data", (chunk) => pedacos.push(chunk as Buffer));
    stream.on("end", () => resolve(Buffer.concat(pedacos)));
    stream.on("error", reject);
  });
}

// Reads from `offsetInicial` to the end of the file and processes the
// complete lines against `agregado` (mutated in place via
// processarLinhaAssistant -- the same function, same message.id/requestId
// dedup rule, as Task 3's whole-file parser). Design SS5.3: writing happens
// concurrently with the panel reading, so the LAST line can be cut off
// midway (including in the middle of a multibyte UTF-8 character). Rule:
// discard everything after the last `\n` and roll the returned offset back
// to it -- the incomplete line enters the next read whole, never becomes an
// error or a lost line.
async function lerEProcessarCauda(
  caminho: string,
  agregado: AgregadoTranscript,
  offsetInicial: number
): Promise<{ novoOffset: number; bytesLidos: number }> {
  const bruto = await lerCaudaBruta(caminho, offsetInicial);
  if (bruto.length === 0) return { novoOffset: offsetInicial, bytesLidos: 0 };

  const ultimaQuebra = bruto.lastIndexOf(0x0a); // '\n' byte; never appears as a UTF-8 continuation byte
  if (ultimaQuebra === -1) {
    // Not even one complete line yet (write in progress right at the start
    // of the tail). Nothing to process this time; offset doesn't advance.
    return { novoOffset: offsetInicial, bytesLidos: bruto.length };
  }

  const textoCompleto = bruto.subarray(0, ultimaQuebra).toString("utf8");
  for (const linha of textoCompleto.split("\n")) {
    processarLinhaAssistant(agregado, linha);
  }

  return { novoOffset: offsetInicial + ultimaQuebra + 1, bytesLidos: bruto.length };
}

interface ResultadoArquivo {
  agregado: AgregadoTranscript;
  bytesLidos: number;
  releituraCompleta: boolean;
}

// Core of the incremental cache (design SS5.2), keyed per file -- the key
// is the path, not the sessionId, because a session can have N files (main
// + subagents) each with its own lifecycle. Three cases:
//   - unchanged (same size and mtimeMs): return the cache, zero I/O;
//   - grew (size larger, mtimeMs hasn't moved backwards): read only the
//     tail from the stored offset and add the delta to the existing
//     aggregate;
//   - anything else (shrank, or mtime moved backwards, or never seen):
//     not worth guessing -- reread the whole file from scratch.
// Best-effort: a stat or read that fails (file deleted midway, permission
// denied) returns null, never throws -- the caller decides that becomes
// "no data" (never brings the route down).
async function lerArquivoIncremental(caminho: string): Promise<ResultadoArquivo | null> {
  let stat: ReturnType<typeof statSync>;
  try {
    stat = statSync(caminho);
  } catch {
    return null;
  }

  const emCache = cacheArquivos.get(caminho);

  if (emCache && stat.size === emCache.size && stat.mtimeMs === emCache.mtimeMs) {
    tocarCache(caminho, emCache);
    return { agregado: emCache.agregado, bytesLidos: 0, releituraCompleta: false };
  }

  const cresceu = emCache !== undefined && stat.size > emCache.size && stat.mtimeMs >= emCache.mtimeMs;
  const agregado = cresceu ? clonarAgregado(emCache!.agregado) : novoAgregado();
  const offsetInicial = cresceu ? emCache!.offset : 0;

  let resultado: { novoOffset: number; bytesLidos: number };
  try {
    resultado = await lerEProcessarCauda(caminho, agregado, offsetInicial);
  } catch {
    // Failed partway through reading: the previous cache (if any) stays
    // intact -- `agregado` above is a local copy, never committed via
    // tocarCache. Nothing gets corrupted, just returns "no data" this time.
    return null;
  }

  tocarCache(caminho, {
    size: stat.size,
    mtimeMs: stat.mtimeMs,
    offset: resultado.novoOffset,
    agregado,
  });

  return {
    agregado,
    bytesLidos: resultado.bytesLidos,
    releituraCompleta: !cresceu,
  };
}

export interface ResultadoLeituraSessao {
  sessionId: string;
  // cwd of the main thread (a subagent file's could be a worktree, see Task
  // 3 -- doesn't work for this purpose).
  cwd: string | null;
  turnos: number;
  subagentes: number;
  // Design SS4.3/brief Step 2: the UI shows the main x subagent breakdown,
  // and it's the only way the 22.8% regression (subagent discovery = 0)
  // becomes visible in a test. Never collapse the two into a single total
  // here.
  tokensPrincipal: UsoTokens;
  tokensSubagentes: UsoTokens;
  porHora: Map<string, UsoTokens>;
  modelos: Map<string, UsoTokens>;
  // See the comment on AgregadoTranscript.porHoraEModelo (additive, Task 7).
  porHoraEModelo: Map<string, Map<string, UsoTokens>>;
  linhasDescartadas: number;
  linhasSemChave: number;
  linhasSemQuebraDeCache: number;
  tokensCacheSemQuebra: number;
  temServiceTierNaoStandard: boolean;
  // Sum of bytesLidos for this SPECIFIC call, across all of the session's
  // files -- proof that only the tail was read on a reread (design SS5.2).
  bytesLidos: number;
  // true if AT LEAST ONE file of this session needed a full reread in this
  // call (seen for the first time, or the cache was invalidated by
  // shrinking).
  releituraCompleta: boolean;
  // Candidate files that existed but couldn't be read (best-effort
  // stat/I/O). Never brings the call down, just gets exposed.
  arquivosComErro: number;
  // Subagent files whose `sessionId` FROM INSIDE THE LINE didn't match the
  // requested sessionId -- the directory name was only a candidate (SS5.1);
  // when it diverges, the field wins and the file is left out of the
  // aggregate, but the divergence is counted, never swallowed.
  divergenciasSessionId: number;
}

// Reads (with an incremental cache) all of a session's files -- its main
// thread and its subagents -- and returns the combined aggregate. Never
// throws: a session with no files at all (or an invalid sessionId) returns
// null; an I/O error on a specific file becomes a counter, not an
// exception.
export async function lerSessao(
  sessionId: string,
  opts?: { raiz?: string }
): Promise<ResultadoLeituraSessao | null> {
  if (!sessionIdValido(sessionId)) return null;

  const raiz = opts?.raiz ?? TAREFAS_CLAUDE_PROJECTS_DIR;
  const candidatos = descobrirArquivosComCache(sessionId, raiz);
  if (candidatos.length === 0) return null;

  let cwd: string | null = null;
  let turnos = 0;
  let subagentes = 0;
  let tokensPrincipal = usoZero();
  let tokensSubagentes = usoZero();
  const porHora = new Map<string, UsoTokens>();
  const modelos = new Map<string, UsoTokens>();
  const porHoraEModelo = new Map<string, Map<string, UsoTokens>>();
  let linhasDescartadas = 0;
  let linhasSemChave = 0;
  let linhasSemQuebraDeCache = 0;
  let tokensCacheSemQuebra = 0;
  let temServiceTierNaoStandard = false;
  let bytesLidos = 0;
  let releituraCompleta = false;
  let arquivosComErro = 0;
  let divergenciasSessionId = 0;
  // Task 11 gate finding 2 (2026-09-08): keeps every `AgregadoTranscript`
  // read in this call so the cross-file dedup fix can run AFTER the main
  // loop (below) -- see the big comment there for why. Doesn't reread
  // anything new (`lerArquivoIncremental` is already cached), just keeps
  // the reference the loop would otherwise have discarded.
  const agregadosLidos: AgregadoTranscript[] = [];

  for (const candidato of candidatos) {
    const lido = await lerArquivoIncremental(candidato.caminho);
    if (lido === null) {
      arquivosComErro++;
      continue;
    }

    const ag = lido.agregado;

    if (candidato.tipo === "subagente" && ag.sessionIdPai !== sessionId) {
      divergenciasSessionId++;
      continue;
    }

    bytesLidos += lido.bytesLidos;
    if (lido.releituraCompleta) releituraCompleta = true;

    if (cwd === null && candidato.tipo === "principal" && ag.cwd !== null) {
      cwd = ag.cwd;
    }

    // The file's type ("principal" vs "subagente") only decides where
    // `cwd` comes from (above). The main/subagent breakdown of turns and
    // tokens comes from the file's OWN aggregate, never from the file
    // type -- because the old format has `isSidechain: true` mixed INSIDE
    // the main file (design SS4.3, comment at the top of the module).
    // `ag.turnos` is already subagent-free (Task 3), so it's added
    // directly to the main-turn total for ANY file (including a dedicated
    // agent-*.jsonl, where `ag.turnos` naturally comes out to 0).
    // `ag.subagentes`/`ag.totalSubagentes` are read the same way from
    // every file. `tokensPrincipal` uses the DIFFERENCE `ag.total -
    // ag.totalSubagentes` (never raw `ag.total`), because `ag.total`
    // already includes the subagent slice in any file; for a dedicated
    // agent-*.jsonl that difference comes out to zero by construction.
    turnos += ag.turnos;
    tokensPrincipal = somarUso(tokensPrincipal, subtrairUso(ag.total, ag.totalSubagentes));
    subagentes += ag.subagentes;
    tokensSubagentes = somarUso(tokensSubagentes, ag.totalSubagentes);

    linhasDescartadas += ag.linhasDescartadas;
    linhasSemChave += ag.linhasSemChave;
    linhasSemQuebraDeCache += ag.linhasSemQuebraDeCache;
    tokensCacheSemQuebra += ag.tokensCacheSemQuebra;
    if (ag.temServiceTierNaoStandard) temServiceTierNaoStandard = true;

    for (const [hora, uso] of ag.porHora) {
      porHora.set(hora, somarUso(porHora.get(hora) ?? usoZero(), uso));
    }
    for (const [modelo, uso] of ag.modelos) {
      modelos.set(modelo, somarUso(modelos.get(modelo) ?? usoZero(), uso));
    }
    for (const [hora, porModeloDoBucket] of ag.porHoraEModelo) {
      const destino = porHoraEModelo.get(hora) ?? new Map<string, UsoTokens>();
      for (const [modelo, uso] of porModeloDoBucket) {
        destino.set(modelo, somarUso(destino.get(modelo) ?? usoZero(), uso));
      }
      porHoraEModelo.set(hora, destino);
    }

    agregadosLidos.push(ag);
  }

  // Task 11 gate finding 2 (2026-09-08): this module's old premise (comment
  // at the top of the file) was that a dedup key never appears in two files
  // of the same session at the same time -- false against real data. The
  // turn that dispatches a subagent is recorded in the main thread AND in
  // the 1st line of its `agent-*.jsonl`, SAME message.id, and the loop
  // above sums both (each file only dedups against ITSELF). Here, after
  // every file has already contributed, cross-checks keys across files: any
  // key that showed up in more than one `agregadosLidos[i].mensagensVistas`
  // had its contribution summed 2x (or more), and only one of them is
  // undone per extra occurrence -- preferring to KEEP the non-subagent
  // occurrence (that's the turn's real nature as a dispatch; the copy
  // inside the subagent file is the wrong one, measured: "still attributed
  // to 'subagent' when it's the parent's").
  const canonicaPorChave = new Map<string, InfoMensagem>();
  for (const ag of agregadosLidos) {
    for (const [chave, info] of ag.mensagensVistas) {
      const atual = canonicaPorChave.get(chave);
      if (atual === undefined) {
        canonicaPorChave.set(chave, info);
        continue;
      }
      const manter = atual.ehSubagente && !info.ehSubagente ? info : atual;
      const descartar = manter === atual ? info : atual;
      desfazerContribuicaoDuplicada(descartar);
      canonicaPorChave.set(chave, manter);
    }
  }

  function desfazerContribuicaoDuplicada(info: InfoMensagem): void {
    if (info.ehSubagente) {
      tokensSubagentes = subtrairUso(tokensSubagentes, info.uso);
      subagentes--;
    } else {
      tokensPrincipal = subtrairUso(tokensPrincipal, info.uso);
      turnos--;
    }
    const atualModelo = modelos.get(info.modelo);
    if (atualModelo !== undefined) modelos.set(info.modelo, subtrairUso(atualModelo, info.uso));
    if (info.hora !== null) {
      const atualHora = porHora.get(info.hora);
      if (atualHora !== undefined) porHora.set(info.hora, subtrairUso(atualHora, info.uso));
      const porModeloNoBucket = porHoraEModelo.get(info.hora);
      const atualModeloNoBucket = porModeloNoBucket?.get(info.modelo);
      if (porModeloNoBucket !== undefined && atualModeloNoBucket !== undefined) {
        porModeloNoBucket.set(info.modelo, subtrairUso(atualModeloNoBucket, info.uso));
      }
    }
  }

  return {
    sessionId,
    cwd,
    turnos,
    subagentes,
    tokensPrincipal,
    tokensSubagentes,
    porHora,
    modelos,
    porHoraEModelo,
    linhasDescartadas,
    linhasSemChave,
    linhasSemQuebraDeCache,
    tokensCacheSemQuebra,
    temServiceTierNaoStandard,
    bytesLidos,
    releituraCompleta,
    arquivosComErro,
    divergenciasSessionId,
  };
}

export interface SessaoRecente {
  sessionId: string;
  mtimeMaisRecenteMs: number;
}

export interface ResultadoSessoesRecentes {
  sessoes: SessaoRecente[];
  // Task 11 gate finding 3 (2026-09-08): an inaccessible root is the ONLY
  // failure that brings down the entire scan at once (see the comment in
  // the catch below). Without this field, the caller can't distinguish
  // "root OK, no recent sessions" (genuinely 0 tokens) from "couldn't even
  // look at the root" (0 tokens that's actually an absence of
  // measurement) -- both cases produced the same `[]` before this change.
  raizAcessivel: boolean;
}

// Filters by mtime BEFORE opening any file (design SS5.4: scope pruning so
// we don't pay for the whole history for a window of days). The filter
// applies per FILE, main or agent-*: a subagent idle for more than `dias`
// is left out even if the same session's main thread is recent (and vice
// versa) -- each file's spend happened when it happened, and bucketing by
// session mtime (instead of by file) would inflate the window with old
// spend. Returns candidates only (sessionId from the file/folder name);
// confirming each subagent's real link is `lerSessao`'s job, which already
// does that by reading the field inside the line.
export async function listarSessoesRecentes(
  dias: number,
  opts?: { raiz?: string; agoraMs?: number }
): Promise<ResultadoSessoesRecentes> {
  const raiz = opts?.raiz ?? TAREFAS_CLAUDE_PROJECTS_DIR;
  const agoraMs = opts?.agoraMs ?? Date.now();
  const corteMs = agoraMs - dias * 24 * 60 * 60 * 1000;

  const maisRecentePorSessao = new Map<string, number>();

  const registrarMtime = (sessionId: string, mtimeMs: number): void => {
    if (mtimeMs < corteMs) return; // outside the window: filtered before reading any content
    const atual = maisRecentePorSessao.get(sessionId);
    if (atual === undefined || mtimeMs > atual) maisRecentePorSessao.set(sessionId, mtimeMs);
  };
  const montarResultado = (): ResultadoSessoesRecentes => ({
    sessoes: [...maisRecentePorSessao.entries()]
      .map(([sessionId, mtimeMaisRecenteMs]) => ({ sessionId, mtimeMaisRecenteMs }))
      .sort((a, b) => b.mtimeMaisRecenteMs - a.mtimeMaisRecenteMs),
    raizAcessivel: true,
  });

  // 2026-11-30: cache da VARREDURA (ver CACHE_VARREDURA_MS). Com a varredura
  // ainda valida, so os arquivos que estavam dentro da janela ganham stat novo:
  // o mtime de uma sessao ativa continua exato. Arquivo apagado sai na hora
  // (stat falha); arquivo novo, ou antigo que voltou a ser escrito, entra em
  // ate CACHE_VARREDURA_MS.
  const emCache = cacheVarredura.get(raiz);
  if (emCache && Date.now() - emCache.vistoEm < CACHE_VARREDURA_MS) {
    for (const arquivo of emCache.arquivos) {
      if (arquivo.mtimeMs < corteMs) continue;
      try {
        arquivo.mtimeMs = statSync(arquivo.caminho).mtimeMs;
      } catch {
        continue;
      }
      registrarMtime(arquivo.sessionId, arquivo.mtimeMs);
    }
    return montarResultado();
  }

  const arquivosVistos: ArquivoVarrido[] = [];
  const registrarSeRecente = (sessionId: string, caminho: string): void => {
    let stat: ReturnType<typeof statSync>;
    try {
      stat = statSync(caminho);
    } catch {
      return;
    }
    arquivosVistos.push({ sessionId, caminho, mtimeMs: stat.mtimeMs });
    registrarMtime(sessionId, stat.mtimeMs);
  };

  let pastasDeProjeto: string[];
  try {
    pastasDeProjeto = readdirSync(raiz, { withFileTypes: true })
      .filter((e) => e.isDirectory())
      .map((e) => path.join(raiz, e.name));
  } catch (err) {
    // Best-effort like everything else (the route can never go down
    // because of this), but NOT silent: this is the root of the entire
    // scan, and failing here brings down ALL sessions at once -- the panel
    // ends up showing a zeroed consumption window that looks like a
    // measurement. Errors per file or per project folder (below) stay
    // without a log on purpose: those are isolated and already have their
    // own counter (`arquivosComErro` in lerSessao), while this one is
    // global and has none.
    console.error(`listarSessoesRecentes: nao foi possivel listar a raiz de transcripts (${raiz})`, err);
    return { sessoes: [], raizAcessivel: false };
  }

  for (const pasta of pastasDeProjeto) {
    let entradas: Dirent[];
    try {
      entradas = readdirSync(pasta, { withFileTypes: true });
    } catch {
      continue;
    }

    for (const entrada of entradas) {
      if (entrada.isFile() && entrada.name.endsWith(".jsonl")) {
        const sessionId = entrada.name.slice(0, -".jsonl".length);
        if (!sessionIdValido(sessionId)) continue; // some other .jsonl, not a session transcript
        registrarSeRecente(sessionId, path.join(pasta, entrada.name));
        continue;
      }

      if (entrada.isDirectory() && sessionIdValido(entrada.name)) {
        const subagentsDir = path.join(pasta, entrada.name, "subagents");
        let arquivosSubagente: Dirent[];
        try {
          arquivosSubagente = readdirSync(subagentsDir, { withFileTypes: true }).filter(
            (e) => e.isFile() && e.name.endsWith(".jsonl")
          );
        } catch {
          continue;
        }
        for (const arquivo of arquivosSubagente) {
          registrarSeRecente(entrada.name, path.join(subagentsDir, arquivo.name));
        }
      }
    }
  }

  cacheVarredura.set(raiz, { arquivos: arquivosVistos, vistoEm: Date.now() });
  return montarResultado();
}

// 2026-11-30: GET /api/sessoes quente levava ~3,1 s, 63% em statSync/readdirSync
// desta varredura (1.148 pastas, 6.945 .jsonl), refeita a cada chamada e duas
// vezes por requisicao (listarSessoes e janelasDeConsumo). Medicao:
// docs/rust-anything-2026-11-30/README.md, parte 3. 30 s pelo mesmo motivo do
// TTL_DESCOBERTA_MS: maior que o poll de 20 s do painel. Chave so pela raiz:
// chamadas com `dias` diferentes reaproveitam a mesma varredura.
interface ArquivoVarrido {
  sessionId: string;
  caminho: string;
  mtimeMs: number;
}
const CACHE_VARREDURA_MS = 30_000;
const cacheVarredura = new Map<string, { arquivos: ArquivoVarrido[]; vistoEm: number }>();

// Exposed for testing (brief Step 7): allows clearing the incremental read
// cache (content/offset per file) between measurement scenarios without
// restarting the process. Does NOT affect the discovery cache
// (`cacheDescoberta`, TTL_DESCOBERTA_MS) -- see
// `limparCacheDescobertaTranscripts` below for that one. A test/measurement
// that creates a new file mid-run and only calls this function can still
// see the OLD candidate list (cached discovery), which looks flaky but is
// just the two caches having different scopes -- hence the explicit
// distinction in each function's name, instead of one function that clears
// "everything" without saying what "everything" is.
export function limparCacheTranscripts(): void {
  cacheArquivos.clear();
}

// Clears the DISCOVERY cache (which files exist for a sessionId,
// `cacheDescoberta` above, TTL_DESCOBERTA_MS). Separate from
// `limparCacheTranscripts` (which only clears the content cache) because
// the two have different lifecycles: a test that creates a new file
// mid-run needs to invalidate THIS cache for `descobrirArquivosComCache` to
// see the new file before the TTL expires on its own.
export function limparCacheDescobertaTranscripts(): void {
  cacheDescoberta.clear();
  // A varredura de listarSessoesRecentes tambem e "quais arquivos existem":
  // mesmo ciclo de vida, limpa junto (teste que cria arquivo no meio da execucao).
  cacheVarredura.clear();
}

// Shortcut to clear both caches at once (content + discovery) -- for test
// setup/teardown that doesn't need to know the distinction above, it just
// wants to "start from zero" with a guarantee of not forgetting either one.
export function limparTodosCachesTranscripts(): void {
  limparCacheTranscripts();
  limparCacheDescobertaTranscripts();
}
