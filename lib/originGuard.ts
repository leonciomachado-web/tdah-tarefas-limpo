// Localhost anti-CSRF (finding I-1 from the 2026-08-06 audit). The
// `server.mjs` gate (ehLoopback) only looks at the TCP socket's address;
// that blocks another MACHINE on the network, but doesn't block the user's
// OWN browser: a malicious page open on the same machine can fire a
// "blind" POST/PUT/PATCH against this app, because the source socket is
// still 127.0.0.1 in that case too. Origin (with a Referer fallback) is the
// missing signal: it can't be forged by third-party JS on POST/PUT/PATCH,
// even same-origin; confirmed live before writing this.
//
// Deliberately a pure, testable function: it takes already-resolved headers
// (not the whole `req` object), so it doesn't depend on node:http or Next
// in server.mjs; just the essentials needed to decide.
const HOSTS_PERMITIDOS = new Set(["localhost", "127.0.0.1", "[::1]"]);

function pegaHeader(
  headers: Record<string, string | string[] | undefined>,
  nome: string
): string | undefined {
  const valor = headers[nome];
  return Array.isArray(valor) ? valor[0] : valor;
}

// Fail-closed: any ambiguity (no Origin and no Referer, malformed URL,
// unexpected protocol/host/port) results in a block. This is the opposite
// of how the app handles a network failure on the external ICS (there,
// best-effort is the right call because the worst case is "calendar
// missing an event"; here the worst fail-open case would be "CSRF slips
// through unnoticed", so the asymmetry is deliberate.
//
// A deliberately pure core (Origin/Referer already extracted as strings,
// with no dependency on raw headers or the whole `req`/`NextRequest`
// object), shared between `origemPermitida` (server.mjs, plain Node) and
// Next's route handlers (app/api/**/route.ts). Extracted 2026-08-13:
// before, the route handlers composed an "expected" value (full origin)
// from EACH request's Host header; that fixed the real
// `request.nextUrl.origin` bug (see `PORTA_SERVIDOR` below) but opened a
// worse surface, found by the security review: Host wasn't validated
// against HOSTS_PERMITIDOS in that version, so a client controlling both
// Host and Origin (DNS rebinding; a page served from a domain that starts
// resolving to 127.0.0.1 after load) could make the two match each other
// while both were hostile, self-consistent, never blocking. The single
// core validates the hostname against the allowlist AND the port against
// a fixed value, never against what the request itself claims.
function origemValidaParaPorta(origin: string | undefined, referer: string | undefined, portaEsperada: number): boolean {
  // Origin: null happens in a sandboxed iframe and in some redirects;
  // treated the same as absent (falls back to Referer, which will also be
  // missing in those cases, so it still ends up fail-closed either way).
  const bruto = origin && origin !== "null" ? origin : referer;
  if (!bruto) return false;

  let url: URL;
  try {
    url = new URL(bruto);
  } catch {
    return false;
  }

  if (url.protocol !== "http:") return false;
  if (!HOSTS_PERMITIDOS.has(url.hostname)) return false;
  const porta = url.port ? Number(url.port) : 80;
  return porta === portaEsperada;
}

export function origemPermitida(
  headers: Record<string, string | string[] | undefined>,
  portaEsperada: number
): boolean {
  return origemValidaParaPorta(pegaHeader(headers, "origin"), pegaHeader(headers, "referer"), portaEsperada);
}

// The server's real port, resolved exactly once at process startup; the
// same resolution logic `server.mjs` already uses for the real bind
// (`-p <port>` on the command line, else `PORT` from the environment, else
// 3010). server.mjs and Next's route handlers run in the same `process`
// (custom server, a single Node process), so `process.argv` here is
// identical to what server.mjs already read, with no need to duplicate it
// via an env var or import from server.mjs (which would create a circular
// import: server.mjs → next → route.ts → server.mjs). Config fixed at
// boot, not per request; exactly what the security review asked for (see
// the `origemValidaParaPorta` comment above).
//
// Rust project (2026-11-30): behind the Rust front door this process listens
// on an internal port while the browser still talks to the PUBLIC one
// (3010). Same rule as server.mjs: TAREFAS_PORTA_PUBLICA, when set, is the
// port the Origin must match; without it, the real port (as before).
function resolverPortaReal(): number {
  const idx = process.argv.indexOf("-p");
  const real = Number(idx !== -1 ? process.argv[idx + 1] : (process.env.PORT ?? 3010));
  return Number(process.env.TAREFAS_PORTA_PUBLICA ?? real);
}
export const PORTA_SERVIDOR = resolverPortaReal();

// Variant for Next's route handlers (app/api/**/route.ts), extracted from
// the 2026-08-12 audit; before, it lived duplicated as `origemAutorizada`
// inside abrir-claude/route.ts. Takes Origin/Referer already extracted as
// strings (Next's `request.headers.get(...)` returns `string | null`) and
// validates against `PORTA_SERVIDOR`, not against `request.nextUrl.origin`
// (the cause of a real production bug, 2026-08-13: on a custom server with
// no `hostname`/`port` passed to `next({...})`, Next builds the request's
// internal URL with its own DEFAULT, "http://localhost:3000", even with
// the real server listening on a different port; every legitimate POST
// was hitting 403 "untrusted origin" on both routes), and not against an
// "expected" value derived from the per-request Host header (a weaker
// surface, see `origemValidaParaPorta` above).
export function origemAutorizadaNaRota(origin: string | null, referer: string | null): boolean {
  return origemValidaParaPorta(origin ?? undefined, referer ?? undefined, PORTA_SERVIDOR);
}
