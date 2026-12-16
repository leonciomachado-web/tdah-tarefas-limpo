import { ok, report } from "./test-helpers.ts";
import {
  ehIpPrivadaOuReservadaV4,
  ehIpPrivadaOuReservadaV6,
  ehIpPrivadaOuReservada,
  assertUrlEhSeguraParaFetch,
  UrlInseguraError,
} from "../lib/urlSafety.ts";
import { lerComLimite } from "../lib/icsCache.ts";

// --- IPv4 ---
ok(ehIpPrivadaOuReservadaV4("127.0.0.1"), "127.0.0.1 é loopback");
ok(ehIpPrivadaOuReservadaV4("10.1.2.3"), "10.x é privada");
ok(ehIpPrivadaOuReservadaV4("192.168.1.1"), "192.168.x é privada");
ok(ehIpPrivadaOuReservadaV4("172.16.5.5"), "172.16.x é privada");
ok(ehIpPrivadaOuReservadaV4("172.31.255.255"), "172.31.x (topo da faixa /12) é privada");
ok(!ehIpPrivadaOuReservadaV4("172.32.0.1"), "172.32.x (fora da faixa /12) NÃO é privada");
ok(ehIpPrivadaOuReservadaV4("169.254.169.254"), "169.254.169.254 (metadata de nuvem) é privada");
ok(ehIpPrivadaOuReservadaV4("0.0.0.0"), "0.0.0.0 é reservada");
ok(ehIpPrivadaOuReservadaV4("224.0.0.1"), "224.x (multicast) é reservada");
ok(!ehIpPrivadaOuReservadaV4("8.8.8.8"), "8.8.8.8 NÃO é privada");
ok(!ehIpPrivadaOuReservadaV4("93.184.216.34"), "IP público comum NÃO é privado");

// --- IPv6 ---
ok(ehIpPrivadaOuReservadaV6("::1"), "::1 é loopback");
ok(ehIpPrivadaOuReservadaV6("::"), "':: '(unspecified) é reservado");
ok(ehIpPrivadaOuReservadaV6("fe80::1"), "fe80::/10 (link-local) é privado");
ok(ehIpPrivadaOuReservadaV6("fc00::1"), "fc00::/7 (unique-local) é privado");
ok(ehIpPrivadaOuReservadaV6("fd12:3456::1"), "fd00::/8 (unique-local) é privado");
ok(ehIpPrivadaOuReservadaV6("::ffff:127.0.0.1"), "IPv4 mapeado (loopback) é privado");
ok(!ehIpPrivadaOuReservadaV6("2001:4860:4860::8888"), "endereço público (Google DNS) NÃO é privado");

ok(ehIpPrivadaOuReservada("127.0.0.1"), "dispatcher genérico reconhece v4");
ok(ehIpPrivadaOuReservada("::1"), "dispatcher genérico reconhece v6");

// --- assertUrlEhSeguraParaFetch ---
let lancou = false;
try {
  await assertUrlEhSeguraParaFetch("ftp://example.com/arquivo.ics");
} catch (err) {
  lancou = err instanceof UrlInseguraError;
}
ok(lancou, "protocolo ftp: é rejeitado antes de qualquer DNS");

lancou = false;
try {
  await assertUrlEhSeguraParaFetch("not a url");
} catch (err) {
  lancou = err instanceof UrlInseguraError;
}
ok(lancou, "URL malformada é rejeitada");

lancou = false;
try {
  await assertUrlEhSeguraParaFetch("http://localhost/cal.ics");
} catch (err) {
  lancou = err instanceof UrlInseguraError;
}
ok(lancou, "localhost (resolve pra loopback) é rejeitado — bloqueia SSRF contra o próprio servidor");

lancou = false;
try {
  await assertUrlEhSeguraParaFetch("http://192.168.1.1/cal.ics");
} catch (err) {
  lancou = err instanceof UrlInseguraError;
}
ok(lancou, "IP literal privado é rejeitado sem precisar de DNS pra descobrir isso");

// example.com is public and stable — same network dependency that
// test-ics-cache.ts and test-api-settings-ics.ts already assume.
let passou = true;
try {
  await assertUrlEhSeguraParaFetch("https://example.com/cal.ics");
} catch {
  passou = false;
}
ok(passou, "host público de verdade passa na checagem");

// --- lerComLimite ---
function respostaFake(texto: string, comContentLength: boolean): Response {
  const bytes = new TextEncoder().encode(texto);
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      controller.enqueue(bytes);
      controller.close();
    },
  });
  const headers = new Headers();
  if (comContentLength) headers.set("content-length", String(bytes.byteLength));
  return new Response(stream, { headers });
}

const textoPequeno = "a".repeat(50);
const lido = await lerComLimite(respostaFake(textoPequeno, false), 200);
ok(lido === textoPequeno, "lerComLimite devolve o texto completo quando está dentro do limite");

lancou = false;
try {
  await lerComLimite(respostaFake("a".repeat(500), false), 200);
} catch {
  lancou = true;
}
ok(lancou, "lerComLimite corta (lança) quando o corpo streamado excede o limite");

lancou = false;
try {
  await lerComLimite(respostaFake("a".repeat(500), true), 200);
} catch {
  lancou = true;
}
ok(lancou, "lerComLimite rejeita de cara pelo content-length, sem precisar ler o corpo");

report();
