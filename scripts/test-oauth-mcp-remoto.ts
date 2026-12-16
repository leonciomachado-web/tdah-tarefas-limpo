// Teste do OAuth do conector remoto (etapa 4), tudo em localhost, SEM Google de verdade e SEM banco de tarefas.
// A identidade é falsa e o relógio é injetado; os dados das tarefas também são falsos. O armazém de OAuth é um
// arquivo SQLite temporário, apagado no fim. O teste com conta Google real depende da etapa 5 (é do usuário).
import { createHash, randomBytes } from "node:crypto";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { ok, report } from "./test-helpers.ts";
import { lerConfig, lerConfigAuth, REDIRECT_CLAUDE } from "../mcp-remoto/config.ts";
import { Armazem } from "../mcp-remoto/oauth/armazem.ts";
import { gerarCliente } from "../mcp-remoto/oauth/cliente.ts";
import { conferirIdToken, type Identidade, type IdentidadeConfirmada } from "../mcp-remoto/oauth/identidade.ts";
import { ProvedorOAuth } from "../mcp-remoto/oauth/provedor.ts";
import type { Dados } from "../mcp-remoto/projecao.ts";
import { criarApp } from "../mcp-remoto/servidor.ts";

const EMAIL = "dono@exemplo.invalid";
const REDIRECT_LOOPBACK = "http://localhost:9999/cb"; // só em teste (o index.ts nunca o registra)
const dadosFalsos: Dados = {
  listarTarefas: async () => ({ total: 0, tarefas: [], cursores: [], restantes: 0 }),
  verTarefa: async () => null,
  listarObjetivos: async () => [],
};

const pastas: string[] = [];
const servidores: Array<{ close: () => void }> = [];
const armazens: Armazem[] = [];
let agora = Math.floor(Date.now() / 1000);
let maiorMs = 0;

// Google falso: o teste "libera" um código com a identidade desejada; o nonce enviado precisa voltar igual.
class GoogleFalso implements Identidade {
  nonces = new Map<string, string>(); // estado -> nonce
  liberados = new Map<string, IdentidadeConfirmada | "erro">(); // codigo -> identidade
  urlDeLogin(estado: string, nonce: string): string {
    this.nonces.set(estado, nonce);
    return `https://google.invalid/auth?state=${encodeURIComponent(estado)}&nonce=${encodeURIComponent(nonce)}`;
  }
  async confirmar(codigo: string, nonce: string): Promise<IdentidadeConfirmada> {
    const id = this.liberados.get(codigo);
    if (!id || id === "erro") throw new Error("falha simulada");
    if (![...this.nonces.values()].includes(nonce)) throw new Error("nonce desconhecido");
    return id;
  }
}

interface Ambiente {
  base: string;
  porta: number;
  armazem: Armazem;
  google: GoogleFalso;
  clientId: string;
  segredo: string;
  urlRecurso: string;
}

let proxima = 3041;
async function levantar(): Promise<Ambiente> {
  const porta = proxima++;
  const dir = mkdtempSync(path.join(os.tmpdir(), "mcp-oauth-teste-"));
  pastas.push(dir);
  const armazem = new Armazem(path.join(dir, "oauth.db"), () => agora);
  armazens.push(armazem);
  const { clientId, segredo } = gerarCliente(armazem);
  const google = new GoogleFalso();
  const config = lerConfig({ TAREFAS_REMOTO_PORT: String(porta) });
  const auth = lerConfigAuth({ TAREFAS_REMOTO_EMAIL_PERMITIDO: EMAIL, TAREFAS_REMOTO_DADOS: dir, TAREFAS_REMOTO_PORT: String(porta) }, porta);
  const provedor = new ProvedorOAuth({
    armazem,
    identidade: google,
    urlRecurso: auth.urlRecurso,
    redirectUris: [REDIRECT_CLAUDE, REDIRECT_LOOPBACK],
    emailPermitido: EMAIL,
  });
  const app = criarApp(dadosFalsos, config, provedor, { urlPublica: auth.urlPublica, urlRecurso: auth.urlRecurso });
  await new Promise<void>((resolve) => {
    const srv = app.listen(porta, "127.0.0.1", () => resolve());
    servidores.push(srv);
  });
  return { base: `http://127.0.0.1:${porta}`, porta, armazem, google, clientId, segredo, urlRecurso: auth.urlRecurso };
}

