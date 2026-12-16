import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.suggestions-newtask-test.db");

const { proposeNewTask, createSuggestion, listSuggestions, acceptSuggestion, rejectSuggestion } = await import(
  "../lib/suggestions.ts"
);
const { prisma } = await import("../lib/prisma.ts");

// 1. proposeNewTask creates a Suggestion with taskId null, kind newTask, status pending.
const proposta = await proposeNewTask({
  title: "Responder e-mail sobre reunião de terça",
  workspace: "financas",
  rationale: "e-mail de fulano pedindo confirmação até sexta",
});
ok(proposta.taskId === null, "proposeNewTask cria Suggestion com taskId null");
ok(proposta.kind === "newTask", "proposeNewTask cria Suggestion com kind newTask");
ok(proposta.status === "pending", "proposeNewTask nasce pending");

// 2. value is valid JSON with the expected fields.
const valor = JSON.parse(proposta.value);
ok(valor.title === "Responder e-mail sobre reunião de terça", "value.title bate com o proposto");
ok(valor.workspace === "financas", "value.workspace bate com o proposto");
ok(!("rationale" in valor), "value NÃO duplica rationale (rationale fica só na coluna própria)");

// 3. Critical regression: listSuggestions(status:"pending") doesn't throw with a pending newTask in the table.
let listaPendentes: Awaited<ReturnType<typeof listSuggestions>> = [];
try {
  listaPendentes = await listSuggestions({ status: "pending" });
  ok(true, "listSuggestions(status:pending) não lança TypeError com newTask pendente na tabela");
} catch (e) {
  ok(false, `listSuggestions(status:pending) lançou: ${(e as Error).message}`);
}

// 4. The pending newTask shows up in the pending list (never considered stale).
ok(
  listaPendentes.some((s) => s.id === proposta.id),
  "newTask pendente aparece em listSuggestions(status:pending)"
);

// 5. acceptSuggestion of a newTask: creates the real Task, status becomes accepted, taskId gets backfilled.
const antesCount = await prisma.task.count();
// Cast to Task: acceptSuggestion returns Task[] only for kind=breakdown (Task
// 1, Phase D); "newTask" still returns a single Task.
const novaTarefa = (await acceptSuggestion(proposta.id)) as { id: string; title: string };
const depoisCount = await prisma.task.count();
ok(depoisCount === antesCount + 1, "acceptSuggestion(newTask) cria uma Task de verdade");
ok(novaTarefa.title === "Responder e-mail sobre reunião de terça", "Task criada tem o título proposto");
const sugestaoAceita = await prisma.suggestion.findUniqueOrThrow({ where: { id: proposta.id } });
ok(sugestaoAceita.status === "accepted", "Suggestion aceita vira status accepted");
ok(sugestaoAceita.taskId === novaTarefa.id, "Suggestion aceita faz backfill de taskId apontando pra Task criada");

// 6. rejectSuggestion of a newTask: status rejected, decidedAt set, Task count doesn't change.
const proposta2 = await proposeNewTask({
  title: "Confirmar presença na reunião",
  workspace: "financas",
  rationale: "evento no calendário sem tarefa correspondente",
});
const antesRejeicaoCount = await prisma.task.count();
const rejeitada = await rejectSuggestion(proposta2.id);
const depoisRejeicaoCount = await prisma.task.count();
ok(rejeitada.status === "rejected", "rejectSuggestion(newTask) marca status rejected");
ok(rejeitada.decidedAt !== null, "rejectSuggestion(newTask) marca decidedAt");
ok(depoisRejeicaoCount === antesRejeicaoCount, "rejectSuggestion(newTask) não cria nenhuma Task");

// 7. proposeNewTask with an invalid workspace throws an error and nothing gets persisted.
const countAntesInvalido = await prisma.suggestion.count();
try {
  await proposeNewTask({
    title: "tarefa com workspace ruim",
    workspace: "workspace-que-nao-existe",
    rationale: "teste",
  });
  ok(false, "deveria ter lançado erro de workspace inválido");
} catch (e) {
  ok((e as Error).message.includes("workspace inválido"), "proposeNewTask rejeita workspace inválido");
}
const countDepoisInvalido = await prisma.suggestion.count();
ok(countDepoisInvalido === countAntesInvalido, "proposeNewTask com workspace inválido não persiste nada");

// 8. createSuggestion({kind:"newTask", taskId: "some-id", ...}) throws (guard against newTask with taskId).
const { createTask } = await import("../lib/tasks.ts");
const tarefaExistente = await createTask({ title: "tarefa qualquer", workspace: "financas" });
try {
  await createSuggestion({
    taskId: tarefaExistente.id,
    kind: "newTask",
    value: JSON.stringify({ title: "x", workspace: "financas" }),
    rationale: "teste",
  });
  ok(false, "deveria ter lançado erro (newTask não deve ter taskId)");
} catch (e) {
  ok((e as Error).message.includes("newTask"), "createSuggestion rejeita kind newTask COM taskId");
}

// 9. createSuggestion({kind:"plannedFor", ...}) without taskId throws (guard symmetric to the old kinds).
try {
  await createSuggestion({
    kind: "plannedFor",
    value: "2026-08-20",
    rationale: "teste",
  } as Parameters<typeof createSuggestion>[0]);
  ok(false, "deveria ter lançado erro (plannedFor exige taskId)");
} catch (e) {
  ok((e as Error).message.includes("taskId é obrigatório"), "createSuggestion rejeita kind plannedFor SEM taskId");
}

report();
