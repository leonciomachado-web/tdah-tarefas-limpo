import { prisma, initPrisma } from "./prisma.ts";
import { closeOpenTimeEntry } from "./timeEntries.ts";

export interface TaskOcorrencia {
  id: string;
  taskId: string;
  date: string;
  isDue: boolean;
  completed: boolean;
  pausado: boolean;
  createdAt: Date;
}

export interface RegistrarOcorrenciaOpts {
  isDue: boolean;
  completed?: boolean;
  pausado?: boolean;
}

// Upsert by (taskId, date); idempotent: running the backfill/job twice for
// the same day doesn't duplicate a row, it only updates completed/pausado.
export async function registrarOcorrencia(
  taskId: string,
  date: string,
  opts: RegistrarOcorrenciaOpts
): Promise<TaskOcorrencia> {
  await initPrisma();
  return prisma.taskOcorrencia.upsert({
    where: { taskId_date: { taskId, date } },
    update: {
      ...(opts.completed !== undefined && { completed: opts.completed }),
      ...(opts.pausado !== undefined && { pausado: opts.pausado }),
    },
    create: {
      taskId,
      date,
      isDue: opts.isDue,
      completed: opts.completed ?? false,
      pausado: opts.pausado ?? false,
    },
  });
}

// Shortcut used by manual acceptance in the UI (Task 12); the UI only lets
// you mark an occurrence that already showed up as due today, so isDue:true
// is safe.
//
// Phase 3: this is the FOURTH path that marks work as done (the other three
// are completeTask/updateTask(status:"done")/MCP, which already close the
// timer); "Executada" on a recurring card goes through here, not through
// completeTask or updateTask, and without this closing step the timer would
// stay open until the 6h cutoff or until the next "resume" on another task
// stamps endedAt=now (real idle time counted as work). Finding from the
// final gate (Opus, Task 13); same class of bug Task 4 already treated as
// blocking for the other three paths.
export async function marcarOcorrencia(taskId: string, date: string, completed: boolean): Promise<TaskOcorrencia> {
  if (completed) await closeOpenTimeEntry(taskId, "executada");
  return registrarOcorrencia(taskId, date, { isDue: true, completed });
}

export async function getOcorrencia(taskId: string, date: string): Promise<TaskOcorrencia | null> {
  await initPrisma();
  return prisma.taskOcorrencia.findUnique({ where: { taskId_date: { taskId, date } } });
}

export async function listOcorrenciasNoIntervalo(
  taskIds: string[],
  de: string,
  ate: string
): Promise<TaskOcorrencia[]> {
  await initPrisma();
  if (taskIds.length === 0) return [];
  return prisma.taskOcorrencia.findMany({
    where: { taskId: { in: taskIds }, date: { gte: de, lte: ate } },
  });
}