async function http(url: string, init: RequestInit = {}): Promise<{ status: number; headers: Headers; texto: string; json: any }> {
  const t = Date.now();
  const r = await fetch(url, { redirect: "manual", ...init });
  const texto = await r.text();
  maiorMs = Math.max(maiorMs, Date.now() - t);
  let json: any;
  try {
    json = JSON.parse(texto);
  } catch {
    json = undefined;
  }
  return { status: r.status, headers: r.headers, texto, json };
}
const form = (o: Record<string, string>): RequestInit => ({
  method: "POST",
  headers: { "content-type": "application/x-www-form-urlencoded" },
  body: new URLSearchParams(o),
});
// O fetch do teste não guarda cookie: devolvemos à mão o que o /authorize gravou, como o navegador faria.
const COOKIE_ESTADO = "__Host-tarefas_oauth_state";
const comCookie = (estado: string): RequestInit => ({ headers: { cookie: `outro=1; ${COOKIE_ESTADO}=${estado}` } });
const b64u = (b: Buffer) => b.toString("base64url");
const novoPar = () => {
  const verifier = b64u(randomBytes(40));
  return { verifier, challenge: b64u(createHash("sha256").update(verifier).digest()) };
};

// Passo 1 + 2: /authorize -> (Google falso) -> /oauth/google/callback. Devolve a URL final do redirecionamento.
async function ate_callback(
  a: Ambiente,
  opcoes: { id?: IdentidadeConfirmada | "erro"; challenge: string; redirectUri?: string; state?: string; resource?: string | null; googleCode?: string },
): Promise<{ location: string; code?: string; state?: string; error?: string }> {
  const q = new URLSearchParams({
    client_id: a.clientId,
    redirect_uri: opcoes.redirectUri ?? REDIRECT_CLAUDE,
    response_type: "code",
    code_challenge: opcoes.challenge,
    code_challenge_method: "S256",
    state: opcoes.state ?? "estado-claude-1",
    scope: "offline_access",
  });
  if (opcoes.resource !== null) q.set("resource", opcoes.resource ?? a.urlRecurso);
  const r1 = await http(`${a.base}/authorize?${q}`);
  const loc1 = r1.headers.get("location") ?? "";
  if (r1.status !== 302 || !loc1.startsWith("https://google.invalid/auth")) return { location: loc1, error: `authorize:${r1.status}` };
  const estado = new URL(loc1).searchParams.get("state")!;
  const codeGoogle = opcoes.googleCode ?? b64u(randomBytes(12));
  a.google.liberados.set(codeGoogle, opcoes.id ?? { email: EMAIL, emailVerificado: true });
  const r2 = await http(`${a.base}/oauth/google/callback?code=${encodeURIComponent(codeGoogle)}&state=${encodeURIComponent(estado)}`, comCookie(estado));
  const loc2 = r2.headers.get("location") ?? "";
  if (r2.status !== 302) return { location: loc2, error: `callback:${r2.status}` };
  const u = new URL(loc2);
  return { location: loc2, code: u.searchParams.get("code") ?? undefined, state: u.searchParams.get("state") ?? undefined, error: u.searchParams.get("error") ?? undefined };
}

const trocar = (a: Ambiente, code: string, verifier: string, extra: Record<string, string> = {}) =>
  http(`${a.base}/token`, form({ grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: REDIRECT_CLAUDE, client_id: a.clientId, client_secret: a.segredo, resource: a.urlRecurso, ...extra }));
