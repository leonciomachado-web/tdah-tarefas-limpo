// Alerta de prazo fatal, fase 2: aviso quando o PC está desligado.
// Desenho completo: docs/plano-alerta-prazo-fatal-fase2-pc-desligado-2026-11-27.md
//
// O vigia (scripts/job-vigia-prazo-fatal.ts) roda no PC a cada 10 min. PC desligado = nenhum alerta.
// Solução: a cada rodada o vigia publica um SINAL "estou vivo" num tópico do ntfy (NTFY_TOPICO_VIVO),
// que leva a hora e o próximo prazo fatal aberto. Um verificador no VPS (scripts/vps/verificar-vigia-vivo.py,
// cron de 10 min) lê o último sinal e, se ele sumiu por mais de 1 h com prazo fatal nas próximas 24 h,
// publica um aviso no tópico de alerta. Este arquivo tem o lado do PC e a regra de decisão (pura, testada);
// o script do VPS repete a mesma regra em Python.

import { ehFatal, momentoPrazo, type TarefaFatal } from "./prazoFatal.ts";

export const LIMITE_SINAL_SUMIDO_MS = 60 * 60_000; // sinal parado há mais de 1 h = PC desligado ou vigia quebrado
export const JANELA_PRAZO_MS = 24 * 3600_000; // só avisa se há prazo fatal nas próximas 24 h
export const REPETIR_AVISO_MS = 60 * 60_000; // enquanto o PC seguir fora, repete o aviso a cada 1 h

export interface SinalVivo {
  v: 1;
  ts: string; // ISO do momento da rodada
  proximoFatal: string | null; // ISO do próximo prazo fatal aberto ainda por vir; nulo = nenhum
  fatais: number; // quantas tarefas fatais abertas existiam
}

type TarefaComDescricao = TarefaFatal & { description: string | null };

export function montarSinal(abertas: TarefaComDescricao[], agora: Date): SinalVivo {
  const fatais = abertas.filter((t) => ehFatal(t.description));
  const futuros = fatais.map((t) => momentoPrazo(t).getTime()).filter((ms) => ms > agora.getTime());
  const proximo = futuros.length ? new Date(Math.min(...futuros)).toISOString() : null;
  return { v: 1, ts: agora.toISOString(), proximoFatal: proximo, fatais: fatais.length };
}

export interface EstadoAvisoVps {
  sinalTs: string | null; // ts do sinal para o qual o último aviso foi dado
  avisoEm: string | null; // ISO de quando o último aviso saiu
}

export interface DecisaoVps {
  alertar: boolean;
  motivo: string;
}

// Regra do verificador do VPS. Sem sinal nenhum (null) não avisa: nunca houve vigia ligado por aqui.
export function decidirAvisoPcDesligado(ultimo: SinalVivo | null, agora: Date, estado: EstadoAvisoVps): DecisaoVps {
  if (!ultimo) return { alertar: false, motivo: "nenhum sinal recebido ainda" };
  const ts = Date.parse(ultimo.ts);
  if (Number.isNaN(ts)) return { alertar: false, motivo: "sinal com data inválida" };
  const parado = agora.getTime() - ts;
  if (parado < LIMITE_SINAL_SUMIDO_MS) return { alertar: false, motivo: "sinal recente" };
  if (!ultimo.proximoFatal) return { alertar: false, motivo: "sem prazo fatal aberto no último sinal" };
  const prazo = Date.parse(ultimo.proximoFatal);
  if (Number.isNaN(prazo)) return { alertar: false, motivo: "prazo do sinal inválido" };
  if (prazo <= agora.getTime()) return { alertar: false, motivo: "prazo do último sinal já passou" };
  if (prazo - agora.getTime() > JANELA_PRAZO_MS) return { alertar: false, motivo: "prazo fatal além de 24 h" };
  if (estado.sinalTs === ultimo.ts && estado.avisoEm) {
    const desde = agora.getTime() - Date.parse(estado.avisoEm);
    if (desde < REPETIR_AVISO_MS) return { alertar: false, motivo: "aviso recente para este mesmo sinal" };
  }
  return { alertar: true, motivo: "sinal parado com prazo fatal próximo" };
}

// Tópico do sinal. Sem a variável não há sinal (recurso desligado). Mesmo formato do tópico de alerta; o usuário
// `tarefas` do ntfy só escreve em `tarefas-*`, então o nome deve começar com "tarefas-" e ter sufixo aleatório.
export function topicoVivo(env: Record<string, string | undefined> = process.env): string | null {
  const t = env.NTFY_TOPICO_VIVO?.trim();
  return t && /^[A-Za-z0-9_-]{1,64}$/.test(t) ? t : null;
}

// Publica o sinal. Nunca lança: falha de rede não pode derrubar o vigia (devolve o motivo para o log).
export async function enviarSinalVivo(
  sinal: SinalVivo,
  env: Record<string, string | undefined> = process.env,
  fetchFn: typeof fetch = fetch,
): Promise<{ enviado: boolean; motivo?: string }> {
  const topic = topicoVivo(env);
  if (!topic) return { enviado: false, motivo: "NTFY_TOPICO_VIVO ausente ou inválido (sinal desligado)" };
  const url = env.NTFY_URL;
  if (!url) return { enviado: false, motivo: "NTFY_URL ausente" };
  try {
    const r = await fetchFn(url.replace(/\/$/, ""), {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        ...(env.NTFY_TOKEN ? { Authorization: `Bearer ${env.NTFY_TOKEN}` } : {}),
      },
      // prioridade 1 (mínima) e sem tags: não toca nem vibra em quem assinar o tópico por engano.
      body: JSON.stringify({ topic, title: "vigia vivo", message: JSON.stringify(sinal), priority: 1 }),
    });
    return r.ok ? { enviado: true } : { enviado: false, motivo: `ntfy respondeu ${r.status}` };
  } catch (e) {
    return { enviado: false, motivo: (e as Error).message };
  }
}
