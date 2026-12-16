import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.tasks-fase3-test.db");

const { createTask, completeTask, updateTask } = await import("../lib/tasks.ts");
const { startTimeEntry } = await import("../lib/timeEntries.ts");
const { prisma } = await import("../lib/prisma.ts");
const { handleCompleteTask } = await import("../mcp-server/tools.ts");

// path 1 — card UI / completeTask
const a = await createTask({ title: "A", workspace: "financas" });
await startTimeEntry(a.id);
await completeTask(a.id);
const ea = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: a.id } });
ok(ea.endedAt !== null && ea.endReason === "executada", "completeTask encerra o timer com motivo executada");

// path 2 — detail panel UI: TarefaDetalhe calls salvar({status:"done"}) -> updateTask, NOT completeTask
const b = await createTask({ title: "B", workspace: "financas" });
await startTimeEntry(b.id);
await updateTask(b.id, { status: "done" });
const eb = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: b.id } });
ok(eb.endedAt !== null && eb.endReason === "executada",
   "updateTask({status:'done'}) TAMBÉM encerra o timer — caminho do TarefaDetalhe, não coberto pelo design");

// updateTask that does NOT complete must not touch the timer
const c = await createTask({ title: "C", workspace: "financas" });
await startTimeEntry(c.id);
await updateTask(c.id, { priority: "alta" });
const ec = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: c.id } });
ok(ec.endedAt === null, "updateTask de outro campo NÃO encerra o timer");

// reopening (done -> todo) doesn't reopen the timer or erase history
await updateTask(b.id, { status: "todo" });
ok((await prisma.timeEntry.count({ where: { taskId: b.id, endedAt: null } })) === 0,
   "voltar status para todo não reabre timer (reabrir é só o botão retomar)");

// path 3 — MCP
const d = await createTask({ title: "D", workspace: "financas" });
await startTimeEntry(d.id);
await handleCompleteTask({ id: d.id });
const ed = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: d.id } });
ok(ed.endReason === "executada", "complete_task via MCP encerra o mesmo timer que a UI encerraria");

// completing without an open timer must not blow up
const e = await createTask({ title: "E", workspace: "financas" });
let lancou = false;
try { await completeTask(e.id); } catch { lancou = true; }
ok(!lancou, "concluir tarefa sem timer aberto é no-op silencioso, não erro");

report();