const renovar = (a: Ambiente, rt: string, extra: Record<string, string> = {}) =>
  http(`${a.base}/token`, form({ grant_type: "refresh_token", refresh_token: rt, client_id: a.clientId, client_secret: a.segredo, ...extra }));
const usarMcp = (a: Ambiente, token?: string) =>
  http(`${a.base}/mcp`, {
    method: "POST",
    headers: { "content-type": "application/json", accept: "application/json, text/event-stream", ...(token ? { authorization: `Bearer ${token}` } : {}) },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method: "tools/list", params: {} }),
  });

async function entrar(a: Ambiente): Promise<{ acesso: string; renovacao: string; code: string; verifier: string }> {
  const { verifier, challenge } = novoPar();
  const r = await ate_callback(a, { challenge });
  const t = await trocar(a, r.code!, verifier);
  return { acesso: t.json.access_token, renovacao: t.json.refresh_token, code: r.code!, verifier };
}

try {
  // ============================================================ A. descoberta e 401
  console.log("\n[descoberta e 401]");
  const A = await levantar();
  {
    const r = await usarMcp(A);
    const www = r.headers.get("www-authenticate") ?? "";
    ok(r.status === 401, "(a) POST /mcp sem token dá 401");
    ok(www.includes(`resource_metadata="${A.base.replace("127.0.0.1", "localhost")}/.well-known/oauth-protected-resource/mcp"`), "(a) o 401 traz WWW-Authenticate com resource_metadata");
    const g = await http(`${A.base}/mcp`);
    ok(g.status === 401, "GET /mcp sem token também dá 401");
    const ruim = await usarMcp(A, "token-que-nao-existe");
    ok(ruim.status === 401 && (ruim.headers.get("www-authenticate") ?? "").includes("invalid_token"), "token desconhecido dá 401 invalid_token");

    const pr = await http(`${A.base}/.well-known/oauth-protected-resource/mcp`);
    ok(pr.json?.resource === A.urlRecurso, `(i) resource dos metadados é igual à URL do MCP (${pr.json?.resource})`);
    ok(Array.isArray(pr.json?.authorization_servers) && pr.json.authorization_servers.length === 1, "authorization_servers tem um item só");
    const as = await http(`${A.base}/.well-known/oauth-authorization-server`);
    ok(JSON.stringify(as.json?.code_challenge_methods_supported) === JSON.stringify(["S256"]), "PKCE S256 anunciado");
    ok(as.json?.registration_endpoint === undefined, "sem registration_endpoint nos metadados");
    ok(Array.isArray(as.json?.scopes_supported) && as.json.scopes_supported.includes("offline_access"), "(o) offline_access em scopes_supported");
    ok(as.json?.grant_types_supported?.includes("refresh_token"), "grant refresh_token anunciado");
    const reg = await http(`${A.base}/register`, { method: "POST", headers: { "content-type": "application/json" }, body: "{}" });
    ok(reg.status === 404, "(m) /register responde 404");
  }

  // ============================================================ B. fluxo completo e token no /mcp
  console.log("\n[fluxo completo]");
  {
    const { verifier, challenge } = novoPar();
    const r = await ate_callback(A, { challenge });
    ok(!!r.code && r.state === "estado-claude-1" && !r.error, "(b) conta permitida: o retorno traz código e devolve o state do Claude");
    ok(new URL(r.location).origin + new URL(r.location).pathname === REDIRECT_CLAUDE, "o retorno vai ao endereço do Claude");
    const t = await trocar(A, r.code!, verifier);
    ok(t.status === 200 && t.json.token_type?.toLowerCase() === "bearer" && t.json.expires_in === 3600 && !!t.json.refresh_token, "troca do código dá token de acesso (1 h) e de renovação");
    ok(t.json.scope === "offline_access", "escopo emitido é offline_access");
    const c = new Client({ name: "teste-oauth", version: "0" });
    await c.connect(new StreamableHTTPClientTransport(new URL(`${A.base}/mcp`), { requestInit: { headers: { Authorization: `Bearer ${t.json.access_token}` } } }));
    const nomes = (await c.listTools()).tools.map((x) => x.name).sort();
    ok(nomes.join(",") === "listar_objetivos,listar_tarefas,ver_tarefa", "com o token, o cliente MCP lista as 3 ferramentas");
    await c.close();
    ok(!t.texto.includes(A.segredo), "a resposta de token não repete o segredo do cliente");
  }

  // ============================================================ C. contas recusadas
  console.log("\n[contas recusadas]");
  {
    const { challenge } = novoPar();
    const outra = await ate_callback(A, { challenge, id: { email: "outra@exemplo.invalid", emailVerificado: true } });
    ok(outra.error === "access_denied" && !outra.code && outra.state === "estado-claude-1", "(c) outra conta Google é recusada (access_denied, sem código)");
    const naoVerif = await ate_callback(A, { challenge, id: { email: EMAIL, emailVerificado: false } });
    ok(naoVerif.error === "access_denied" && !naoVerif.code, "(d) e-mail não verificado é recusado");
    const dominio = await ate_callback(A, { challenge, id: { email: `x${EMAIL}`, emailVerificado: true } });
    ok(dominio.error === "access_denied", "e-mail parecido (prefixo extra) é recusado: comparação exata");
    const maiusc = await ate_callback(A, { challenge, id: { email: EMAIL.toUpperCase(), emailVerificado: true } });
    ok(!!maiusc.code, "mesmo e-mail em maiúsculas é aceito (endereço é o mesmo)");
    const falha = await ate_callback(A, { challenge, id: "erro" });
    ok(falha.error === "server_error" && !falha.code, "falha na confirmação do Google: server_error, sem código");
  }

  // ============================================================ D. estado da ida ao Google
  console.log("\n[estado do Google]");
  {
    const sem = await http(`${A.base}/oauth/google/callback?code=abc&state=inexistente`);
    ok(sem.status === 400 && !sem.headers.get("location"), "retorno com state desconhecido dá 400, sem redirecionar");
    const { challenge } = novoPar();
    const q = new URLSearchParams({ client_id: A.clientId, redirect_uri: REDIRECT_CLAUDE, response_type: "code", code_challenge: challenge, code_challenge_method: "S256", state: "s", resource: A.urlRecurso });
    const r1 = await http(`${A.base}/authorize?${q}`);
    const estado = new URL(r1.headers.get("location")!).searchParams.get("state")!;
    A.google.liberados.set("g1", { email: EMAIL, emailVerificado: true });
    const a1 = await http(`${A.base}/oauth/google/callback?code=g1&state=${estado}`, comCookie(estado));
    const a2 = await http(`${A.base}/oauth/google/callback?code=g1&state=${estado}`, comCookie(estado));
    ok(a1.status === 302 && a2.status === 400, "o state do Google só vale uma vez");
    const q2 = new URLSearchParams({ client_id: A.clientId, redirect_uri: REDIRECT_CLAUDE, response_type: "code", code_challenge: challenge, code_challenge_method: "S256", state: "s", resource: A.urlRecurso });
    const r3 = await http(`${A.base}/authorize?${q2}`);
    const estado2 = new URL(r3.headers.get("location")!).searchParams.get("state")!;
    agora += 11 * 60;
    const venc = await http(`${A.base}/oauth/google/callback?code=g1&state=${estado2}`, comCookie(estado2));
    ok(venc.status === 400, "state do Google vencido (mais de 10 min) é recusado");
    agora -= 11 * 60;
    const negou = await ate_callback(A, { challenge });
    ok(!!negou.code, "(controle) o fluxo normal continua funcionando");
  }

  // ============================================================ D2. o state fica preso ao navegador que pediu
  console.log("\n[state preso ao navegador]");
  {
    const C = await levantar(); // ambiente próprio, para não gastar o limite por IP do A
    const iniciar = async () => {
      const { challenge } = novoPar();
      const q = new URLSearchParams({ client_id: C.clientId, redirect_uri: REDIRECT_CLAUDE, response_type: "code", code_challenge: challenge, code_challenge_method: "S256", state: "s", resource: C.urlRecurso });
      const r = await http(`${C.base}/authorize?${q}`);
      return { estado: new URL(r.headers.get("location")!).searchParams.get("state")!, cookie: r.headers.get("set-cookie") ?? "" };
    };
    const p1 = await iniciar();
    const atributos = p1.cookie.split(";").map((x) => x.trim().toLowerCase());
    ok(p1.cookie.startsWith(`${COOKIE_ESTADO}=${p1.estado};`), "o /authorize grava o state num cookie");
    ok(["httponly", "secure", "samesite=lax", "path=/", "max-age=600"].every((a) => atributos.includes(a)), `cookie é HttpOnly, Secure, SameSite=Lax, Path=/ e vale 10 min (${p1.cookie})`);
    C.google.liberados.set("g9", { email: EMAIL, emailVerificado: true });
    const url = `${C.base}/oauth/google/callback?code=g9&state=${p1.estado}`;
    const semCookie = await http(url);
    ok(semCookie.status === 400 && !semCookie.headers.get("location"), "retorno sem o cookie (outro navegador) dá 400, sem código");
    const p2 = await iniciar();
    const trocado = await http(url, comCookie(p2.estado));
    ok(trocado.status === 400 && !trocado.headers.get("location"), "retorno com o cookie de outro pedido dá 400");
    const certo = await http(url, comCookie(p1.estado));
    ok(certo.status === 302 && (certo.headers.get("location") ?? "").includes("code="), "as tentativas recusadas não gastam o state: o navegador certo conclui");
    const limpeza = (certo.headers.get("set-cookie") ?? "").toLowerCase();
    ok(limpeza.startsWith(`${COOKIE_ESTADO.toLowerCase()}=;`) && limpeza.includes("max-age=0"), "o retorno aceito apaga o cookie");
  }

  // ============================================================ E. /authorize recusa o que não confere
  console.log("\n[/authorize]");
  {
    const { challenge } = novoPar();
    const q = (extra: Record<string, string>) =>
      new URLSearchParams({ client_id: A.clientId, response_type: "code", code_challenge: challenge, code_challenge_method: "S256", state: "s", redirect_uri: REDIRECT_CLAUDE, ...extra });
    const fora = await http(`${A.base}/authorize?${q({ redirect_uri: "https://evil.invalid/cb" })}`);
    ok(fora.status === 400 && !fora.headers.get("location"), "(h) redirect_uri fora da lista é recusado, sem redirecionar");
    // O SDK aceita qualquer PORTA em endereço de loopback (RFC 8252), mas o caminho tem de ser o registrado.
    // Em produção o index.ts não registra nenhum loopback: só o endereço do Claude vale.
    const outroCaminho = await http(`${A.base}/authorize?${q({ redirect_uri: "http://localhost:1234/outro" })}`);
    ok(outroCaminho.status === 400, "loopback com caminho diferente do registrado é recusado");
    const semCliente = await http(`${A.base}/authorize?${q({ client_id: "desconhecido" })}`);
    ok(semCliente.status === 400, "client_id desconhecido é recusado");
    const resDiv = await http(`${A.base}/authorize?${q({ resource: "https://outro.invalid/mcp" })}`);
    ok(resDiv.status === 302 && (resDiv.headers.get("location") ?? "").includes("error=invalid_target"), "resource diferente da URL do MCP: invalid_target");
    const plain = await http(`${A.base}/authorize?${q({ code_challenge_method: "plain" })}`);
    ok(plain.status === 302 && (plain.headers.get("location") ?? "").includes("error="), "PKCE plain é recusado");
  }

  // ============================================================ F. /token: credenciais e formato
  console.log("\n[/token: credenciais e formato]");
  {
    const { verifier, challenge } = novoPar();
    const r = await ate_callback(A, { challenge });
    const code = r.code!;
    const base = { grant_type: "authorization_code", code, code_verifier: verifier, redirect_uri: REDIRECT_CLAUDE, client_id: A.clientId, resource: A.urlRecurso };
    for (const caminho of ["/token", "/token/", "/TOKEN", "/Token/"]) {
      const errado = await http(`${A.base}${caminho}`, form({ ...base, client_secret: "segredo-errado" }));
      ok(errado.status === 401 && errado.json?.error === "invalid_client", `segredo errado em ${caminho}: 401 invalid_client`);
      const ausente = await http(`${A.base}${caminho}`, form(base));
      ok(ausente.status === 401 && ausente.json?.error === "invalid_client", `segredo ausente em ${caminho}: 401 invalid_client`);
      const interno = await http(`${A.base}${caminho}`, form({ ...base, client_secret: "x".repeat(43) }));
      ok(interno.status === 401, `segredo inventado em ${caminho}: 401`);
    }
    const idErrado = await http(`${A.base}/token`, form({ ...base, client_id: "outro", client_secret: A.segredo }));
    ok(idErrado.status === 401 && idErrado.json?.error === "invalid_client", "client_id desconhecido no /token: 401");
    const json = await http(`${A.base}/token`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ ...base, client_secret: A.segredo }) });
    ok(json.status === 400 && json.json?.error === "invalid_request", "(j) /token recusa JSON (400 invalid_request)");
    const jsonRuim = await http(`${A.base}/token`, { method: "POST", headers: { "content-type": "application/json" }, body: "{ruim" });
    ok(jsonRuim.status === 400, "(j) JSON quebrado no /token dá 400 sem derrubar o servidor");
    const get = await http(`${A.base}/token`);
    ok(get.status === 405, "GET /token dá 405");
    const revErrado = await http(`${A.base}/revoke`, form({ token: "qualquer", client_id: A.clientId, client_secret: "errado" }));
    ok(revErrado.status === 401, "segredo errado em /revoke: 401");
    const revSem = await http(`${A.base}/REVOKE/`, form({ token: "qualquer", client_id: A.clientId }));
    ok(revSem.status === 401, "segredo ausente em /REVOKE/: 401");
    // nada foi consumido pelas tentativas recusadas: o código ainda vale
    const bom = await trocar(A, code, verifier);
    ok(bom.status === 200, "(j) depois das tentativas recusadas, o código ainda vale e a troca por formulário funciona");
    // Basic
    const rt = bom.json.refresh_token as string;
    const basic = Buffer.from(`${A.clientId}:${A.segredo}`).toString("base64");
    const viaBasic = await http(`${A.base}/token`, {
      method: "POST",
      headers: { "content-type": "application/x-www-form-urlencoded", authorization: `Basic ${basic}` },
      body: new URLSearchParams({ grant_type: "refresh_token", refresh_token: rt }),
    });
    ok(viaBasic.status === 200, "client_secret_basic também funciona (tolerância)");
  }

  // ============================================================ G. código: PKCE, redirect, reuso
  console.log("\n[código de autorização]");
  {
    const { verifier, challenge } = novoPar();
    const r = await ate_callback(A, { challenge });
    const erradoV = await trocar(A, r.code!, b64u(randomBytes(40)));
    ok(erradoV.status === 400 && erradoV.json?.error === "invalid_grant", "code_verifier errado: invalid_grant");
    const primeira0 = await trocar(A, r.code!, verifier);
    ok(primeira0.status === 200, "troca correta funciona depois do code_verifier errado (o PKCE não consome o código)");
    // Divergência de redirect_uri/resource consome o código na primeira apresentação (mais seguro): um código por caso.
    const ra = await ate_callback(A, { challenge });
    const redirDif = await trocar(A, ra.code!, verifier, { redirect_uri: REDIRECT_LOOPBACK });
    ok(redirDif.status === 400 && redirDif.json?.error === "invalid_grant", "redirect_uri diferente do pedido: invalid_grant");
    const rb = await ate_callback(A, { challenge });
    const resDif = await trocar(A, rb.code!, verifier, { resource: "https://outro.invalid/mcp" });
    ok(resDif.status === 400 && resDif.json?.error === "invalid_grant", "resource diferente do pedido: invalid_grant");
    const depoisDeDivergencia = await trocar(A, ra.code!, verifier);
    ok(depoisDeDivergencia.status === 400, "código apresentado com redirect_uri errado não pode ser reaproveitado");
    const rc = await ate_callback(A, { challenge });
    const primeira = await trocar(A, rc.code!, verifier);
    ok(primeira.status === 200 && typeof primeira.json?.access_token === "string", "troca correta com código novo funciona");
    ok((await usarMcp(A, primeira.json.access_token)).status === 200, "o token da primeira troca entra no /mcp antes do reuso");
    const segunda = await trocar(A, rc.code!, verifier);
    ok(segunda.status === 400 && segunda.json?.error === "invalid_grant", "(e) código usado duas vezes falha");
    const aposReuso = await usarMcp(A, primeira.json.access_token);
    ok(aposReuso.status === 401, "reuso do código revoga o token emitido na primeira troca");

    const { verifier: v2, challenge: c2 } = novoPar();
    const r2 = await ate_callback(A, { challenge: c2 });
    agora += 6 * 60;
    const venc = await trocar(A, r2.code!, v2);
    ok(venc.status === 400 && venc.json?.error === "invalid_grant", "código vencido (mais de 5 min): invalid_grant");
    agora -= 6 * 60;
    const lixo = await trocar(A, "codigo-inexistente", v2);
    ok(lixo.status === 400 && lixo.json?.error === "invalid_grant", "código inexistente: invalid_grant");
  }

  // ============================================================ H. renovação, revogação, expiração
  console.log("\n[renovação, revogação e expiração]");
  {
    const s = await entrar(A);
    const r1 = await renovar(A, s.renovacao);
    ok(r1.status === 200 && r1.json.refresh_token && r1.json.refresh_token !== s.renovacao, "(l) a renovação devolve um token de renovação NOVO");
    ok(r1.json.access_token !== s.acesso, "e um token de acesso novo");
    const velho = await renovar(A, s.renovacao);
    ok(velho.status === 400 && velho.json?.error === "invalid_grant", "(k)(l) o token de renovação antigo falha com invalid_grant");
    const novoMorto = await renovar(A, r1.json.refresh_token);
    ok(novoMorto.status === 400, "reuso do antigo revoga a família: o novo também morre");
    ok((await usarMcp(A, r1.json.access_token)).status === 401, "e o token de acesso da família deixa de valer");
    const lixo = await renovar(A, "renovacao-inexistente");
    ok(lixo.status === 400 && lixo.json?.error === "invalid_grant", "(k) token de renovação inexistente: invalid_grant");

    const t = await entrar(A);
    ok((await usarMcp(A, t.acesso)).status === 200, "token de acesso válido entra no /mcp");
    const rev = await http(`${A.base}/revoke`, form({ token: t.acesso, client_id: A.clientId, client_secret: A.segredo }));
    ok(rev.status === 200, "(f) /revoke responde 200");
    ok((await usarMcp(A, t.acesso)).status === 401, "(f) token revogado falha");
    const dep = await renovar(A, t.renovacao);
    ok(dep.status === 400, "revogar o acesso derruba também o token de renovação da família");
    const revLixo = await http(`${A.base}/revoke`, form({ token: "nao-existe", client_id: A.clientId, client_secret: A.segredo }));
    ok(revLixo.status === 200, "revogar token desconhecido não dá erro (e não revela nada)");

    const u = await entrar(A);
    agora += 3601;
    ok((await usarMcp(A, u.acesso)).status === 401, "(g) token de acesso vencido (mais de 1 h) falha");
    const ainda = await renovar(A, u.renovacao);
    ok(ainda.status === 200, "mas a renovação ainda vale e dá novo acesso");
    ok((await usarMcp(A, ainda.json.access_token)).status === 200, "o novo token de acesso entra");
    agora += 31 * 24 * 3600;
    const fim = await renovar(A, ainda.json.refresh_token);
    ok(fim.status === 400 && fim.json?.error === "invalid_grant", "token de renovação vencido (mais de 30 dias): invalid_grant");
    agora -= 3601 + 31 * 24 * 3600;
  }

  // ============================================================ I. o armazém só guarda hashes
  console.log("\n[armazém]");
  {
    const s = await entrar(A);
    const bruto = (A.armazem as any).db as { prepare: (q: string) => { all: () => Array<Record<string, unknown>> } };
    const tudo = JSON.stringify(["cliente", "codigo", "acesso", "renovacao", "estado_google"].map((t) => bruto.prepare(`SELECT * FROM ${t}`).all()));
    ok(!tudo.includes(s.acesso) && !tudo.includes(s.renovacao) && !tudo.includes(s.code) && !tudo.includes(A.segredo), "token, código e segredo do cliente não estão no arquivo (só hashes)");
    let recusou = false;
    try {
      gerarCliente(A.armazem);
    } catch {
      recusou = true;
    }
    ok(recusou, "o gerador recusa criar um segundo cliente");
  }

  // ============================================================ J. conferência do id_token do Google
  console.log("\n[id_token do Google]");
  {
    const base = { iss: "https://accounts.google.com", aud: "cid", exp: agora + 100, nonce: "n1", email: EMAIL, email_verified: true };
    ok(conferirIdToken(base, "cid", "n1", agora).email === EMAIL, "id_token correto é aceito");
    const rejeita = (p: object, rotulo: string, nonce = "n1") => {
      let falhou = false;
      try {
        conferirIdToken(p as any, "cid", nonce, agora);
      } catch {
        falhou = true;
      }
      ok(falhou, `id_token recusado: ${rotulo}`);
    };
    rejeita({ ...base, iss: "https://evil.invalid" }, "emissor errado");
    rejeita({ ...base, aud: "outro" }, "público errado");
    rejeita({ ...base, exp: agora - 1 }, "vencido");
    rejeita(base, "nonce diferente", "n2");
    rejeita({ ...base, email: undefined }, "sem e-mail");
    ok(conferirIdToken({ ...base, email_verified: false }, "cid", "n1", agora).emailVerificado === false, "e-mail não verificado chega marcado como falso");
  }

  // ============================================================ K. tempo de resposta
  ok(maiorMs < 10000, `(n) nenhuma rota de OAuth passou de 10 s (maior: ${maiorMs} ms)`);

  // ============================================================ L. limite do retorno do Google (por último: bloqueia o IP)
  console.log("\n[limite do retorno do Google]");
  {
    const B = await levantar();
    let bloqueou = false;
    for (let i = 0; i < 60 && !bloqueou; i++) {
      const r = await http(`${B.base}/oauth/google/callback?code=x&state=y${i}`);
      if (r.status === 429) bloqueou = true;
    }
    ok(bloqueou, "o retorno do Google tem limite de tentativas por IP (429)");
  }
} finally {
  for (const s of servidores) s.close();
  for (const a of armazens) a.fechar();
  for (const d of pastas) rmSync(d, { recursive: true, force: true });
}
ok(pastas.every((d) => !existsSync(d)), "armazéns temporários apagados");
report();
