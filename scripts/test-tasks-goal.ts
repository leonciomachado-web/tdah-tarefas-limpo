import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.tasks-goal-test.db");

const { createTask, updateTask } = await import("../lib/tasks.ts");
const { createGoal } = await import("../lib/goals.ts");

const goal = await createGoal({ title: "Musica virar SaaS" });

// 1. createTask accepts goalId.
const tarefa = await createTask({ title: "criar API de billing", workspace: "musica", goalId: goal.id });
ok(tarefa.goalId === goal.id, "createTask grava goalId quando informado");

// 2. createTask without goalId still stays null (no regression).
const tarefaSemGoal = await createTask({ title: "tarefa solta", workspace: "musica" });
ok(tarefaSemGoal.goalId === null, "createTask sem goalId continua null");

// 3. updateTask changes goalId.
const outroGoal = await createGoal({ title: "Site de divulgacao" });
const atualizada = await updateTask(tarefaSemGoal.id, { goalId: outroGoal.id });
ok(atualizada.goalId === outroGoal.id, "updateTask vincula uma Task existente a um Goal");

// 4. updateTask with goalId null unlinks it.
const desvinculada = await updateTask(atualizada.id, { goalId: null });
ok(desvinculada.goalId === null, "updateTask com goalId null desvincula a Task do Goal");

report();
