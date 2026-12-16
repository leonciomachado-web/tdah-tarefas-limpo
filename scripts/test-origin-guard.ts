import { ok, report } from "./test-helpers.ts";
import { PORTA_SERVIDOR, origemAutorizadaNaRota, origemPermitida } from "../lib/originGuard.ts";

const PORTA = 3010;

// Valid Origin, each host in the allowlist, matching port.
ok(origemPermitida({ origin: "http://localhost:3010" }, PORTA), "Origin http://localhost:3010 é permitido");
ok(origemPermitida({ origin: "http://127.0.0.1:3010" }, PORTA), "Origin http://127.0.0.1:3010 é permitido");
ok(origemPermitida({ origin: "http://[::1]:3010" }, PORTA), "Origin http://[::1]:3010 é permitido");

// Port different from the expected one — same host, still blocked.
ok(!origemPermitida({ origin: "http://localhost:9999" }, PORTA), "Origin com porta diferente é bloqueado");

// Host outside the allowlist.
ok(!origemPermitida({ origin: "http://evil.example.com:3010" }, PORTA), "Origin com host fora da allowlist é bloqueado");

// https protocol — allowlist is http-only (app doesn't use local TLS).
ok(!origemPermitida({ origin: "https://localhost:3010" }, PORTA), "Origin https é bloqueado (allowlist é só http)");

// Falls back to Referer when Origin is absent.
ok(origemPermitida({ referer: "http://localhost:3010/tarefas" }, PORTA), "sem Origin, cai pro Referer válido");
ok(!origemPermitida({ referer: "http://evil.example.com/tarefas" }, PORTA), "sem Origin, Referer inválido é bloqueado");

// Fail-closed: neither Origin nor Referer.
ok(!origemPermitida({}, PORTA), "fail-closed: sem Origin nem Referer, bloqueado");

// Origin: null (sandboxed iframe) — treated the same as absent, fail-closed.
ok(!origemPermitida({ origin: "null" }, PORTA), "Origin: null (iframe sandboxed) é bloqueado");
ok(!origemPermitida({ origin: "null", referer: undefined }, PORTA), "Origin: null sem Referer é bloqueado (fail-closed)");

// Malformed URL — new URL() throws, must turn into a block, not an exception.
ok(!origemPermitida({ origin: "não é uma url" }, PORTA), "Origin malformado não lança — bloqueado");

// Header coming as an array (Node allows multiple values) — uses the first one.
ok(origemPermitida({ origin: ["http://localhost:3010", "http://evil.example.com"] }, PORTA), "Origin como array usa o primeiro valor");

// Implicit port (80) only matches when the expected port is also 80.
ok(!origemPermitida({ origin: "http://localhost" }, PORTA), "Origin sem porta explícita (80 implícito) não bate com porta 3010");
ok(origemPermitida({ origin: "http://localhost" }, 80), "Origin sem porta explícita bate quando a porta esperada é 80");

// origemAutorizadaNaRota + PORTA_SERVIDOR — regression of a production bug
// (2026-08-13): the routes used `request.nextUrl.origin` as the "expected"
// value, which in a custom server with no hostname/port passed to
// `next({...})` comes back hardcoded as "http://localhost:3000" (see the
// comment in lib/originGuard.ts), different from the real port (3010 here);
// every legitimate POST from the browser itself got hit with 403. With no
// `-p`/`PORT` on the test process, PORTA_SERVIDOR falls back to the same
// default (3010) that server.mjs uses.
ok(PORTA_SERVIDOR === 3010, "PORTA_SERVIDOR resolve pro default 3010 sem -p nem PORT no ambiente de teste");

ok(
  origemAutorizadaNaRota(`http://localhost:${PORTA_SERVIDOR}`, null),
  "Origin do navegador na porta real do servidor é autorizado (regressão do bug de produção)"
);
ok(
  !origemAutorizadaNaRota("http://localhost:3000", null),
  "Origin na porta ERRADA (3000, o antigo default hardcoded do Next) continua bloqueado"
);
ok(!origemAutorizadaNaRota("http://evil.example.com", null), "Origin cross-site continua bloqueado");

// Regression of the security finding (2026-08-13) about the discarded
// variant (expected = per-request Host header): under DNS rebinding, the
// attacker controls both Origin and Host; on this route, that would mean
// Origin matching the hostile domain itself. `origemAutorizadaNaRota`
// doesn't use any Host at all, only the fixed HOSTS_PERMITIDOS +
// PORTA_SERVIDOR allowlist, so it doesn't even matter what value the
// attacker "chooses": their hostname is already not in the allowlist.
ok(
  !origemAutorizadaNaRota(`http://attacker.evil.example:${PORTA_SERVIDOR}`, null),
  "DNS rebinding: Origin com hostname fora da allowlist é bloqueado mesmo com a porta certa"
);

report();
