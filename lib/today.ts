const SAO_PAULO_TZ = "America/Sao_Paulo";

export function todayCivilDate(now: Date = new Date()): string {
  // en-CA formats as YYYY-MM-DD — the one locale where that's the default.
  return new Intl.DateTimeFormat("en-CA", {
    timeZone: SAO_PAULO_TZ,
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  }).format(now);
}

export function isOverdue(dueDate: string, today: string = todayCivilDate()): boolean {
  return dueDate < today;
}

export function isDueToday(dueDate: string, today: string = todayCivilDate()): boolean {
  return dueDate === today;
}

// 2026-11-30: GET /api/tasks?view=agenda com `to` invalido (ex.: "👍") ou
// janela enorme (0001-01-01 a 9999-12-31) prendia o laco de dias da rota
// (comparacao de texto `d <= to`) e TRAVAVA o servidor inteiro. Achado pela
// gravacao do projeto Rust (rust-anything app record). A UI pede no maximo 7
// dias (modo semana); 366 deixa folga para um ano.
export const MAX_DIAS_AGENDA = 366;

function dataCivilValida(d: unknown): d is string {
  if (typeof d !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(d)) return false;
  const data = new Date(`${d}T00:00:00Z`);
  return !Number.isNaN(data.getTime()) && data.toISOString().slice(0, 10) === d;
}

// Lanca Error (a rota converte em 400) se from/to nao forem datas civis reais,
// se to < from ou se a janela passar de MAX_DIAS_AGENDA dias.
export function validarJanelaAgenda(from: unknown, to: unknown): { from: string; to: string } {
  if (!dataCivilValida(from) || !dataCivilValida(to)) {
    throw new Error("from e to devem ser datas validas no formato AAAA-MM-DD");
  }
  if (to < from) throw new Error("to nao pode ser anterior a from");
  const dias = (Date.parse(`${to}T00:00:00Z`) - Date.parse(`${from}T00:00:00Z`)) / 86_400_000 + 1;
  if (dias > MAX_DIAS_AGENDA) throw new Error(`janela da agenda limitada a ${MAX_DIAS_AGENDA} dias`);
  return { from, to };
}

export function proximoDiaCivil(d: string): string {
  const proximo = new Date(`${d}T00:00:00`);
  proximo.setDate(proximo.getDate() + 1);
  const ano = proximo.getFullYear();
  const mes = String(proximo.getMonth() + 1).padStart(2, "0");
  const dia = String(proximo.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

export function belongsInHoje(
  task: { plannedFor: string | null; status: string },
  today: string = todayCivilDate()
): boolean {
  if (task.plannedFor) {
    return isDueToday(task.plannedFor, today) || isOverdue(task.plannedFor, today);
  }
  return task.status === "doing";
}
