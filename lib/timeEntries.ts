import { prisma, initPrisma } from "./prisma.ts";
import type { EndReason } from "./validation.ts";
import { raizDoCaso, tarefasDoCaso, registrarMarco } from "./casos.ts";

// Per-task work timer: open/close/sum (design §2.2,
// prisma/schema.prisma:144-162, model TimeEntry).
//
// DELIBERATELY SILENT PHILOSOPHY: a timer left open and forgotten (Claude
// closed with no "postponed"/"done", machine shut down, etc.) gets cut
// automatically at 6h of duration; no confirmation asked, no interactive
// prompt, no "is this still running?" question. The interactive
// confirmation alternative was CONSIDERED AND REJECTED (decided
// 2026-08-05, design §7.4); don't "fix" this thinking it's an oversight,
// it's a deliberate choice, the same spirit as the silent cutoff of
// SEIS_HORAS_MS in lib/jobBackstop.ts:6 and the named rationales in
// jobDigest.ts:11 / jobVerificarDigest.ts:8.

// Mirrors SEIS_HORAS_MS from lib/jobBackstop.ts:6; same cap, same
// reasoning ("past 6h without closing, presumed forgotten"), but its own
// constant because a task timer and a session stub are two different
// domains (not worth coupling them just because they share the same
// numeric value today).
export const TOLERANCIA_TIMER_MS = 6 * 60 * 60 * 1000;

// Closes every open entry (endedAt:null) whose start has already passed
// the 6h cap, stamping endedAt = startedAt + TOLERANCIA_TIMER_MS, NEVER
// `agora`. Stamping the cap (not the moment someone noticed) is what makes
// the cutoff "silent": the recorded duration is always exactly 6h, not the
// real 7h, 20h, or 3 days the entry sat open and forgotten.
//
// Shared with Task 3's daily job; it's the SAME function, called both
// lazily (here, when opening a new timer) and proactively by the job, so
// there aren't two cutoff implementations that could diverge.
export async function cortarEntradasVencidas(agora: Date): Promise<number> {
  await initPrisma();
  const limite = new Date(agora.getTime() - TOLERANCIA_TIMER_MS);
  // find-then-update in a transaction: without this, two concurrent calls
  // could read the same list of overdue entries before either writes,
  // closing the same entry twice (harmless, but not atomic) or, worse,
  // racing with startTimeEntry and letting the cutoff miss an entry that
  // was being opened/closed at the same instant.
  return prisma.$transaction(async (tx) => {
    const vencidas = await tx.timeEntry.findMany({
      where: { endedAt: null, startedAt: { lt: limite } },
    });
    for (const entrada of vencidas) {
      await tx.timeEntry.update({
        where: { id: entrada.id },
        data: {
          endedAt: new Date(entrada.startedAt.getTime() + TOLERANCIA_TIMER_MS),
          endReason: "corte_automatico",
        },
      });
    }
    return vencidas.length;
  });
}

export interface TimeEntry {
  id: string;
  taskId: string;
  startedAt: Date;
  endedAt: Date | null;
  endReason: string | null;
}

