// Push notifications via a self-hosted ntfy instance (design §0/§6). Unlike
// some ntfy wrappers that swallow failures with a log and return void, this
// module PROPAGATES any error — that's what lets the caller
// (lib/jobDigest.ts/jobVerificarDigest.ts) record a real
// JobRun.status="error" instead of reporting a false success.

const TOPICO = process.env.NTFY_TOPIC ?? "tarefas-digest";

// Tópico dos alertas que tocam no celular (prazo fatal e aprovação de sessão). Desde 30/11/2026 o
// servidor exige login para ler `tarefas-prazo-fatal` (ACL anônima removida; o celular lê com
// `user-celular`). NTFY_TOPICO_PRAZO segue opcional, para trocar o nome sem mexer em código.
export const TOPICO_ALERTA_PADRAO = "tarefas-prazo-fatal";
export function topicoAlerta(): string {
  const t = process.env.NTFY_TOPICO_PRAZO?.trim();
  return t && /^[A-Za-z0-9_-]{1,64}$/.test(t) ? t : TOPICO_ALERTA_PADRAO;
}
// true quando o alerta vai para o nome padrão (só informativo no log; a leitura já exige login).
export function topicoAlertaEhPublicoPadrao(): boolean {
  return topicoAlerta() === TOPICO_ALERTA_PADRAO;
}

export interface NotificacaoNtfy {
  titulo: string;
  mensagem: string;
  prioridade?: 1 | 2 | 3 | 4 | 5;
  // Tópico de destino. Omitido = NTFY_TOPIC / "tarefas-digest" (que o celular do usuário não lê).
  topico?: string;
}

export async function enviarNtfy(n: NotificacaoNtfy): Promise<void> {
  const url = process.env.NTFY_URL;
  if (!url) throw new Error("NTFY_URL not configured; nothing can be sent");
  const token = process.env.NTFY_TOKEN;

  const resposta = await fetch(url, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: JSON.stringify({
      topic: n.topico ?? TOPICO,
      title: n.titulo,
      message: n.mensagem,
      priority: n.prioridade ?? 3,
    }),
  });

  if (!resposta.ok) {
    throw new Error(`ntfy responded ${resposta.status}`);
  }
}

export interface MensagemNtfy {
  id: string;
  texto: string;
  timestampSegundos: number;
}

// GET (poll) read of the same topic that enviarNtfy publishes to; used by
// the check-in reading jobs (never by an action button/webhook: the app
// stays with no new port exposed, see server.mjs/lib/originGuard.ts). Same
// error-propagation pattern as enviarNtfy: never swallows a failure silently.
export async function lerMensagensNtfy(desdeSegundos: number): Promise<MensagemNtfy[]> {
  const url = process.env.NTFY_URL;
  if (!url) throw new Error("NTFY_URL not configured; nothing can be read");
  const token = process.env.NTFY_TOKEN;

  const base = url.replace(/\/+$/, "");
  const resposta = await fetch(`${base}/${TOPICO}/json?poll=1&since=${desdeSegundos}`, {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });

  if (!resposta.ok) {
    throw new Error(`ntfy responded ${resposta.status}`);
  }

  const corpo = await resposta.text();
  return corpo
    .split("\n")
    .filter((linha) => linha.trim() !== "")
    .map((linha) => JSON.parse(linha) as { id: string; event: string; message?: string; time: number })
    .filter((msg) => msg.event === "message")
    .map((msg) => ({ id: msg.id, texto: msg.message ?? "", timestampSegundos: msg.time }));
}
