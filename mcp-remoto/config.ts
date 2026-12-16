// Configuração do conector remoto (fase 1: só leitura).
// Tudo aqui é constante ou vem de variável de ambiente explícita. Nada lê o banco.
import path from "node:path";
import { fileURLToPath } from "node:url";
import { WORKSPACES } from "../lib/validation.ts";

export const PORTA_PADRAO = 3020;
// Fixo: nunca 0.0.0.0. O túnel (etapa 6) aponta para este endereço local.
export const HOST = "127.0.0.1";

// Lista POSITIVA dos campos que saem (decisão do usuário, 25/11/2026 21h30).
// Ficam de fora, de propósito: googleEventId e goalId. Para incluir um campo
// novo é preciso mudar esta lista E projetarTarefa() em projecao.ts.
export const CAMPOS_TAREFA = [
  "id",
  "title",
  "status",
  "workspace",
  "plannedFor",
  "plannedTime",
  "deadline",
  "deadlineTime",
  "priority",
  "description",
  "sourcePath",
  "sourceSessionId",
] as const;

export const LIMITE_LINHAS = 50;
// Teto de caracteres do TEXTO devolvido por chamada (plano, etapa 2, teste b).
// O limite do claude.ai é cerca de 150.000 caracteres (etapa 0): este teto é bem mais conservador.
export const TETO_CARACTERES = 60000;
export const CORTE_DESCRICAO_LISTA = 500;
export const CORTE_DESCRICAO_VER = 4000;

export interface ConfigRemoto {
  porta: number;
  workspacesPermitidos: string[];
  hostsPermitidos: string[];
}

export function lerConfig(env: Record<string, string | undefined> = process.env): ConfigRemoto {
  const porta = env.TAREFAS_REMOTO_PORT ? Number(env.TAREFAS_REMOTO_PORT) : PORTA_PADRAO;
  if (!Number.isInteger(porta) || porta < 1024 || porta > 65535) {
    throw new Error("TAREFAS_REMOTO_PORT inválida (use um número de 1024 a 65535).");
  }

  const todos = WORKSPACES as readonly string[];
  const workspacesPermitidos = env.TAREFAS_REMOTO_WORKSPACES
    ? env.TAREFAS_REMOTO_WORKSPACES.split(",").map((s) => s.trim()).filter(Boolean)
    : [...todos];
  if (workspacesPermitidos.length === 0) {
    throw new Error("TAREFAS_REMOTO_WORKSPACES não pode ficar vazia.");
  }
  for (const w of workspacesPermitidos) {
    if (!todos.includes(w)) throw new Error(`Workspace desconhecido em TAREFAS_REMOTO_WORKSPACES: ${w}`);
  }

  // Nomes de host aceitos no cabeçalho Host (proteção contra DNS rebinding).
  // Na etapa 6 entra o domínio do túnel, via TAREFAS_REMOTO_HOSTS.
  const hostsPermitidos = ["localhost", "127.0.0.1", "[::1]"];
  if (env.TAREFAS_REMOTO_HOSTS) {
    for (const h of env.TAREFAS_REMOTO_HOSTS.split(",").map((s) => s.trim().toLowerCase()).filter(Boolean)) {
      if (!/^[a-z0-9.-]+$/.test(h)) throw new Error(`Host inválido em TAREFAS_REMOTO_HOSTS: ${h}`);
      hostsPermitidos.push(h);
    }
  }

  return { porta, workspacesPermitidos, hostsPermitidos };
}

// ---------------------------------------------------------------- OAuth (etapa 4)
export const REDIRECT_CLAUDE = "https://claude.ai/api/mcp/auth_callback";
// .env desta pasta (mcp-remoto/.env, ignorado pelo git): só GOOGLE_CLIENT_ID e GOOGLE_CLIENT_SECRET.
export const CAMINHO_ENV = path.join(path.dirname(fileURLToPath(import.meta.url)), ".env");

export interface ConfigAuth {
  urlPublica: string; // sem caminho; usada como emissor do OAuth
  urlRecurso: string; // urlPublica + /mcp (campo `resource`: igual à URL digitada no Claude)
  hostPublico: string;
  emailPermitido: string;
  caminhoOauthDb: string;
  redirectUriGoogle: string;
  redirectUrisClaude: string[];
}

// Sem valor padrão para e-mail e pasta de dados: falta de configuração derruba a partida (falha fechada).
export function lerConfigAuth(env: Record<string, string | undefined>, porta: number): ConfigAuth {
  const bruta = env.TAREFAS_REMOTO_URL_PUBLICA || `http://localhost:${porta}`;
  let u: URL;
  try {
    u = new URL(bruta);
  } catch {
    throw new Error("TAREFAS_REMOTO_URL_PUBLICA inválida.");
  }
  const local = u.hostname === "localhost" || u.hostname === "127.0.0.1";
  if (u.protocol !== "https:" && !local) throw new Error("TAREFAS_REMOTO_URL_PUBLICA precisa ser https (só localhost pode ser http).");
  if (u.pathname !== "/" || u.search || u.hash) throw new Error("TAREFAS_REMOTO_URL_PUBLICA não pode ter caminho, query nem fragmento.");

  const email = (env.TAREFAS_REMOTO_EMAIL_PERMITIDO ?? "").trim();
  if (!/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email)) throw new Error("Defina TAREFAS_REMOTO_EMAIL_PERMITIDO com o e-mail único que pode entrar.");

  const dir = env.TAREFAS_REMOTO_DADOS;
  if (!dir) throw new Error("Defina TAREFAS_REMOTO_DADOS com a pasta (fora do git) onde fica o arquivo do OAuth.");

  const base = u.origin;
  return {
    urlPublica: base,
    urlRecurso: `${base}/mcp`,
    hostPublico: u.hostname,
    emailPermitido: email,
    caminhoOauthDb: path.join(path.resolve(dir), "oauth.db"),
    redirectUriGoogle: `${base}/oauth/google/callback`,
    redirectUrisClaude: [REDIRECT_CLAUDE],
  };
}
