import { prisma, initPrisma } from "./prisma.ts";
import {
  assertValidWorkspace,
  assertValidStatus,
  assertRecorrenteSemPlannedFor,
  type Workspace,
  type Status,
  type EventoOrigem,
} from "./validation.ts";
import { closeOpenTimeEntry } from "./timeEntries.ts";
import { todayCivilDate, proximoDiaCivil } from "./today.ts";
import { limparLinha, limparTexto, validarSourcePath } from "./sanitizar.ts";
import { raizDoCaso, tarefasDoCaso, ultimaDaCadeia, registrarMarco } from "./casos.ts";

// "entregou" milestone (lib/casos.ts, Task 8): only when the completed
// task is the LAST one in its case's dependsOnId chain (not when the root
// is completed, if the root isn't also the last). A task outside any case
// (null root) gets no milestone. Same try/catch-with-log pattern as
// `startTimeEntry` (lib/timeEntries.ts): a failure recording the milestone
// must NEVER block the task's completion. Called by completeTask and by
// updateTask's status:"done" branch, the two paths that already close the timer.
async function registrarMarcoEntregaSeForUltimaDaCadeia(taskId: string, completedAt: Date): Promise<void> {
  try {
    const raiz = await raizDoCaso(taskId);
    if (!raiz) return;
    const tarefas = await tarefasDoCaso(raiz.id);
    const folha = ultimaDaCadeia(tarefas);
    if (folha && folha.id === taskId) {
      await registrarMarco(raiz.id, "entregou", completedAt);
    }
  } catch (err) {
    console.error("registrarMarcoEntregaSeForUltimaDaCadeia: falha ao registrar marco entregou", err);
  }
}

export interface Task {
  id: string;
  title: string;
  description: string | null;
  workspace: string;
  status: string;
  order: number;
  createdAt: Date;
  completedAt: Date | null;
  plannedFor: string | null;
  plannedTime: string | null;
  deadline: string | null;
  deadlineTime: string | null;
  estimateMin: number | null;
  sourcePath: string | null;
  priority: string | null;
  parentId: string | null;
  dependsOnId: string | null;
  sourceSessionId: string | null;
  frequency: string | null;
  everyX: number | null;
  startDate: string | null;
  repeatDays: string | null;
  goalId: string | null;
}

export interface CreateTaskInput {
  title: string;
  workspace: string;
  description?: string;
  plannedFor?: string;
  plannedTime?: string;
  deadline?: string;
  deadlineTime?: string;
  estimateMin?: number;
  sourcePath?: string;
  priority?: string | null;
  parentId?: string | null;
  dependsOnId?: string | null;
  frequency?: string | null;
  everyX?: number | null;
  startDate?: string | null;
  repeatDays?: string | null; // JSON — validação de shape fica em lib/validation.ts se um dia a UI expuser edição direta
  goalId?: string | null;
}

// Audit trail: 1 TaskEvento row per field actually changed (never per
// call; an update that changes 3 fields generates 3 rows). No noise: if
// the new value equals the old one, nothing gets recorded. `origem`
// distinguishes "ui" (direct panel/PATCH) from "mcp" (an MCP tool called by an agent).
async function registrarEvento(
  taskId: string,
  campo: string,
  valorAntigo: unknown,
  valorNovo: unknown,
  origem: EventoOrigem,
): Promise<void> {
  const antigo = valorAntigo === null || valorAntigo === undefined ? null : String(valorAntigo);
  const novo = valorNovo === null || valorNovo === undefined ? null : String(valorNovo);
  if (antigo === novo) return;
  await prisma.taskEvento.create({ data: { taskId, campo, valorAntigo: antigo, valorNovo: novo, origem } });
}

