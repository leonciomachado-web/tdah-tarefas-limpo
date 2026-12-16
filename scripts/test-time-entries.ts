import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.time-entries-test.db");

const { createTask } = await import("../lib/tasks.ts");
const { prisma } = await import("../lib/prisma.ts");
const {
  startTimeEntry, startTimeEntryBestEffort, closeOpenTimeEntry,
  sumTimeEntriesMs, TOLERANCIA_TIMER_MS,
} = await import("../lib/timeEntries.ts");

ok(TOLERANCIA_TIMER_MS === 6 * 60 * 60 * 1000, "tolerância é 6h — decisão do usuário, espelha SEIS_HORAS_MS de jobBackstop.ts");

const a = await createTask({ title: "A", workspace: "financas" });
const b = await createTask({ title: "B", workspace: "financas" });

// 1. simple opening
const e1 = await startTimeEntry(a.id);
ok(e1 !== null && e1.endedAt === null, "startTimeEntry abre entrada com endedAt null");

// 2. idempotence: reopening the SAME task with a recent timer reuses it, doesn't duplicate
const e1b = await startTimeEntry(a.id);
ok(e1b!.id === e1!.id, "timer recente da mesma tarefa é reaproveitado (não duplica)");
ok((await prisma.timeEntry.count({ where: { taskId: a.id } })) === 1, "só existe 1 entrada para A");

// 3. global invariant: opening on ANOTHER task closes the previous one
const e2 = await startTimeEntry(b.id);
const e1Fechada = await prisma.timeEntry.findUniqueOrThrow({ where: { id: e1!.id } });
ok(e1Fechada.endedAt !== null, "abrir timer em outra tarefa fecha o aberto anterior (1 aberto por vez, global)");
ok((await prisma.timeEntry.count({ where: { endedAt: null } })) === 1, "no máximo 1 entrada aberta no banco inteiro");

// 4. closing by reason
const fechada = await closeOpenTimeEntry(b.id, "executada");
ok(fechada !== null && fechada.endReason === "executada", "closeOpenTimeEntry grava o motivo");
ok(await closeOpenTimeEntry(b.id, "executada") === null, "fechar de novo é no-op (retorna null), não lança");
ok(await closeOpenTimeEntry("id-que-nao-existe", "adiada") === null, "fechar timer de tarefa inexistente é no-op, não lança");

// 5. 6h LAZY CUTOFF — silent, endedAt = startedAt + 6h (NEVER now)
const seteHorasAtras = new Date(Date.now() - 7 * 60 * 60 * 1000);
const velha = await prisma.timeEntry.create({ data: { taskId: a.id, startedAt: seteHorasAtras } });
await startTimeEntry(b.id); // dispara o corte lazy
const cortada = await prisma.timeEntry.findUniqueOrThrow({ where: { id: velha.id } });
ok(cortada.endReason === "corte_automatico", "entrada com mais de 6h é cortada silenciosamente ao abrir outra");
ok(cortada.endedAt!.getTime() === seteHorasAtras.getTime() + TOLERANCIA_TIMER_MS,
   "endedAt = startedAt + 6h — crava no TETO, nunca em now (não conta as 7h reais)");

// 6. SUM of N cycles
const c = await createTask({ title: "C", workspace: "financas" });
const base = Date.now() - 10 * 60 * 60 * 1000;
await prisma.timeEntry.create({ data: { taskId: c.id, startedAt: new Date(base), endedAt: new Date(base + 30 * 60000), endReason: "adiada" } });
await prisma.timeEntry.create({ data: { taskId: c.id, startedAt: new Date(base + 60 * 60000), endedAt: new Date(base + 105 * 60000), endReason: "executada" } });
ok(await sumTimeEntriesMs(c.id) === 75 * 60000, "sumTimeEntriesMs soma os N ciclos (30 + 45 = 75min)");

// 7. an entry that's STILL OPEN doesn't count in the sum (doesn't invent time that hasn't finished)
await prisma.timeEntry.create({ data: { taskId: c.id, startedAt: new Date() } });
ok(await sumTimeEntriesMs(c.id) === 75 * 60000, "entrada aberta não é somada — soma só o que terminou");

// 8. best-effort NEVER throws (that's what protects abrir-claude)
let lancou = false;
try { await startTimeEntryBestEffort(undefined); await startTimeEntryBestEffort("id-invalido"); }
catch { lancou = true; }
ok(!lancou, "startTimeEntryBestEffort não lança com taskId ausente ou inválido");

report();
