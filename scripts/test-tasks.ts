import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.tasks-test.db");

const { createTask, listTasks, completeTask, updateTask } = await import("../lib/tasks.ts");

const t1 = await createTask({ title: "  escrever relatório  ", workspace: "financas" });
ok(t1.title === "escrever relatório", "createTask remove espaços do título");
ok(t1.status === "todo", "createTask cria com status todo por default");
ok(t1.workspace === "financas", "createTask grava o workspace certo");

let threw = false;
try {
  await createTask({ title: "x", workspace: "invalido" });
} catch {
  threw = true;
}
ok(threw, "createTask rejeita workspace inválido");

threw = false;
try {
  await createTask({ title: "   ", workspace: "pessoal" });
} catch {
  threw = true;
}
ok(threw, "createTask rejeita título vazio");

await createTask({ title: "tarefa 2", workspace: "pessoal", plannedFor: "2026-07-22" });
await createTask({ title: "tarefa 3", workspace: "musica" });

const todasPessoal = await listTasks({ workspace: "pessoal" });
ok(todasPessoal.length === 1, "listTasks filtra por workspace");

const completed = await completeTask(t1.id);
ok(completed.status === "done", "completeTask marca status done");
ok(completed.completedAt !== null, "completeTask preenche completedAt");

const updated = await updateTask(t1.id, { title: "nova redação" });
ok(updated.title === "nova redação", "updateTask atualiza o título");

const reopened = await updateTask(t1.id, { status: "todo" });
ok(reopened.completedAt === null, "updateTask limpa completedAt ao reabrir (status != done)");

const recorrente = await createTask({
  title: "beber água",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-08-01",
});
ok(recorrente.frequency === "daily", "createTask aceita e grava frequency");
const atualizada = await updateTask(recorrente.id, { everyX: 2 });
ok(atualizada.everyX === 2, "updateTask atualiza everyX");

// M-10 (inherited test gaps): listTasks' dueBefore had no test.
await createTask({ title: "tarefa dueBefore cedo", workspace: "pessoal", plannedFor: "2026-08-01" });
await createTask({ title: "tarefa dueBefore meio", workspace: "pessoal", plannedFor: "2026-08-10" });
await createTask({ title: "tarefa dueBefore tarde", workspace: "pessoal", plannedFor: "2026-08-20" });
const antesDe15 = await listTasks({ dueBefore: "2026-08-15" });
ok(
  antesDe15.some((t) => t.title === "tarefa dueBefore cedo") &&
    antesDe15.some((t) => t.title === "tarefa dueBefore meio") &&
    !antesDe15.some((t) => t.title === "tarefa dueBefore tarde"),
  "listTasks filtra por dueBefore"
);

// M-10: updateTask rejecting invalid workspace/status had no test.
threw = false;
try {
  await updateTask(t1.id, { workspace: "invalido" });
} catch {
  threw = true;
}
ok(threw, "updateTask rejeita workspace inválido");

threw = false;
try {
  await updateTask(t1.id, { status: "invalido" });
} catch {
  threw = true;
}
ok(threw, "updateTask rejeita status inválido");

report();
