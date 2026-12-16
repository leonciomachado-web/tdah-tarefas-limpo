// Projeto Rust, F0 (30/11/2026): banco de TESTE com dados FICTÍCIOS para a
// gravação do servidor (`rust-anything app record --http`). O repositório é
// público: nada aqui pode vir do tarefas.db real. Datas fixas, para a gravação
// não depender do dia em que foi feita (exceto o que o app calcula com "hoje").
//
// Uso: node node_modules/tsx/dist/cli.mjs rust/f0/semear-banco.ts
// Gera rust/f0/base.db (o reset-banco.mjs copia para teste.db antes de cada start).
import path from "node:path";
import { fileURLToPath } from "node:url";
import { resetTestDb } from "../../scripts/test-helpers.ts";

const aqui = path.dirname(fileURLToPath(import.meta.url));
resetTestDb(path.join(aqui, "base.db"));

const { createTask, updateTask } = await import("../../lib/tasks.ts");
const { createGoal } = await import("../../lib/goals.ts");
const { createSuggestion } = await import("../../lib/suggestions.ts");
const { logWork } = await import("../../lib/worklog.ts");
const { prisma } = await import("../../lib/prisma.ts");

const objetivo = await createGoal({ title: "Objetivo fictício A", description: "Para teste de gravação" });
const sub = await createGoal({ title: "Subobjetivo fictício A1", parentGoalId: objetivo.id });
await createGoal({ title: "Objetivo fictício B" });

const t1 = await createTask({ title: "Revisar documento de exemplo", workspace: "financas", priority: "alta", deadline: "2026-12-10", plannedFor: "2026-12-08", estimateMin: 45, goalId: sub.id });
const t2 = await createTask({ title: "Ajustar tela de exemplo", workspace: "produtos", priority: "media", plannedFor: "2026-12-02", plannedTime: "09:30", estimateMin: 30 });
await createTask({ title: "Subtarefa de exemplo", workspace: "produtos", parentId: t2.id, plannedFor: "2026-12-02" });
await createTask({ title: "Depende da primeira", workspace: "financas", dependsOnId: t1.id, deadline: "2026-12-15" });
await createTask({ title: "Rotina semanal fictícia", workspace: "pessoal", frequency: "weekly", everyX: 1, startDate: "2026-11-02", repeatDays: "[1,3]", plannedFor: "2026-12-02" });
await createTask({ title: "Café ☕ com acento e emoji", workspace: "comercial", description: "Texto com ç, ã, é e 🚀", priority: "baixa" });
const t7 = await createTask({ title: "Tarefa concluída de exemplo", workspace: "musica", plannedFor: "2026-11-20" });
await updateTask(t7.id, { status: "done" });
const t8 = await createTask({ title: "Tarefa em espera de exemplo", workspace: "atelier", deadline: "2026-12-05" });
await updateTask(t8.id, { status: "waiting" });

await createSuggestion({ taskId: t1.id, kind: "deadline", value: "2026-12-12", rationale: "Sugestão fictícia" });
await createSuggestion({ kind: "newTask", value: JSON.stringify({ title: "Nova tarefa sugerida", workspace: "produtos" }), rationale: "Sugestão fictícia de tarefa nova" });

await logWork({ sessionId: "00000000-0000-4000-8000-000000000001", cwd: "E:\\exemplo\\produtos", summary: "Trabalho fictício 1" });
await logWork({ sessionId: "00000000-0000-4000-8000-000000000002", cwd: "E:\\exemplo\\financas", summary: "Trabalho fictício 2" });

console.log("tarefas:", await prisma.task.count(), "objetivos:", await prisma.goal.count(), "sugestoes:", await prisma.suggestion.count(), "worklog:", await prisma.workLog.count());
await prisma.$disconnect();
