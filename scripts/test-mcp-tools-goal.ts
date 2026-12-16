import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-tools-goal-test.db");

const { handleProposePlan, handleListGoals, handleProposeNewGoal, handleProposeLinkGoal, handleCreateTask } =
  await import("../mcp-server/tools.ts");

// 1. propose_plan accepts an item without taskId (kind newGoal).
const resultadoPlano = await handleProposePlan({
  items: [
    { kind: "newGoal", value: JSON.stringify({ title: "Musica virar SaaS" }), rationale: "subGoal" },
  ],
} as never);
ok(!resultadoPlano.isError, "propose_plan aceita item newGoal sem taskId");

// 2. list_goals returns a tree (same shape as listGoalsArvore).
const resultadoLista = await handleListGoals({});
ok(!resultadoLista.isError, "list_goals nao retorna erro");
const arvore = JSON.parse(resultadoLista.content[0].text);
ok(Array.isArray(arvore), "list_goals devolve um array (arvore de Goals raiz)");

// 3. propose_new_goal creates a pending Suggestion, kind newGoal.
const resultadoNovoGoal = await handleProposeNewGoal({ title: "Site de divulgacao", rationale: "teste" });
const sugestaoGoal = JSON.parse(resultadoNovoGoal.content[0].text);
ok(sugestaoGoal.kind === "newGoal" && sugestaoGoal.status === "pending", "propose_new_goal cria Suggestion pendente");

// 4. create_task accepts goalId.
const { createGoal } = await import("../lib/goals.ts");
const goalDeVerdade = await createGoal({ title: "Motor operacional" });
const resultadoTask = await handleCreateTask({
  title: "gate de conflict-check",
  workspace: "produtos",
  goalId: goalDeVerdade.id,
} as never);
const tarefaCriada = JSON.parse(resultadoTask.content[0].text);
ok(tarefaCriada.goalId === goalDeVerdade.id, "create_task (MCP) aceita e grava goalId");

// 5. propose_link_goal creates a pending Suggestion, kind linkGoal, with taskId.
const resultadoLink = await handleProposeLinkGoal({
  taskId: tarefaCriada.id,
  goalId: goalDeVerdade.id,
  rationale: "vincular tarefa ja existente",
});
const sugestaoLink = JSON.parse(resultadoLink.content[0].text);
ok(sugestaoLink.kind === "linkGoal" && sugestaoLink.taskId === tarefaCriada.id, "propose_link_goal cria Suggestion com taskId e kind linkGoal");

// 6. TAREFAS_ORIGEM_AUTO=1 makes create_task record origin "auto" on the TaskEvento.
process.env.TAREFAS_ORIGEM_AUTO = "1";
const resultadoTaskAuto = await handleCreateTask({
  title: "proximo passo do goal parado",
  workspace: "produtos",
  goalId: goalDeVerdade.id,
} as never);
const tarefaAuto = JSON.parse(resultadoTaskAuto.content[0].text);
delete process.env.TAREFAS_ORIGEM_AUTO;
const { prisma: dbGoal } = await import("../lib/prisma.ts");
const eventoAuto = await dbGoal.taskEvento.findFirst({ where: { taskId: tarefaAuto.id, campo: "criada" } });
ok(eventoAuto?.origem === "auto", "TAREFAS_ORIGEM_AUTO=1 grava TaskEvento com origem auto");

// 7. Without the env var, create_task still records "mcp" (no regression).
const resultadoTaskNormal = await handleCreateTask({ title: "tarefa normal", workspace: "produtos" } as never);
const tarefaNormal = JSON.parse(resultadoTaskNormal.content[0].text);
const eventoNormal = await dbGoal.taskEvento.findFirst({ where: { taskId: tarefaNormal.id, campo: "criada" } });
ok(eventoNormal?.origem === "mcp", "sem a variavel de ambiente, create_task continua com origem mcp");

report();