export async function createTask(input: CreateTaskInput, origem: EventoOrigem = "ui"): Promise<Task> {
  await initPrisma();
  const workspace = assertValidWorkspace(input.workspace);
  const title = limparLinha(input.title);
  if (!title) throw new Error("title não pode ser vazio");
  assertRecorrenteSemPlannedFor(input.frequency, input.plannedFor);
  const task = await prisma.task.create({
    data: {
      title,
      description: input.description != null ? limparTexto(input.description) : null,
      workspace,
      plannedFor: input.plannedFor ?? null,
      plannedTime: input.plannedTime ?? null,
      deadline: input.deadline ?? null,
      deadlineTime: input.deadlineTime ?? null,
      estimateMin: input.estimateMin ?? null,
      sourcePath: input.sourcePath != null ? validarSourcePath(input.sourcePath) : null,
      priority: input.priority ?? null,
      parentId: input.parentId ?? null,
      dependsOnId: input.dependsOnId ?? null,
      frequency: input.frequency ?? null,
      everyX: input.everyX ?? null,
      startDate: input.startDate ?? null,
      repeatDays: input.repeatDays ?? null,
      goalId: input.goalId ?? null,
    },
  });
  await registrarEvento(task.id, "criada", null, task.title, origem);
  return task;
}

export interface ListTasksFilter {
  workspace?: string;
  status?: string;
  dueBefore?: string;
}

export async function listTasks(filter: ListTasksFilter = {}): Promise<Task[]> {
  await initPrisma();
  const where: Record<string, unknown> = {};
  if (filter.workspace) where.workspace = assertValidWorkspace(filter.workspace);
  if (filter.status) where.status = assertValidStatus(filter.status);
  if (filter.dueBefore) where.plannedFor = { lte: filter.dueBefore };
  return prisma.task.findMany({
    where,
    orderBy: [{ order: "asc" }, { createdAt: "asc" }],
  });
}

// For a recurring task (frequency != null), completing/status="done" comes
// to mean "archive the rule" (stop generating new due occurrences), NEVER
// "did it today"; that's recorded in TaskOcorrencia via
// lib/ocorrencias.ts::marcarOcorrencia, called separately by the UI/route
// (design §7.1, approved 2026-07-31). completeTask() needs no special
// branch: the "archive" effect already IS status:"done"'s current effect.
export async function completeTask(id: string, origem: EventoOrigem = "ui"): Promise<Task> {
  await initPrisma();
  const antes = await prisma.task.findUniqueOrThrow({ where: { id } });
  const task = await prisma.task.update({
    where: { id },
    data: { status: "done", completedAt: new Date() },
  });
  await registrarEvento(id, "status", antes.status, "done", origem);
  await closeOpenTimeEntry(id, "executada");
  await registrarMarcoEntregaSeForUltimaDaCadeia(id, task.completedAt!);
  return task;
}

export interface UpdateTaskInput {
  title?: string;
  description?: string | null;
  workspace?: string;
  status?: string;
  plannedFor?: string | null;
  plannedTime?: string | null;
  deadline?: string | null;
  deadlineTime?: string | null;
  estimateMin?: number | null;
  sourcePath?: string | null;
  order?: number;
  priority?: string | null;
  parentId?: string | null;
  dependsOnId?: string | null;
  frequency?: string | null;
  everyX?: number | null;
  startDate?: string | null;
  repeatDays?: string | null; // JSON — validação de shape fica em lib/validation.ts se um dia a UI expuser edição direta
  goalId?: string | null;
}

// Pure, no I/O; they take the task list already loaded by the caller, so
// the cycle guard isn't coupled to a specific query.

export function isBlocked(task: Task, allTasks: Task[]): boolean {
  if (!task.dependsOnId) return false;
  const dependencia = allTasks.find((t) => t.id === task.dependsOnId);
  return dependencia ? dependencia.status !== "done" : false;
}

// `campo` picks which chain to walk: "dependsOnId" (the
// dependency/sequencing graph) or "parentId" (the decomposition tree).
// These are two independent relations; a cycle in one doesn't imply a
// cycle in the other, so each guard in updateTask calls this function with
// the right field for whichever field is being changed, never reusing one
// field's chain to validate the other.
export function wouldCreateCycle(
  taskId: string,
  novoValorId: string,
  allTasks: Task[],
  campo: "dependsOnId" | "parentId" = "dependsOnId",
): boolean {
  let atual = allTasks.find((t) => t.id === novoValorId);
  const visitados = new Set<string>();
  while (atual) {
    if (atual.id === taskId) return true;
    if (visitados.has(atual.id)) return false; // ciclo pré-existente alhures — não é este caso
    visitados.add(atual.id);
    const proximoId = campo === "dependsOnId" ? atual.dependsOnId : atual.parentId;
    atual = proximoId ? allTasks.find((t) => t.id === proximoId) : undefined;
  }
  return false;
}

