import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.adiar-test.db");

const { createTask, adiarTask } = await import("../lib/tasks.ts");
const { startTimeEntry } = await import("../lib/timeEntries.ts");
const { prisma } = await import("../lib/prisma.ts");
const { todayCivilDate, proximoDiaCivil } = await import("../lib/today.ts");

const hoje = todayCivilDate();
const amanha = proximoDiaCivil(hoje);

// 1. NON-recurring: moves plannedFor AND closes the timer
const a = await createTask({ title: "A", workspace: "financas", plannedFor: hoje, deadline: "2026-08-20" });
await startTimeEntry(a.id);
const aAdiada = await adiarTask(a.id);
ok(aAdiada.plannedFor === amanha, "não-recorrente: plannedFor vai para o próximo dia civil");
ok(aAdiada.deadline === "2026-08-20", "deadline NUNCA é tocado (prazo externo, mesma regra do drag-and-drop)");
ok(aAdiada.status !== "done", "adiar não marca como executada");
ok(aAdiada.completedAt === null, "adiar não preenche completedAt");
const ea = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: a.id } });
ok(ea.endReason === "adiada", "timer encerrado com motivo adiada");

// 2. RECURRING: ONLY closes the timer, plannedFor untouched (the user's decision on 05/08)
const r = await createTask({ title: "R", workspace: "financas", frequency: "daily", everyX: 1, startDate: hoje });
await startTimeEntry(r.id);
const rAdiada = await adiarTask(r.id);
ok(rAdiada.plannedFor === null, "recorrente: plannedFor CONTINUA null — invariante preservado");
ok(rAdiada.frequency === "daily", "recorrente: a regra não é alterada nem arquivada");
const er = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: r.id } });
ok(er.endReason === "adiada", "recorrente: o timer é encerrado assim mesmo");

// 3. postponing WITHOUT an open timer is valid on its own
const b = await createTask({ title: "B", workspace: "financas", plannedFor: hoje });
const bAdiada = await adiarTask(b.id);
ok(bAdiada.plannedFor === amanha, "adiar funciona sem timer aberto");
ok((await prisma.timeEntry.count({ where: { taskId: b.id } })) === 0, "adiar sem timer não cria entrada fantasma");

// 4. a task without plannedFor gets set to tomorrow
const c = await createTask({ title: "C", workspace: "financas" });
ok((await adiarTask(c.id)).plannedFor === amanha, "sem plannedFor: passa a ser amanhã");

// 5. edge case: a task planned for the FUTURE is pushed, never pulled back
const futuro = proximoDiaCivil(proximoDiaCivil(hoje));
const d = await createTask({ title: "D", workspace: "financas", plannedFor: futuro });
ok((await adiarTask(d.id)).plannedFor === proximoDiaCivil(futuro),
   "plannedFor futuro é empurrado a partir dele mesmo, nunca puxado para amanhã");

// 6. audit trail
const eventos = await prisma.taskEvento.findMany({ where: { taskId: a.id, campo: "plannedFor" } });
ok(eventos.length === 1, "a mudança de plannedFor gera TaskEvento sozinha, via updateTask");
const eventosTimer = await prisma.taskEvento.findMany({ where: { taskId: a.id, campo: { contains: "timer" } } });
ok(eventosTimer.length === 0, "o fechamento do timer NÃO vira TaskEvento — vive como endReason na própria linha");

report();
