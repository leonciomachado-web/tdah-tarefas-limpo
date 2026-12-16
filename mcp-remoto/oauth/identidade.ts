// Identidade do usuário (quem entrou). A real é o Google; nos testes entra um falso, injetado só por scripts/.
// O index.ts liga SEMPRE a real: nenhuma variável de ambiente troca o Google nem desliga a verificação.
import { existsSync, readFileSync } from "node:fs";

export interface IdentidadeConfirmada {
  email: string;
  emailVerificado: boolean;
}

export interface Identidade {
  urlDeLogin(estado: string, nonce: string): string;
  // Troca o código do retorno por e-mail confirmado. Lança erro se o Google recusar ou o id_token for inválido.
  confirmar(codigo: string, nonce: string): Promise<IdentidadeConfirmada>;
}

const GOOGLE_AUTH = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN = "https://oauth2.googleapis.com/token";

interface IdTokenPayload {
  iss?: string;
  aud?: string;
  exp?: number;
  nonce?: string;
  email?: string;
  email_verified?: boolean | string;
}

export function decodificarPayloadJwt(jwt: string): IdTokenPayload {
  const partes = jwt.split(".");
  if (partes.length !== 3) throw new Error("id_token malformado");
  return JSON.parse(Buffer.from(partes[1], "base64url").toString("utf8")) as IdTokenPayload;
}

// Confere o id_token recebido DIRETO do endpoint de token do Google, por TLS (a assinatura não precisa ser
// verificada nesse caso, conforme a documentação do Google): emissor, público, validade e nonce.
export function conferirIdToken(
  p: IdTokenPayload,
  clientId: string,
  nonce: string,
  agoraS: number,
): IdentidadeConfirmada {
  if (p.iss !== "https://accounts.google.com" && p.iss !== "accounts.google.com") throw new Error("emissor inválido");
  if (p.aud !== clientId) throw new Error("público inválido");
  if (typeof p.exp !== "number" || p.exp < agoraS) throw new Error("id_token vencido");
  if (p.nonce !== nonce) throw new Error("nonce inválido");
  if (typeof p.email !== "string" || !p.email) throw new Error("sem e-mail");
  const verificado = p.email_verified === true || p.email_verified === "true";
  return { email: p.email, emailVerificado: verificado };
}

export function criarIdentidadeGoogle(opcoes: {
  clientId: string;
  clientSecret: string;
  redirectUri: string;
  fetchFn?: typeof fetch;
  agora?: () => number;
}): Identidade {
  const f = opcoes.fetchFn ?? fetch;
  const agora = opcoes.agora ?? (() => Math.floor(Date.now() / 1000));
  return {
    urlDeLogin(estado, nonce) {
      const u = new URL(GOOGLE_AUTH);
      u.searchParams.set("client_id", opcoes.clientId);
      u.searchParams.set("redirect_uri", opcoes.redirectUri);
      u.searchParams.set("response_type", "code");
      u.searchParams.set("scope", "openid email");
      u.searchParams.set("state", estado);
      u.searchParams.set("nonce", nonce);
      u.searchParams.set("prompt", "select_account");
      return u.href;
    },
    async confirmar(codigo, nonce) {
      const resp = await f(GOOGLE_TOKEN, {
        method: "POST",
        headers: { "content-type": "application/x-www-form-urlencoded" },
        body: new URLSearchParams({
          code: codigo,
          client_id: opcoes.clientId,
          client_secret: opcoes.clientSecret,
          redirect_uri: opcoes.redirectUri,
          grant_type: "authorization_code",
        }),
        signal: AbortSignal.timeout(8000),
      });
      if (!resp.ok) throw new Error("o Google recusou o código");
      const corpo = (await resp.json()) as { id_token?: string };
      if (!corpo.id_token) throw new Error("resposta sem id_token");
      return conferirIdToken(decodificarPayloadJwt(corpo.id_token), opcoes.clientId, nonce, agora());
    },
  };
}

// Lê GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET do .env DESTA pasta (mcp-remoto/.env, ignorado pelo git),
// ou do ambiente. Nunca lê o .env do outro app nem o do app.
export function lerCredenciaisGoogle(
  caminhoEnv: string,
  env: Record<string, string | undefined> = process.env,
): { clientId: string; clientSecret: string } {
  const doArquivo: Record<string, string> = {};
  if (existsSync(caminhoEnv)) {
    for (const linha of readFileSync(caminhoEnv, "utf8").split(/\r?\n/)) {
      const m = /^\s*(GOOGLE_CLIENT_ID|GOOGLE_CLIENT_SECRET)\s*=\s*(.*?)\s*$/.exec(linha);
      if (m) doArquivo[m[1]] = m[2].replace(/^["']|["']$/g, "");
    }
  }
  const clientId = env.GOOGLE_CLIENT_ID || doArquivo.GOOGLE_CLIENT_ID;
  const clientSecret = env.GOOGLE_CLIENT_SECRET || doArquivo.GOOGLE_CLIENT_SECRET;
  if (!clientId || !clientSecret) {
    throw new Error("Faltam GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET (no .env de mcp-remoto/ ou no ambiente).");
  }
  return { clientId, clientSecret };
}
