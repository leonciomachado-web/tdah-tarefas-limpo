// Liga o OAuth ao app Express do conector: guarda do cliente, rotas do SDK, retorno do Google e proteção do /mcp.
// Tipos do express não existem no projeto: req/res/next ficam explicitamente `any`.
/* eslint-disable @typescript-eslint/no-explicit-any */
import { mcpAuthRouter, getOAuthProtectedResourceMetadataUrl } from "@modelcontextprotocol/sdk/server/auth/router.js";
import { requireBearerAuth } from "@modelcontextprotocol/sdk/server/auth/middleware/bearerAuth.js";
import { COOKIE_ESTADO, OPCOES_COOKIE_ESTADO, ESCOPOS_SUPORTADOS, type ProvedorOAuth } from "./provedor.ts";

const LIMITE_CORPO = 16 * 1024;

function lerFormulario(req: any): Promise<Record<string, string>> {
  return new Promise((resolve, reject) => {
    const pedacos: Buffer[] = [];
    let total = 0;
    let estourou = false;
    req.on("data", (c: Buffer) => {
      if (estourou) return;
      total += c.length;
      if (total > LIMITE_CORPO) {
        estourou = true;
        reject(new Error("corpo grande demais"));
        return;
      }
      pedacos.push(c);
    });
    req.on("end", () => {
      if (estourou) return;
      const saida: Record<string, string> = {};
      for (const [k, v] of new URLSearchParams(Buffer.concat(pedacos).toString("utf8"))) {
        if (k in saida) {
          reject(new Error("campo repetido"));
          return;
        }
        saida[k] = v;
      }
      resolve(saida);
    });
    req.on("error", reject);
  });
}

function erroOAuth(res: any, status: number, codigo: string, descricao: string): void {
  res.setHeader("Cache-Control", "no-store");
  res.status(status).json({ error: codigo, error_description: descricao });
}

// Roda ANTES das rotas /token e /revoke do SDK. O SDK compara o segredo como texto puro, sem tempo constante;
// aqui o segredo é conferido por HASH em tempo constante e só então trocado pelo segredo interno do processo.
// Falha fechada: sem este passo, o SDK não autentica nada (o segredo interno nunca sai do processo).
export function guardaDoCliente(provedor: ProvedorOAuth) {
  return async (req: any, res: any, next: any) => {
    if (req.method !== "POST") return next(); // o SDK responde 405 aos demais métodos
    const tipo = String(req.headers["content-type"] ?? "").split(";")[0].trim().toLowerCase();
    if (tipo !== "application/x-www-form-urlencoded") {
      return erroOAuth(res, 400, "invalid_request", "Content-Type deve ser application/x-www-form-urlencoded.");
    }
    let corpo: Record<string, string>;
    try {
      corpo = await lerFormulario(req);
    } catch {
      return erroOAuth(res, 400, "invalid_request", "Corpo inválido.");
    }
    // client_secret_basic, por tolerância: cabeçalho Authorization: Basic base64(id:segredo)
    const basic = /^Basic\s+(.+)$/i.exec(String(req.headers.authorization ?? ""));
    if (basic) {
      const decodificado = Buffer.from(basic[1], "base64").toString("utf8");
      const i = decodificado.indexOf(":");
      if (i > 0) {
        corpo.client_id = decodeURIComponent(decodificado.slice(0, i));
        corpo.client_secret = decodeURIComponent(decodificado.slice(i + 1));
      }
    }
    const { client_id: id, client_secret: segredo } = corpo;
    if (!id || !segredo || !provedor.armazem.segredoConfere(id, segredo)) {
      return erroOAuth(res, 401, "invalid_client", "Credenciais de cliente inválidas.");
    }
    corpo.client_secret = provedor.segredoInterno;
    req.body = corpo;
    req._body = true; // o express.urlencoded do SDK pula quando o corpo já foi lido
    next();
  };
}

export function limitePorIp(max: number, janelaMs: number, agora: () => number = Date.now) {
  const contagem = new Map<string, { n: number; fim: number }>();
  return (req: any, res: any, next: any) => {
    const t = agora();
    if (contagem.size > 1000) for (const [k, v] of contagem) if (v.fim < t) contagem.delete(k);
    const chave = String(req.ip ?? "?");
    const atual = contagem.get(chave);
    if (!atual || atual.fim < t) {
      contagem.set(chave, { n: 1, fim: t + janelaMs });
      return next();
    }
    atual.n += 1;
    if (atual.n > max) return erroOAuth(res, 429, "too_many_requests", "Muitas tentativas. Tente mais tarde.");
    next();
  };
}

