import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.suggestions-goal-test.db");

const { proposeNewGoal, createSuggestion, acceptSuggestion } = await import("../lib/suggestions.ts");
const { prisma } = await import("../lib/prisma.ts");
const { createTask } = await import("../lib/tasks.ts");

// 1. proposeNewGoal creates a Suggestion with taskId null, kind newGoal, status pending.
const proposta = await proposeNewGoal({
  title: "Musica virar SaaS",
  description: "billing + pricing + onboarding self-service",
  rationale: "subGoal identificado na decomposicao de 'criar a empresa de consultoria'",
});
ok(proposta.taskId === null, "proposeNewGoal cria Suggestion com taskId null");
ok(proposta.kind === "newGoal", "proposeNewGoal cria Suggestion com kind newGoal");
ok(proposta.status === "pending", "proposeNewGoal nasce pending");

// 2. acceptSuggestion(newGoal) creates the actual Goal.
const antesCount = await prisma.goal.count();
const novoGoal = (await acceptSuggestion(proposta.id)) as { id: string; title: string };
const depoisCount = await prisma.goal.count();
ok(depoisCount === antesCount + 1, "acceptSuggestion(newGoal) cria um Goal de verdade");
ok(novoGoal.title === "Musica virar SaaS", "Goal criado tem o titulo proposto");

// 3. newGoal with a nonexistent parentGoalId only fails at accept time (not at proposal time).
const propostaOrfa = await proposeNewGoal({
  title: "sub-goal orfao",
  parentGoalId: "id-que-nao-existe",
  rationale: "teste",
});
try {
  await acceptSuggestion(propostaOrfa.id);
  ok(false, "deveria ter lancado erro de parentGoalId inexistente no aceite");
} catch (e) {
  ok((e as Error).message.includes("nao existe"), "acceptSuggestion(newGoal) propaga erro de parentGoalId inexistente");
}
const propostaOrfaRelida = await prisma.suggestion.findUniqueOrThrow({ where: { id: propostaOrfa.id } });
ok(propostaOrfaRelida.status === "pending", "Suggestion continua pending quando o aceite falha (nao marca accepted numa falha)");

// 4. linkGoal: creates a Suggestion with taskId required, accepting it changes Task.goalId.
const tarefa = await createTask({ title: "criar API de billing", workspace: "musica" });
const linkProposta = await createSuggestion({
  taskId: tarefa.id,
  kind: "linkGoal",
  value: novoGoal.id,
  rationale: "tarefa concreta do subGoal Musica virar SaaS",
});
ok(linkProposta.taskId === tarefa.id, "linkGoal exige taskId (mesma guarda dos kinds existentes)");
const tarefaVinculada = (await acceptSuggestion(linkProposta.id)) as { goalId: string | null };
ok(tarefaVinculada.goalId === novoGoal.id, "acceptSuggestion(linkGoal) vincula a Task ao Goal");

// 5. createSuggestion(kind:newGoal, taskId: someId) throws (guard symmetric to newTask).
try {
  await createSuggestion({
    taskId: tarefa.id,
    kind: "newGoal",
    value: JSON.stringify({ title: "x" }),
    rationale: "teste",
  });
  ok(false, "deveria ter lancado erro (newGoal nao deve ter taskId)");
} catch (e) {
  ok((e as Error).message.includes("newGoal"), "createSuggestion rejeita kind newGoal COM taskId");
}

report();