// Opens a timer for `taskId`. Rules, in this order:
// 1. Lazily cuts off any overdue entries (>6h) before deciding anything
//    else; ensures the "remaining open entry", if any, is genuine (not a
//    forgotten leftover).
// 2. If an open entry remains for the SAME task, reuse it (idempotent;
//    reopening a task whose timer is already running doesn't duplicate a row).
// 3. If an open entry remains for ANOTHER task, close it with
//    "corte_automatico" and open a new one for `taskId`; invariant: at
//    most 1 open entry in the whole database, always.
// 4. Validates the task exists; if it doesn't, returns null without
//    throwing (best-effort is the caller's responsibility, but even the
//    "raw" version doesn't throw for an invalid taskId, it only signals via null).
export async function startTimeEntry(taskId: string): Promise<TimeEntry | null> {
  await initPrisma();

  const task = await prisma.task.findUnique({ where: { id: taskId } });
  if (!task) return null;

  const agora = new Date();
  await cortarEntradasVencidas(agora);

  // find-then-close-then-create in ONE transaction: without this, two
  // nearly simultaneous calls to startTimeEntry (different tasks) could
  // both read the same open entry before either writes, each closing it
  // and creating its own; resulting in 2 open entries and violating the
  // "at most 1 open, globally" invariant. The interactive transaction
  // serializes this read-then-write against any other concurrent call
  // (SQLite only allows one writer at a time).
  const resultado = await prisma.$transaction(async (tx) => {
    const aberta = await tx.timeEntry.findFirst({ where: { endedAt: null } });
    if (aberta) {
      if (aberta.taskId === taskId) {
        return { entrada: aberta, novaCriacao: false };
      }
      // "corte_automatico" is reused here as the generic reason for a
      // system-driven (not user-driven) automatic closure; there's no
      // third reason just for "switched tasks"; see TIME_ENTRY_END_REASONS
      // in lib/validation.ts. The 6h cap doesn't apply (the entry may be
      // seconds old), but the REASON is the same: a closure not requested
      // by the user via "done"/"postponed".
      await tx.timeEntry.update({
        where: { id: aberta.id },
        data: { endedAt: agora, endReason: "corte_automatico" },
      });
    }

    const nova = await tx.timeEntry.create({ data: { taskId, startedAt: agora } });
    return { entrada: nova, novaCriacao: true };
  });

  // "comecou" milestone (lib/casos.ts, Task 8): only when this
  // call actually OPENED a new entry (not an idempotent reopen of the same
  // task) and only if it's the FIRST TimeEntry of the whole case (any of
  // its tasks, not just `taskId`). A task outside any case (null root)
  // gets no milestone; there's nowhere to write it. Wrapped in try/catch
  // with a log: a failure recording the milestone must NEVER block the timer from opening.
  if (resultado.novaCriacao) {
    try {
      const raiz = await raizDoCaso(taskId);
      if (raiz) {
        const tarefas = await tarefasDoCaso(raiz.id);
        const idsCaso = tarefas.map((t) => t.id);
        const totalEntradasDoCaso = await prisma.timeEntry.count({ where: { taskId: { in: idsCaso } } });
        if (totalEntradasDoCaso === 1) {
          await registrarMarco(raiz.id, "comecou", resultado.entrada.startedAt);
        }
      }
    } catch (err) {
      console.error("startTimeEntry: falha ao registrar marco comecou", err);
    }
  }

  return resultado.entrada;
}

// A version that NEVER throws; this is what protects the "open Claude"
// hook (or any caller that can't get stuck over a timer). Logs to
// console.error (never a silent catch{}) and returns void in every case:
// success, missing taskId, invalid taskId, or a database error.
export async function startTimeEntryBestEffort(taskId?: string): Promise<void> {
  if (!taskId) return;
  try {
    await startTimeEntry(taskId);
  } catch (err) {
    console.error("startTimeEntryBestEffort: falha ao abrir timer", err);
  }
}

// Closes `taskId`'s open entry with the given reason. Returns null (no-op)
// if there's no open entry for that task; never throws, even for a
// nonexistent taskId.
export async function closeOpenTimeEntry(taskId: string, reason: EndReason): Promise<TimeEntry | null> {
  await initPrisma();
  // find-then-update in a transaction: avoids closing an entry that was
  // already closed (or replaced) by another concurrent call between the
  // find and the update.
  return prisma.$transaction(async (tx) => {
    const aberta = await tx.timeEntry.findFirst({ where: { taskId, endedAt: null } });
    if (!aberta) return null;
    return tx.timeEntry.update({
      where: { id: aberta.id },
      data: { endedAt: new Date(), endReason: reason },
    });
  });
}

// Same idea, but with no task filter; closes the single open entry in the
// whole database (invariant: at most 1). Used only when the caller
// doesn't know (or doesn't need to know) which task it is.
export async function closeAnyOpenTimeEntry(reason: EndReason): Promise<TimeEntry | null> {
  await initPrisma();
  // Same protection as closeOpenTimeEntry: find-then-update in a transaction.
  return prisma.$transaction(async (tx) => {
    const aberta = await tx.timeEntry.findFirst({ where: { endedAt: null } });
    if (!aberta) return null;
    return tx.timeEntry.update({
      where: { id: aberta.id },
      data: { endedAt: new Date(), endReason: reason },
    });
  });
}

// Sums the duration of all of a task's ALREADY CLOSED cycles. An entry
// still open (endedAt:null) never enters the sum; it doesn't invent time
// that hasn't finished counting yet.
export async function sumTimeEntriesMs(taskId: string): Promise<number> {
  await initPrisma();
  const fechadas = await prisma.timeEntry.findMany({
    where: { taskId, endedAt: { not: null } },
  });
  return fechadas.reduce((total, entrada) => total + (entrada.endedAt!.getTime() - entrada.startedAt.getTime()), 0);
}
