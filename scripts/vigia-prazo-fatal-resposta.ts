// Botão "Já enviei" do alerta de prazo fatal (ntfy) e leitura do tópico de RESPOSTA.
// Lógica pura e injetável: o job (job-vigia-prazo-fatal.ts) só liga as peças.
//
// Segurança: o tópico do alerta (tarefas-prazo-fatal) tem leitura anônima, então a
// notificação é pública. O botão por isso NUNCA leva token nem header: ele só faz POST
// anônimo num tópico de resposta separado, de nome impossível de adivinhar, que vem da
// variável de ambiente NTFY_TOPICO_RESPOSTA (nunca gravada em arquivo versionado).
// Sem a variável, não há botão e não há leitura (comportamento antigo).

export interface AcaoHttp {
  action: "http";
  label: string;
  url: string;
  method: "POST";
  body: string;
  clear: boolean;
}

export const CORPO_RESPOSTA = "ja-enviei";

// Aceita só nome de tópico do ntfy (letras, números, _ e -), para o nome nunca virar path estranho.
export function topicoRespostaValido(t: string | undefined | null): t is string {
  return !!t && /^[A-Za-z0-9_-]{16,64}$/.test(t);
}

export function botaoJaEnviei(urlBase: string, topicoResposta: string | undefined | null): AcaoHttp[] | undefined {
  if (!topicoRespostaValido(topicoResposta)) return undefined;
  return [
    {
      action: "http",
      label: "Já enviei",
      url: `${urlBase.replace(/\/$/, "")}/${topicoResposta}`,
      method: "POST",
      body: CORPO_RESPOSTA,
      clear: true,
    },
  ];
}

export interface RespostaNtfy { time: number; message: string }

type FetchFn = (url: string, init?: RequestInit) => Promise<{ ok: boolean; status: number; text(): Promise<string> }>;

// Lê as mensagens do tópico de resposta desde `desdeSeg` (epoch s) ou desde "12h" na primeira vez.
// Só conta mensagem de evento "message" com o corpo combinado.
export async function lerRespostas(
  fetchFn: FetchFn,
  urlBase: string,
  topicoResposta: string,
  desdeSeg: number | undefined,
  token?: string,
): Promise<RespostaNtfy[]> {
  const since = desdeSeg !== undefined ? String(desdeSeg + 1) : "12h";
  const r = await fetchFn(`${urlBase.replace(/\/$/, "")}/${topicoResposta}/json?poll=1&since=${since}`, {
    headers: token ? { Authorization: `Bearer ${token}` } : {},
  });
  if (!r.ok) throw new Error(`leitura do tópico de resposta deu ${r.status}`);
  const out: RespostaNtfy[] = [];
  for (const linha of (await r.text()).split("\n")) {
    if (!linha.trim()) continue;
    try {
      const m = JSON.parse(linha);
      if (m.event === "message" && typeof m.time === "number" && String(m.message ?? "").trim() === CORPO_RESPOSTA) {
        out.push({ time: m.time, message: m.message });
      }
    } catch {
      /* linha inválida: ignora */
    }
  }
  return out;
}

// Pausa da escada (decisão do usuário, 26/11): o botão é público (quem lê o tópico de alerta o vê),
// então a resposta NUNCA conclui a tarefa; só pausa a escada por PAUSA_MS. A tarefa segue aberta
// até o usuário concluí-la no app, e os alertas voltam sozinhos quando a pausa termina.
export const PAUSA_MS = 2 * 60 * 60_000;

// Quais chaves a resposta pausa: só tarefas cuja escada JÁ começou (inicio definido) antes da
// resposta. Resposta antiga não pausa escada nova. `inicio`: chave -> ISO do primeiro alerta.
export function chavesPausadas(respostas: RespostaNtfy[], inicio: Record<string, string>): string[] {
  if (respostas.length === 0) return [];
  const maisRecente = Math.max(...respostas.map((r) => r.time)) * 1000;
  return Object.entries(inicio)
    .filter(([, iso]) => new Date(iso).getTime() <= maisRecente)
    .map(([chave]) => chave);
}

export function pausaAte(agora: Date): Date {
  return new Date(agora.getTime() + PAUSA_MS);
}

export function estaPausada(pausadoAte: string | undefined, agora: Date): boolean {
  return !!pausadoAte && new Date(pausadoAte).getTime() > agora.getTime();
}

export function textoConfirmacaoPausa(ate: Date, qtd: number): { titulo: string; mensagem: string } {
  const hm = `${String(ate.getHours()).padStart(2, "0")}:${String(ate.getMinutes()).padStart(2, "0")}`;
  return {
    titulo: "Escada de prazo pausada",
    mensagem: `Alertas pausados até ${hm} (${qtd} tarefa(s)). A tarefa continua aberta até você concluí-la no app; depois dessa hora os alertas voltam sozinhos. O último aviso antes do prazo não é pausado.`,
  };
}

// Limite de pausas (revisão de segurança, 26/11): leitor do tópico público não pode adiar a escada
// indefinidamente. Máximo de 2 pausas por tarefa e por escada (chave); a 3ª resposta é ignorada.
export const MAX_PAUSAS = 2;

export function separarPausas(
  alvo: string[],
  pausas: Record<string, number>,
  limite = MAX_PAUSAS,
): { pausar: string[]; ignoradas: string[] } {
  return {
    pausar: alvo.filter((c) => (pausas[c] ?? 0) < limite),
    ignoradas: alvo.filter((c) => (pausas[c] ?? 0) >= limite),
  };
}

// A pausa suprime o ntfy, exceto no degrau "ultima" (Pushover saiu em 18/12/2026; sem segundo canal).
// O ntfy de um grupo só é pulado se TODAS as tarefas do grupo estão pausadas.
export function pausaVale(degrau: string): boolean {
  return degrau !== "ultima";
}

export function ntfyPulado(chavesDoGrupo: string[], pausadoAte: Record<string, string>, agora: Date): boolean {
  return chavesDoGrupo.length > 0 && chavesDoGrupo.every((c) => estaPausada(pausadoAte[c], agora));
}
