export type Frequencia = "daily" | "weekly" | "monthly" | "yearly";

export interface RegraRecorrencia {
  frequency: Frequencia;
  everyX: number;
  startDate: string; // "YYYY-MM-DD"
  repeatDays?: string[]; // só quando frequency==="weekly" — ex. ["seg","qua","sex"]
}

// Civil dates in local Date (T00:00:00, no toISOString); same convention
// as lib/bucket.ts and lib/today.ts, to avoid mixing timezones.
function paraDate(d: string): Date {
  return new Date(`${d}T00:00:00`);
}

function diffDias(a: string, b: string): number {
  const MS_POR_DIA = 24 * 60 * 60 * 1000;
  return Math.round((paraDate(b).getTime() - paraDate(a).getTime()) / MS_POR_DIA);
}

// Monday of the civil week containing `d` (getDay(): 0=Sunday..6=Saturday).
function segundaDaSemana(d: string): string {
  const data = paraDate(d);
  const dow = data.getDay();
  const deltaParaSegunda = dow === 0 ? -6 : 1 - dow;
  data.setDate(data.getDate() + deltaParaSegunda);
  const ano = data.getFullYear();
  const mes = String(data.getMonth() + 1).padStart(2, "0");
  const dia = String(data.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

const DIAS_SEMANA = ["dom", "seg", "ter", "qua", "qui", "sex", "sab"] as const;

function diaDaSemana(d: string): string {
  return DIAS_SEMANA[paraDate(d).getDay()];
}

function mesesEntre(a: string, b: string): number {
  const da = paraDate(a);
  const db = paraDate(b);
  return (db.getFullYear() - da.getFullYear()) * 12 + (db.getMonth() - da.getMonth());
}

export function shouldDo(data: string, regra: RegraRecorrencia): boolean {
  if (data < regra.startDate) return false;
  switch (regra.frequency) {
    case "daily":
      return diffDias(regra.startDate, data) % regra.everyX === 0;
    case "weekly": {
      if (!regra.repeatDays || regra.repeatDays.length === 0) return false;
      if (!regra.repeatDays.includes(diaDaSemana(data))) return false;
      const semanasEntre = diffDias(segundaDaSemana(regra.startDate), segundaDaSemana(data)) / 7;
      return semanasEntre % regra.everyX === 0;
    }
    case "monthly": {
      const ancora = paraDate(regra.startDate);
      const alvo = paraDate(data);
      // No rollover: a month without the anchor's day-of-month (e.g. anchor
      // day 31, a 30-day month) simply has no occurrence that month;
      // a deliberate cut (YAGNI) documented in design §3.1.
      if (alvo.getDate() !== ancora.getDate()) return false;
      return mesesEntre(regra.startDate, data) % regra.everyX === 0;
    }
    case "yearly": {
      const ancora = paraDate(regra.startDate);
      const alvo = paraDate(data);
      if (alvo.getDate() !== ancora.getDate() || alvo.getMonth() !== ancora.getMonth()) return false;
      return (alvo.getFullYear() - ancora.getFullYear()) % regra.everyX === 0;
    }
  }
}

function proximoDiaCivil(d: string): string {
  const data = paraDate(d);
  data.setDate(data.getDate() + 1);
  const ano = data.getFullYear();
  const mes = String(data.getMonth() + 1).padStart(2, "0");
  const dia = String(data.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

// Derived cache, recalculated on demand; NEVER persisted (design §12.10,
// reaffirmed in §0). The 400-day search limit avoids too long a loop if N
// comes in large and the rule rarely matches (e.g. yearly with a high everyX).
export function proximasOcorrencias(regra: RegraRecorrencia, aPartirDe: string, n = 6): string[] {
  const resultado: string[] = [];
  let d = aPartirDe < regra.startDate ? regra.startDate : aPartirDe;
  let tentativas = 0;
  while (resultado.length < n && tentativas < 400) {
    if (shouldDo(d, regra)) resultado.push(d);
    d = proximoDiaCivil(d);
    tentativas++;
  }
  return resultado;
}

export function regraDeTask(task: {
  frequency: string | null;
  everyX: number | null;
  startDate: string | null;
  repeatDays: string | null;
}): RegraRecorrencia | null {
  if (!task.frequency || !task.everyX || !task.startDate) return null;
  return {
    frequency: task.frequency as Frequencia,
    everyX: task.everyX,
    startDate: task.startDate,
    repeatDays: task.repeatDays ? (JSON.parse(task.repeatDays) as string[]) : undefined,
  };
}
