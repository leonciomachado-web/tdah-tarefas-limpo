import type { Settings } from "./settings.ts";

function minutosDoDia(hhmm: string): number {
  const [h, m] = hhmm.split(":").map(Number);
  return h * 60 + m;
}

type TaskDoDia = { estimateMin: number | null; plannedTime?: string | null; status?: string; externo?: boolean };

// §6.2: "waiting" has its own lane (Aguardando) and stays outside capacity;
// it neither counts toward the day's load nor does its timed slot deduct from the workday.
function foraDaCapacidade(t: TaskDoDia): boolean {
  return t.status === "waiting";
}

function temHora(t: TaskDoDia): boolean {
  return t.plannedTime != null;
}

// Minutes counted more than once in the sum below, when time-set items overlap.
// Only well-formed items ("HH:MM" and a positive duration) take part.
function minutosRepetidos(comHora: TaskDoDia[]): number {
  const faixas: [number, number][] = [];
  for (const t of comHora) {
    const min = t.estimateMin ?? 30;
    if (typeof t.plannedTime !== "string" || !/^\d{2}:\d{2}$/.test(t.plannedTime)) continue;
    if (typeof min !== "number" || !Number.isFinite(min) || min <= 0) continue;
    const inicio = minutosDoDia(t.plannedTime);
    faixas.push([inicio, inicio + min]);
  }
  faixas.sort((a, b) => a[0] - b[0]);
  let repetidos = 0;
  let ocupadoAte = -Infinity;
  for (const [inicio, fim] of faixas) {
    if (inicio < ocupadoAte) repetidos += Math.min(fim, ocupadoAte) - inicio;
    ocupadoAte = Math.max(ocupadoAte, fim);
  }
  return repetidos;
}

export function capacidadeMin(
  settings: Pick<Settings, "workStart" | "workEnd" | "lunchMin">,
  tasksDoDia: TaskDoDia[] = []
): number {
  const jornada = minutosDoDia(settings.workEnd) - minutosDoDia(settings.workStart) - settings.lunchMin;
  const comHora = tasksDoDia.filter((t) => temHora(t) && !foraDaCapacidade(t));
  const compromissosComHora = comHora.reduce((soma, t) => soma + (t.estimateMin ?? 30), 0);
  return jornada - (compromissosComHora - minutosRepetidos(comHora));
}

// A calendar event without a time is an all-day one (holiday, birthday): it is
// shown for information and adds no load.
export function cargaMin(tasksDoDia: TaskDoDia[]): number {
  return tasksDoDia
    .filter((t) => !temHora(t) && !foraDaCapacidade(t) && t.externo !== true)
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