function redirecionarErro(res: any, redirectUri: string, codigo: string, state?: string): void {
  const u = new URL(redirectUri);
  u.searchParams.set("error", codigo);
  if (state) u.searchParams.set("state", state);
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("Referrer-Policy", "no-referrer");
  res.redirect(302, u.href);
}

function lerCookie(cabecalho: unknown, nome: string): string | undefined {
  for (const parte of String(cabecalho ?? "").split(";")) {
    const i = parte.indexOf("=");
    if (i > 0 && parte.slice(0, i).trim() === nome) return parte.slice(i + 1).trim();
  }
  return undefined;
}

// Retorno do Google. Só emite código se o e-mail for verificado E igual ao permitido (comparação exata,
// sem curinga de domínio; só ignora diferença de maiúsculas, que não existe no endereço de e-mail do Google).
export function retornoDoGoogle(provedor: ProvedorOAuth) {
  return async (req: any, res: any) => {
    const estado = typeof req.query.state === "string" ? req.query.state : "";
    const codigoGoogle = typeof req.query.code === "string" ? req.query.code : "";
    // O cookie é conferido ANTES de consumir: uma tentativa de outro navegador não gasta o state.
    const doMesmoNavegador = !!estado && lerCookie(req.headers.cookie, COOKIE_ESTADO) === estado;
    const pedidoSalvo = doMesmoNavegador ? provedor.armazem.consumirEstadoGoogle(estado) : undefined;
    if (!pedidoSalvo) {
      res.setHeader("Cache-Control", "no-store");
      return res.status(400).type("text/plain").send("Pedido inválido ou expirado. Volte ao Claude e tente de novo.");
    }
    const { nonce, pedido } = pedidoSalvo;
    res.cookie(COOKIE_ESTADO, "", { ...OPCOES_COOKIE_ESTADO, maxAge: 0 });
    if (typeof req.query.error === "string" || !codigoGoogle) {
      return redirecionarErro(res, pedido.redirectUri, "access_denied", pedido.stateClaude);
    }
    try {
      const id = await provedor.identidade.confirmar(codigoGoogle, nonce);
      if (!id.emailVerificado || id.email.trim().toLowerCase() !== provedor.emailPermitido.trim().toLowerCase()) {
        return redirecionarErro(res, pedido.redirectUri, "access_denied", pedido.stateClaude);
      }
    } catch {
      return redirecionarErro(res, pedido.redirectUri, "server_error", pedido.stateClaude);
    }
    const codigo = provedor.emitirCodigoParaPedido(pedido);
    const u = new URL(pedido.redirectUri);
    u.searchParams.set("code", codigo);
    if (pedido.stateClaude) u.searchParams.set("state", pedido.stateClaude);
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Referrer-Policy", "no-referrer");
    res.redirect(302, u.href);
  };
}

export interface OpcoesMontagem {
  urlPublica: string; // ex.: https://tarefas.example.com (sem caminho)
  urlRecurso: string; // ex.: https://tarefas.example.com/mcp
}

export function montarOAuth(app: any, provedor: ProvedorOAuth, o: OpcoesMontagem): void {
  const issuer = new URL(o.urlPublica);
  const recurso = new URL(o.urlRecurso);

  // 1) guarda do cliente antes do SDK
  app.use("/token", guardaDoCliente(provedor));
  app.use("/revoke", guardaDoCliente(provedor));

  // 2) rotas do SDK: /authorize, /token, /revoke e os documentos /.well-known/*. Sem /register (não há registerClient).
  app.use(
    mcpAuthRouter({
      provider: provedor,
      issuerUrl: issuer,
      baseUrl: issuer,
      scopesSupported: ESCOPOS_SUPORTADOS,
      resourceServerUrl: recurso,
      resourceName: "Tarefas do usuário (leitura)",
    }),
  );

  // 3) retorno do Google, com limite próprio por IP
  app.get("/oauth/google/callback", limitePorIp(30, 15 * 60 * 1000), retornoDoGoogle(provedor));

  // 4) /mcp só com token válido; sem token, 401 com o endereço de descoberta (exigência do Claude)
  app.use(
    "/mcp",
    requireBearerAuth({
      verifier: provedor,
      resourceMetadataUrl: getOAuthProtectedResourceMetadataUrl(recurso),
    }),
  );
}
