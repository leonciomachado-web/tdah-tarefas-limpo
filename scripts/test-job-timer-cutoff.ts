import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-timer-cutoff-test.db");

const { createTask } = await import("../lib/tasks.ts");
const { prisma } = await import("../lib/prisma.ts");
const { runJobTimerCutoff } = await import("../lib/jobTimerCutoff.ts");
const { getJobRun } = await import("../lib/jobrun.ts");
const { todayCivilDate } = await import("../lib/today.ts");

const t = await createTask({ title: "esquecida", workspace: "financas" });
const agora = Date.now();
const velha = await prisma.timeEntry.create({ data: { taskId: t.id, startedAt: new Date(agora - 9 * 3600_000) } });
const recente = await prisma.timeEntry.create({ data: { taskId: t.id, startedAt: new Date(agora - 30 * 60_000) } });

const r = await runJobTimerCutoff(agora);
ok(r.status === "ok", "job termina com status ok");
ok(r.entradasCortadas === 1, "corta só a entrada com mais de 6h");

const v = await prisma.timeEntry.findUniqueOrThrow({ where: { id: velha.id } });
ok(v.endReason === "corte_automatico", "entrada velha fechada como corte_automatico");
ok(v.endedAt!.getTime() === velha.startedAt.getTime() + 6 * 3600_000, "cortada no teto de 6h, não em now");

const rec = await prisma.timeEntry.findUniqueOrThrow({ where: { id: recente.id } });
ok(rec.endedAt === null, "entrada recente (30min) NÃO é tocada");

const run = await getJobRun("timer-cutoff", todayCivilDate(new Date(agora)));
ok(run !== null && run.status === "ok", "grava JobRun com jobName timer-cutoff — mesmo padrão dos outros 3 jobs");

const r2 = await runJobTimerCutoff(agora);
ok(r2.status === "ok" && r2.entradasCortadas === 0, "rodar de novo no mesmo dia é idempotente de efeito (nada mais a cortar)");

report();
