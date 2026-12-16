// Signature of what was last sent to Google Calendar for each task, so the
// calendar sync only rewrites the events that actually changed.
// State lives in a local file (outside the database): no migration, no effect
// on the server or on the MCP. If the file is missing or corrupt the only
// consequence is that every event is updated once.
import { createHash } from "node:crypto";
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

export interface TarefaParaAssinar {
  title: string;
  workspace: string | null;
  deadline: Date | string | null;
  deadlineTime: string | null;
}

// taskId -> signature of the title/workspace/deadline last sent to the calendar
export type EstadoAssinaturas = Record<string, string>;

export function assinaturaCalendario(t: TarefaParaAssinar): string {
  const deadline = t.deadline instanceof Date ? t.deadline.toISOString() : t.deadline;
  return createHash("sha1")
    .update(JSON.stringify([t.title, t.workspace, deadline, t.deadlineTime]))
    .digest("hex");
}

// Default: <repo root>/.calendario-sync-estado.json (git-ignored). Override with
// CALENDARIO_SYNC_ESTADO (used by the integration check with a copy of the DB).
export function caminhoEstadoPadrao(): string {
  return process.env.CALENDARIO_SYNC_ESTADO ?? fileURLToPath(new URL("../.calendario-sync-estado.json", import.meta.url));
}

export function carregarEstado(caminho: string): EstadoAssinaturas {
  try {
    if (!existsSync(caminho)) return {};
    const bruto: unknown = JSON.parse(readFileSync(caminho, "utf-8"));
    if (bruto === null || typeof bruto !== "object" || Array.isArray(bruto)) return {};
    const estado: EstadoAssinaturas = {};
    for (const [id, assinatura] of Object.entries(bruto as Record<string, unknown>)) {
      if (typeof assinatura === "string") estado[id] = assinatura;
    }
    return estado;
  } catch {
    return {};
  }
}

export function salvarEstado(caminho: string, estado: EstadoAssinaturas): void {
  const tmp = `${caminho}.tmp`;
  writeFileSync(tmp, JSON.stringify(estado, null, 2), "utf-8");
  renameSync(tmp, caminho);
}

export function tarefasAlteradas<T extends TarefaParaAssinar & { id: string }>(
  tarefas: T[],
  estado: EstadoAssinaturas,
): T[] {
  return tarefas.filter((t) => estado[t.id] !== assinaturaCalendario(t));
}
