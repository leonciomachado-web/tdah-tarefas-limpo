import type { Settings } from "./settings.ts";

function minutosDoDia(hhmm: string): number {
  const [h, m] = hhmm.split(":").map(Number);
  return h * 60 + m;
}

type TaskDoDia = { estimateMin: number | null; plannedTime?: string | null; status?: string };

// §6.2: "waiting" has its own lane (Aguardando) and stays outside capacity;
// it neither counts toward the day's load nor does its timed slot deduct from the workday.
function foraDaCapacidade(t: TaskDoDia): boolean {
  return t.status === "waiting";
}

function temHora(t: TaskDoDia): boolean {
  return t.plannedTime != null;
}

export function capacidadeMin(
  settings: Pick<Settings, "workStart" | "workEnd" | "lunchMin">,
  tasksDoDia: TaskDoDia[] = []
): number {
  const jornada = minutosDoDia(settings.workEnd) - minutosDoDia(settings.workStart) - settings.lunchMin;
  const compromissosComHora = tasksDoDia
    .filter((t) => temHora(t) && !foraDaCapacidade(t))
    .reduce((soma, t) => soma + (t.estimateMin ?? 30), 0);
  return jornada - compromissosComHora;
}

export function cargaMin(tasksDoDia: TaskDoDia[]): number {
  return tasksDoDia
    .filter((t) => !temHora(t) && !foraDaCapacidade(t))
    .reduce((soma, t) => soma + (t.estimateMin ?? 30), 0);
}

export function percentualCarga(carga: number, capacidade: number): number {
  if (capacidade <= 0) return 100;
  return Math.round((carga / capacidade) * 100);
}

export function corDaCarga(percentual: number): "verde" | "ambar" | "vermelho" {
  if (percentual > 95) return "vermelho";
  if (percentual >= 80) return "ambar";
  return "verde";
}
