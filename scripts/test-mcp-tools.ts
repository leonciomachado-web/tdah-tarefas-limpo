import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-tools-test.db");

const { handleCreateTask, handleListTasks, handleCompleteTask, handleUpdateTask } = await import(
  "../mcp-server/tools.ts"
);

const created = await handleCreateTask({ title: "via mcp", workspace: "pessoal" });
ok(!created.isError, "handleCreateTask não retorna erro para entrada válida");
const createdTask = JSON.parse(created.content[0].text);
ok(createdTask.title === "via mcp", "handleCreateTask cria a task com o título certo");

const badCreate = await handleCreateTask({ title: "ruim", workspace: "invalido" });
ok(badCreate.isError === true, "handleCreateTask marca isError para workspace inválido");

const listed = await handleListTasks({ workspace: "pessoal" });
ok(!listed.isError, "handleListTasks não retorna erro");
const listedTasks = JSON.parse(listed.content[0].text).tarefas;
ok(listedTasks.length === 1, "handleListTasks retorna a task criada (dentro de { total, tarefas })");

const completed = await handleCompleteTask({ id: createdTask.id });
ok(!completed.isError, "handleCompleteTask não retorna erro");
const completedTask = JSON.parse(completed.content[0].text);
ok(completedTask.status === "done", "handleCompleteTask marca status done");

const updated = await handleUpdateTask({ id: createdTask.id, title: "atualizado via mcp" });
ok(!updated.isError, "handleUpdateTask não retorna erro");
const updatedTask = JSON.parse(updated.content[0].text);
ok(updatedTask.title === "atualizado via mcp", "handleUpdateTask atualiza o título");

// Phase C (reduced) — create_task already creates with parentId/dependsOnId/estimateMin,
// so the external integration can tie a full case (root + descendant) in a single step.
const casoRaiz = await handleCreateTask({ title: "caso raiz via mcp", workspace: "pessoal" });
ok(!casoRaiz.isError, "handleCreateTask (raiz do caso) não retorna erro");
const casoRaizTask = JSON.parse(casoRaiz.content[0].text);

const casoFilho = await handleCreateTask({
  title: "caso filho via mcp",
  workspace: "pessoal",
  parentId: casoRaizTask.id,
  dependsOnId: casoRaizTask.id,
  estimateMin: 30,
});
ok(!casoFilho.isError, "handleCreateTask (filho do caso) não retorna erro");
const casoFilhoTask = JSON.parse(casoFilho.content[0].text);
ok(casoFilhoTask.parentId === casoRaizTask.id, "handleCreateTask grava parentId recebido");
ok(casoFilhoTask.dependsOnId === casoRaizTask.id, "handleCreateTask grava dependsOnId recebido");
ok(casoFilhoTask.estimateMin === 30, "handleCreateTask grava estimateMin recebido");

report();