export async function updateTask(id: string, input: UpdateTaskInput, origem: EventoOrigem = "ui"): Promise<Task> {
  await initPrisma();
  const antes = await prisma.task.findUniqueOrThrow({ where: { id } });
  const data: Record<string, unknown> = {};
  if (input.title !== undefined) {
    const title = limparLinha(input.title);
    if (!title) throw new Error("title não pode ser vazio");
    data.title = title;
  }
  if (input.description !== undefined) data.description = input.description === null ? null : limparTexto(input.description);
  if (input.workspace !== undefined) data.workspace = assertValidWorkspace(input.workspace);
  if (input.status !== undefined) {
    data.status = assertValidStatus(input.status);
    data.completedAt = input.status === "done" ? new Date() : null;
  }
  if (input.plannedFor !== undefined) data.plannedFor = input.plannedFor;
  if (input.plannedTime !== undefined) data.plannedTime = input.plannedTime;
  if (input.deadline !== undefined) data.deadline = input.deadline;
  if (input.deadlineTime !== undefined) data.deadlineTime = input.deadlineTime;
  if (input.estimateMin !== undefined) data.estimateMin = input.estimateMin;
  if (input.sourcePath !== undefined) data.sourcePath = input.sourcePath === null ? null : validarSourcePath(input.sourcePath);
  if (input.order !== undefined) data.order = input.order;
  if (input.priority !== undefined) data.priority = input.priority;
  if (input.frequency !== undefined) data.frequency = input.frequency;
  if (input.everyX !== undefined) data.everyX = input.everyX;
  if (input.startDate !== undefined) data.startDate = input.startDate;
  if (input.repeatDays !== undefined) data.repeatDays = input.repeatDays;

  // Only when the PATCH touches one of the two fields, so that an old row that
  // already has both stays editable (and can be fixed with plannedFor:null).
  if (input.plannedFor !== undefined || input.frequency !== undefined) {
    assertRecorrenteSemPlannedFor(
      input.frequency !== undefined ? input.frequency : antes.frequency,
      input.plannedFor !== undefined ? input.plannedFor : antes.plannedFor,
    );
  }

  // Cycle guards: only loads allTasks if there's actually a new chain to
  // validate (clearing the field, i.e. setting null, never creates a cycle).
  if ((input.parentId !== undefined && input.parentId !== null) ||
      (input.dependsOnId !== undefined && input.dependsOnId !== null)) {
    const allTasks = await listTasks({});
    if (input.parentId !== undefined && input.parentId !== null) {
      if (wouldCreateCycle(id, input.parentId, allTasks, "parentId")) {
        throw new Error("parentId criaria um ciclo na árvore de decomposição");
      }
    }
    if (input.dependsOnId !== undefined && input.dependsOnId !== null) {
      if (wouldCreateCycle(id, input.dependsOnId, allTasks, "dependsOnId")) {
        throw new Error("dependsOnId criaria um ciclo no grafo de dependências");
      }
    }
  }
  if (input.parentId !== undefined) data.parentId = input.parentId;
  if (input.dependsOnId !== undefined) data.dependsOnId = input.dependsOnId;
  if (input.goalId !== undefined) data.goalId = input.goalId;

  const task = await prisma.task.update({ where: { id }, data });

  // One event per field actually present in the PATCH (registrarEvento
  // already ignores it on its own when the value didn't really change);
  // `completedAt` doesn't become its own event, it's a side effect of
  // `status`, already covered above.
  for (const campo of Object.keys(data)) {
    if (campo === "completedAt") continue;
    await registrarEvento(id, campo, (antes as Record<string, unknown>)[campo], data[campo], origem);
  }

  // TarefaDetalhe.tsx (the "Mark as done" button on the detail panel) calls
  // updateTask({status:"done"}) directly, NEVER completeTask; without this
  // mirror here, the timer would leak through a path used every day (only
  // the card's button, which goes through completeTask, would close the
  // timer). Restricted to the todo→done transition (not to every update
  // where status is already "done" today, nor to the done→todo reversal):
  // reopening shouldn't reopen the timer, only the "resume" button does that.
  if (input.status === "done" && antes.status !== "done") {
    await closeOpenTimeEntry(id, "executada");
    await registrarMarcoEntregaSeForUltimaDaCadeia(id, task.completedAt!);
  }

  return task;
}

