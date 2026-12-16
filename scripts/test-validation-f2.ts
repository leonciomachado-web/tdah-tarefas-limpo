import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.validation-f2-test.db");

const { prisma, initPrisma } = await import("../lib/prisma.ts");
await initPrisma();

// Task gains the 4 recurrence fields — creates a full recurring task.
const recorrente = await prisma.task.create({
  data: {
    title: "regar planta",
    workspace: "pessoal",
    frequency: "daily",
    everyX: 1,
    startDate: "2026-08-01",
  },
});
ok(recorrente.frequency === "daily", "Task.frequency gravado");
ok(recorrente.everyX === 1, "Task.everyX gravado");
ok(recorrente.startDate === "2026-08-01", "Task.startDate gravado");
ok(recorrente.repeatDays === null, "Task.repeatDays é opcional, null por default");

// TaskOcorrencia — unique(taskId, date), idempotent via upsert.
await prisma.taskOcorrencia.create({
  data: { taskId: recorrente.id, date: "2026-08-01", isDue: true, completed: true },
});
const ocorrencias = await prisma.taskOcorrencia.findMany({ where: { taskId: recorrente.id } });
ok(ocorrencias.length === 1 && ocorrencias[0].completed === true, "TaskOcorrencia gravada");
let falhouDuplicata = false;
try {
  await prisma.taskOcorrencia.create({ data: { taskId: recorrente.id, date: "2026-08-01", isDue: true } });
} catch {
  falhouDuplicata = true;
}
ok(falhouDuplicata, "@@unique([taskId, date]) rejeita segunda linha pro mesmo dia");

// IcsCacheExterno — single row (id fixed at 1).
const cache = await prisma.icsCacheExterno.create({
  data: { id: 1, url: "https://example.com/cal.ics", fetchedAt: new Date(0), eventosJson: "[]" },
});
ok(cache.id === 1, "IcsCacheExterno é linha única (id=1)");

// JobRun — no unique constraint, multiple rows per (jobName, scheduledFor) are allowed.
const run1 = await prisma.jobRun.create({
  data: { jobName: "digest", scheduledFor: "2026-08-01", startedAt: new Date(), status: "ok" },
});
ok(run1.status === "ok", "JobRun gravado");

// Settings.pausedUntil
const settings = await prisma.settings.upsert({
  where: { id: 1 },
  update: { pausedUntil: "2026-08-10" },
  create: { id: 1, pausedUntil: "2026-08-10" },
});
ok(settings.pausedUntil === "2026-08-10", "Settings.pausedUntil gravado");

// WorkLog.summary now accepts null (backstop stub).
const stub = await prisma.workLog.create({
  data: { sessionId: "s-backstop", cwd: "E:\\work\\produtos\\tarefas", summary: null, source: "backstop" },
});
ok(stub.summary === null, "WorkLog.summary aceita null (stub do backstop)");

report();
