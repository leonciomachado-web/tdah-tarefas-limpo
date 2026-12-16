import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.ocorrencias-test.db");

const { createTask } = await import("../lib/tasks.ts");
const { registrarOcorrencia, marcarOcorrencia, getOcorrencia, listOcorrenciasNoIntervalo } = await import(
  "../lib/ocorrencias.ts"
);
const { startTimeEntry } = await import("../lib/timeEntries.ts");
const { prisma } = await import("../lib/prisma.ts");

const t = await createTask({
  title: "regar planta",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-08-01",
});
ok(t.frequency === "daily", "createTask aceita frequency/everyX/startDate");

const oc1 = await registrarOcorrencia(t.id, "2026-08-01", { isDue: true, completed: false });
ok(oc1.isDue === true && oc1.completed === false, "registrarOcorrencia grava linha nova");

const oc1Atualizada = await registrarOcorrencia(t.id, "2026-08-01", { isDue: true, completed: true });
ok(oc1Atualizada.completed === true, "registrarOcorrencia é upsert — mesma (taskId,date) atualiza, não duplica");

const marcada = await marcarOcorrencia(t.id, "2026-08-02", true);
ok(marcada.isDue === true && marcada.completed === true, "marcarOcorrencia grava isDue:true + completed");

const lida = await getOcorrencia(t.id, "2026-08-02");
ok(lida !== null && lida.completed === true, "getOcorrencia lê a linha gravada");

const naoExiste = await getOcorrencia(t.id, "2026-09-01");
ok(naoExiste === null, "getOcorrencia devolve null quando não há linha pro dia");

const intervalo = await listOcorrenciasNoIntervalo([t.id], "2026-08-01", "2026-08-02");
ok(intervalo.length === 2, "listOcorrenciasNoIntervalo devolve as 2 linhas gravadas no range");

// Reviewer finding (F2 branch final review): the digest backfill records
// `{ isDue: true }` (without `completed`) every day to cover the previous
// day; if that unconditionally reset completed to false, yesterday's
// completion would get silently erased every day. registrarOcorrencia
// with opts.completed absent must not touch the already-recorded completed.
const oc3Concluida = await registrarOcorrencia(t.id, "2026-08-03", { isDue: true, completed: true });
ok(oc3Concluida.completed === true, "ocorrência de 2026-08-03 marcada concluída");
const oc3AposBackfill = await registrarOcorrencia(t.id, "2026-08-03", { isDue: true });
ok(
  oc3AposBackfill.completed === true,
  "registrarOcorrencia sem completed explícito (como o backfill chama) preserva completed=true já gravado"
);

// Phase 3 final gate finding (Opus, Task 13): "Done" on a recurring card
// goes through marcarOcorrencia, not completeTask/updateTask; without this
// closing step the timer would leak (same bug class Task 4 already treated
// as blocking for the other three completion paths).
const r = await createTask({
  title: "tarefa recorrente com timer",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-08-01",
  sourcePath: "E:\\algum\\caso",
});
await startTimeEntry(r.id);
await marcarOcorrencia(r.id, "2026-08-04", true);
const timerFechado = await prisma.timeEntry.findFirstOrThrow({ where: { taskId: r.id } });
ok(
  timerFechado.endedAt !== null && timerFechado.endReason === "executada",
  "marcarOcorrencia(completed:true) fecha o timer aberto com motivo executada"
);

await startTimeEntry(r.id);
await marcarOcorrencia(r.id, "2026-08-05", false);
const timerAindaAberto = await prisma.timeEntry.findFirstOrThrow({
  where: { taskId: r.id, endedAt: null },
});
ok(timerAindaAberto.endedAt === null, "marcarOcorrencia(completed:false) NÃO encosta no timer");

report();
