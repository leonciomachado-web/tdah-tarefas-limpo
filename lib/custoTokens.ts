// Per-model price table and estimated-cost arithmetic.
// Zero I/O, zero Prisma, zero network: a pure module, just numbers.
//
// Table cutoff date: see DATA_TABELA_PRECOS below (design, section 4.4).
// Prices checked on 2026-12-23 against the raw text of the official pricing page
// (platform.claude.com/docs/en/about-claude/pricing). Claude Sonnet 5 at
// US$2/US$10 per MTok (in/out) is now the standard price: the page states that
// the increase scheduled for 2026-09-01 will not occur.
//
// Hard rule: a model missing from this table returns `null` from custoUsd,
// never a guessed price (design 4.4: "an unknown model is never guessed").
export const DATA_TABELA_PRECOS = "2026-12-23";

export interface UsoTokens {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite5m: number;
  cacheWrite1h: number;
  // Step 4 decision (option b): the service tier lives here, alongside the
  // rest of token usage, because "is this convertible to money?" is a
  // pricing question (design 4.2/4.4), not a counting one. Absent
  // (undefined) is treated as "standard" (the behavior observed in 100% of
  // measured rows). Present and different from "standard": custoUsd
  // returns null, because the tabled price doesn't apply to that tier.
  serviceTier?: string;
}

export interface PrecoModelo {
  inUsdPorMTok: number;
  outUsdPorMTok: number;
  // Cache-hit multiplier over the input price, only when it differs from the
  // default MULT_CACHE.read (0.1x). Official pricing page: 0.05x on Claude Opus
  // and Sonnet 5.5 and 5.6, 0.025x on Claude Fable 5.1 and 5.2.
  multCacheRead?: number;
}

// Prices in USD per million tokens (MTok), design section 4.4.
// Keys in message.model's real format (hyphen, never a dot): confirmed
// against a real transcript on this machine ("claude-opus-4-7") and against
// Anthropic's official model id table. "claude-opus-4.6" etc. with a dot
// never appears in real usage; that would have made every Opus
// 4.6/4.7/4.8 and Haiku 4.5 session silently fall into "model not tabled".
export const PRECOS: Record<string, PrecoModelo> = {
  "claude-sonnet-5": { inUsdPorMTok: 2, outUsdPorMTok: 10 },
  "claude-sonnet-5-5": { inUsdPorMTok: 2, outUsdPorMTok: 10, multCacheRead: 0.05 },
  "claude-sonnet-5-6": { inUsdPorMTok: 2, outUsdPorMTok: 10, multCacheRead: 0.05 },
  "claude-opus-5": { inUsdPorMTok: 5, outUsdPorMTok: 25 },
  "claude-opus-5-5": { inUsdPorMTok: 4, outUsdPorMTok: 20, multCacheRead: 0.05 },
  "claude-opus-5-6": { inUsdPorMTok: 4, outUsdPorMTok: 20, multCacheRead: 0.05 },
  "claude-opus-4-6": { inUsdPorMTok: 5, outUsdPorMTok: 25 },
  "claude-opus-4-7": { inUsdPorMTok: 5, outUsdPorMTok: 25 },
  "claude-opus-4-8": { inUsdPorMTok: 5, outUsdPorMTok: 25 },
  "claude-haiku-4-5": { inUsdPorMTok: 1, outUsdPorMTok: 5 },
  "claude-fable-5": { inUsdPorMTok: 10, outUsdPorMTok: 50 },
  "claude-fable-5-1": { inUsdPorMTok: 10, outUsdPorMTok: 50, multCacheRead: 0.025 },
  "claude-fable-5-2": { inUsdPorMTok: 8, outUsdPorMTok: 40, multCacheRead: 0.025 },
  // Claude Haiku 5.5 is priced by prompt length, request by request. Usage reaches this
  // module already summed, so the transcript parser splits it beforehand: requests over
  // 100k prompt tokens are accumulated under the " (>100k)" key (see modeloDeCobranca).
  "claude-haiku-5-5": { inUsdPorMTok: 0.1, outUsdPorMTok: 0.5 },
  "claude-haiku-5-5 (>100k)": { inUsdPorMTok: 0.5, outUsdPorMTok: 2.5 },
};

// Snapshot-date suffix (design 4.4, finding 1 from the Task 11 gate,
// 2026-09-08): Anthropic sometimes versions the model id with an 8-digit
// date at the end (e.g. "claude-haiku-4-5-20251001"), same price as the
// base model. Only the DATE suffix is stripped here; a version suffix
// (e.g. "-1" in "claude-fable-5-1") still requires its own table entry,
// since it may be a genuinely different model.
const SUFIXO_DATA_SNAPSHOT = /-\d{8}$/;

function normalizarModeloParaLookup(modelo: string): string {
  return modelo.replace(SUFIXO_DATA_SNAPSHOT, "");
}

// Long-prompt tier. Official pricing page, "Long context pricing": a request whose prompt is
// over 100,000 tokens pays higher prices; the prompt length counts all input tokens,
// including cache reads and cache writes; each request is priced on its own.
export const CORTE_PROMPT_LONGO = 100_000;
const SUFIXO_PROMPT_LONGO = " (>100k)";
const MODELOS_COM_FAIXA_LONGA = new Set(["claude-haiku-5-5"]);

// Key under which ONE request's usage must be accumulated. `tokensDoPrompt` is the prompt
// size of that single request, never a sum over several requests.
export function modeloDeCobranca(modelo: string, tokensDoPrompt: number): string {
  if (tokensDoPrompt <= CORTE_PROMPT_LONGO) return modelo;
  const base = normalizarModeloParaLookup(modelo);
  return MODELOS_COM_FAIXA_LONGA.has(base) ? base + SUFIXO_PROMPT_LONGO : modelo;
}

// Cache multipliers over the model's input price (design 4.4).
export const MULT_CACHE = {
  read: 0.1,
  write5m: 1.25,
  write1h: 2.0,
} as const;

export function somaTokens(uso: UsoTokens): number {
  return uso.input + uso.output + uso.cacheRead + uso.cacheWrite5m + uso.cacheWrite1h;
}

export interface CustoUsd {
  usd: number;
  modelo: string;
}

export function custoUsd(uso: UsoTokens, modelo: string): CustoUsd | null {
  if (uso.serviceTier !== undefined && uso.serviceTier !== "standard") return null;

  const preco = PRECOS[modelo] ?? PRECOS[normalizarModeloParaLookup(modelo)];
  if (!preco) return null;

  const multCacheRead = preco.multCacheRead ?? MULT_CACHE.read;
  const precoInputEfetivo =
    uso.input * preco.inUsdPorMTok +
    uso.cacheRead * preco.inUsdPorMTok * multCacheRead +
    uso.cacheWrite5m * preco.inUsdPorMTok * MULT_CACHE.write5m +
    uso.cacheWrite1h * preco.inUsdPorMTok * MULT_CACHE.write1h;
  const precoOutput = uso.output * preco.outUsdPorMTok;

  const usd = (precoInputEfetivo + precoOutput) / 1_000_000;
  return { usd, modelo };
}
