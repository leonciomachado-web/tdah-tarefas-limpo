import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.goals-test.db");

const { montarArvoreGoals } = await import("../lib/goals.ts");

const base = { title: "x", description: null, status: "ativo", createdAt: new Date(), updatedAt: new Date(), completedAt: null };
const goals = [
  { ...base, id: "raiz", title: "Criar empresa de consultoria", parentGoalId: null },
  { ...base, id: "filho1", title: "Musica virar SaaS", parentGoalId: "raiz" },
  { ...base, id: "filho2", title: "Site de divulgacao", parentGoalId: "raiz" },
];
const taskBase = { workspace: "musica", criadaPorRotina: false };
const tasksPorGoal = new Map([
  ["filho1", [
    { ...taskBase, id: "t1", title: "task 1", status: "done" },
    { ...taskBase, id: "t2", title: "task 2", status: "todo" },
  ]],
  ["filho2", [{ ...taskBase, id: "t3", title: "task 3", status: "done" }]],
]);

const arvore = montarArvoreGoals(goals, tasksPorGoal);
ok(arvore.length === 1, "so 1 Goal raiz (parentGoalId null)");
ok(arvore[0].subGoals.length === 2, "raiz tem 2 subGoals");
ok(arvore[0].totalTasks === 3, "progresso da raiz soma recursivamente os subGoals (2+1=3)");
ok(arvore[0].tasksConcluidas === 2, "progresso da raiz soma concluidas recursivamente (1+1=2)");
const filho1 = arvore[0].subGoals.find((g) => g.id === "filho1")!;
ok(filho1.totalTasks === 2 && filho1.tasksConcluidas === 1, "progresso direto de filho1 e 1 de 2");
ok(filho1.tasks.length === 2, "GoalComProgresso.tasks expoe as tasks diretas do Goal");

const { createGoal, updateGoal, listGoalsArvore } = await import("../lib/goals.ts");
const { prisma: db } = await import("../lib/prisma.ts");

// 1. createGoal creates a root and a child.
const raizDb = await createGoal({ title: "Criar empresa de consultoria" });
const filhoDb = await createGoal({ title: "Musica virar SaaS", parentGoalId: raizDb.id });
ok(filhoDb.parentGoalId === raizDb.id, "createGoal aceita parentGoalId de um Goal existente");

// 2. createGoal with a nonexistent parentGoalId throws.
try {
  await createGoal({ title: "orfao", parentGoalId: "id-que-nao-existe" });
  ok(false, "deveria ter lancado erro de parentGoalId inexistente");
} catch (e) {
  ok((e as Error).message.includes("nao existe"), "createGoal rejeita parentGoalId inexistente");
}

// 3. updateGoal refuses to move the root inside its own child (cycle).
try {
  await updateGoal(raizDb.id, { parentGoalId: filhoDb.id });
  ok(false, "deveria ter lancado erro de ciclo");
} catch (e) {
  ok((e as Error).message.includes("ciclo"), "updateGoal recusa mover Goal para dentro da propria subarvore");
}

// 4. updateGoal refuses a Goal being its own parent.
try {
  await updateGoal(raizDb.id, { parentGoalId: raizDb.id });
  ok(false, "deveria ter lancado erro de auto-referencia");
} catch (e) {
  ok((e as Error).message.includes("si mesmo"), "updateGoal recusa Goal como pai de si mesmo");
}

// 5. listGoalsArvore reflects the real database, with a Task linked via goalId.
const { createTask } = await import("../lib/tasks.ts");
await createTask({ title: "criar API de billing", workspace: "musica", goalId: filhoDb.id });
const arvoreDb = await listGoalsArvore();
const raizNaArvore = arvoreDb.find((g) => g.id === raizDb.id)!;
ok(raizNaArvore.totalTasks === 1, "listGoalsArvore reflete Task vinculada via goalId");
const filhoNaArvore = raizNaArvore.subGoals.find((g) => g.id === filhoDb.id)!;
ok(filhoNaArvore.tasks[0]?.title === "criar API de billing", "GoalComProgresso.tasks traz titulo/workspace da Task real");
ok(filhoNaArvore.tasks[0]?.criadaPorRotina === false, "Task criada por 'ui' nao vira criadaPorRotina");

// 6. A Task created with origin "auto" (TaskEvento) becomes criadaPorRotina: true.
await createTask({ title: "proximo passo automatico", workspace: "musica", goalId: filhoDb.id }, "auto");
const arvoreComAuto = await listGoalsArvore();
const raizComAuto = arvoreComAuto.find((g) => g.id === raizDb.id)!;
const filhoComAuto = raizComAuto.subGoals.find((g) => g.id === filhoDb.id)!;
const taskAuto = filhoComAuto.tasks.find((t) => t.title === "proximo passo automatico");
ok(taskAuto?.criadaPorRotina === true, "Task criada com origem 'auto' vira criadaPorRotina: true");

void db;

report();
