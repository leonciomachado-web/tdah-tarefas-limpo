import { listTasks, type Task } from "./tasks.ts";

export interface PendenciasDoDia {
  previstas: Task[];
  pendentes: Task[];
}

export async function pendenciasDoDia(hoje: string): Promise<PendenciasDoDia> {
  const todas = await listTasks({});
  const previstas = todas.filter((t) => t.plannedFor === hoje);
  const pendentes = previstas.filter((t) => t.status !== "done");
  return { previstas, pendentes };
}

// "Hidden entirely when all is well" principle (same as lib/digest.ts) +
// privacy rule (lib/digest.ts, finding from the review gate): only a
// count, never a task title (case/client name).
export function montarMensagemCheckinNoiteEnvio(pendencias: PendenciasDoDia): string | null {
  // Same rule as the day column (AgendaColuna): "waiting" lives in its own
  // lane, so it is left out of the day's count and mentioned apart.
  const aguardando = pendencias.pendentes.filter((t) => t.status === "waiting").length;
  const abertas = pendencias.pendentes.length - aguardando;
  if (abertas === 0) return null;
  const doDia = pendencias.previstas.length - aguardando;
  // Neutral wording on purpose (no nagging). The 23:30 closing only SUGGESTS a
  // new date (createSuggestion), it never moves the task by itself, and it
  // skips waiting tasks.
  const extra = aguardando > 0 ? `, mais ${aguardando} aguardando` : "";
  const alvo = aguardando > 0 ? " só as abertas" : "";
  return `${abertas} de ${doDia} tarefas de hoje em aberto${extra}. Às 23:30 o app sugere passar para amanhã${alvo}. Nada a fazer agora.`;
}

// Local HH:MM (America/Sao_Paulo), zero-padded; comparable lexicographically
// with Settings.workEnd (same format) to decide whether it's check-in time.
export function horaLocalHHMM(now: Date): string {
  const partes = new Intl.DateTimeFormat("en-US", {
    timeZone: "America/Sao_Paulo",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  }).formatToParts(now);
  const hora = partes.find((p) => p.type === "hour")?.value ?? "00";
  const minuto = partes.find((p) => p.type === "minute")?.value ?? "00";
  return `${hora.padStart(2, "0")}:${minuto.padStart(2, "0")}`;
}