// "Postpone" is an action distinct from "done": it doesn't mark completed,
// doesn't mark abandoned, NEVER touches `deadline` (an external hard
// deadline; same rule as drag-and-drop). On a RECURRING task it only closes
// the timer: recurring tasks have the invariant `plannedFor = null`
// (TarefaCard.tsx:40-46), and moving the date would break the recurrence
// rule. Decided 2026-08-05.
export async function adiarTask(id: string, origem: EventoOrigem = "ui"): Promise<Task> {
  await initPrisma();
  const antes = await prisma.task.findUniqueOrThrow({ where: { id } });
  await closeOpenTimeEntry(id, "adiada");
  if (antes.frequency !== null) return antes;         // recorrente: só o timer
  const hoje = todayCivilDate();
  const base = antes.plannedFor && antes.plannedFor > hoje ? antes.plannedFor : hoje;
  return updateTask(id, { plannedFor: proximoDiaCivil(base) }, origem);
}

export async function listEventos(taskId: string) {
  await initPrisma();
  return prisma.taskEvento.findMany({ where: { taskId }, orderBy: { createdAt: "desc" } });
}

export interface TaskEstagnada {
  id: string;
  title: string;
  workspace: string;
  ultimaAtividade: Date; // max(TaskEvento.createdAt) do evento mais recente, ou Task.createdAt se nunca houve evento
  diasParado: number;
}

const LIMIAR_ESTAGNACAO_DIAS = 30;

// An active task (status outside "done"/"waiting") with no TaskEvento in
// the last 30 days. "waiting" is excluded on purpose (a finding from the
// review gate): it's the dominant status in the real user workflow; a
// delivered item sits waiting weeks for the client's reply, and without
// this exclusion the digest would repeat forever, every day, exactly the
// tasks stalled because of third parties, not negligence.
// Recurring tasks (frequency != null) are excluded on purpose: "doing" a
// recurrence writes a TaskOcorrencia (lib/ocorrencias.ts::marcarOcorrencia),
// NEVER a TaskEvento; without this exclusion, a daily task done every
// single day would show up as "stagnant for 30 days" even while being used
// daily. The `eventos[0]?.createdAt ?? createdAt` fallback is a safety net
// for a task with no TaskEvento at all (outside createTask's normal path,
// which already writes a "criada" event on creation; a script/seed/future migration).
export async function listTasksEstagnadas(agora: Date = new Date()): Promise<TaskEstagnada[]> {
  await initPrisma();
  const MS_DIA = 24 * 60 * 60 * 1000;
  const ativas = await prisma.task.findMany({
    where: { status: { notIn: ["done", "waiting"] }, frequency: null },
    include: { eventos: { orderBy: { createdAt: "desc" }, take: 1 } },
  });
  return ativas
    .map((t) => {
      const ultimaAtividade = t.eventos[0]?.createdAt ?? t.createdAt;
      const diasParado = Math.floor((agora.getTime() - ultimaAtividade.getTime()) / MS_DIA);
      return { id: t.id, title: t.title, workspace: t.workspace, ultimaAtividade, diasParado };
    })
    .filter((t) => t.diasParado >= LIMIAR_ESTAGNACAO_DIAS)
    .sort((a, b) => a.ultimaAtividade.getTime() - b.ultimaAtividade.getTime()); // mais antiga primeiro
}

function normalizar(s: string): string {
  return s
    .normalize("NFD")
    .replace(new RegExp("[\\u0300-\\u036f]", "g"), "")
    .toLowerCase();
}

// Substring search on title/description, over ALL tasks (regardless of
// status; includes completed ones, it's precisely meant to find old
// stuff). Normalizes accent+case on both sides in JS instead of relying on
// Prisma's `contains`/`mode:"insensitive"` (SQLite doesn't support
// accent-aware case-insensitivity via the query engine); the dataset is
// personal and small, filtering in memory is simple and correct in both languages.
export async function searchTasks(query: string): Promise<Task[]> {
  await initPrisma();
  const alvo = normalizar(query.trim());
  if (!alvo) return [];
  const todas = await prisma.task.findMany({ orderBy: [{ updatedAt: "desc" }] });
  return todas.filter(
    (t) => normalizar(t.title).includes(alvo) || (t.description ? normalizar(t.description).includes(alvo) : false),
  );
}
