import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.tasks-fase2-test.db");

const { createTask, updateTask, isBlocked, wouldCreateCycle, listTasks } = await import("../lib/tasks.ts");

const a = await createTask({ title: "A", workspace: "pessoal" });
const b = await createTask({ title: "B", workspace: "pessoal" });
const c = await createTask({ title: "C", workspace: "pessoal" });

// decomposition
const filho = await updateTask(b.id, { parentId: a.id });
ok(filho.parentId === a.id, "parentId gravado");

// sequencing
const dependente = await updateTask(c.id, { dependsOnId: a.id });
ok(dependente.dependsOnId === a.id, "dependsOnId gravado");

const todas = [a, filho, dependente];
ok(isBlocked(dependente, todas), "C depende de A (não concluída) => bloqueada");
const aConcluida = await updateTask(a.id, { status: "done" });
const todasAtualizadas = [aConcluida, filho, { ...dependente, dependsOnId: a.id }];
ok(!isBlocked(todasAtualizadas[2], todasAtualizadas), "A concluída => C não está mais bloqueada");

// cycle guard: A->B->C->A must not be allowed
await updateTask(b.id, { dependsOnId: a.id });
await updateTask(c.id, { dependsOnId: b.id });
const todasParaCiclo = [
  { ...a, dependsOnId: null },
  { ...b, dependsOnId: a.id },
  { ...c, dependsOnId: b.id },
];
ok(wouldCreateCycle(a.id, c.id, todasParaCiclo), "A dependendo de C criaria ciclo A->C->B->A? na verdade A->C, C->B, B->A: detectado");
ok(!wouldCreateCycle(a.id, "inexistente", todasParaCiclo), "dependsOnId inexistente não é ciclo (é erro de referência, tratado à parte)");

// priority default null
ok(a.priority === null, "priority não inferida por default — fica null até o usuário definir");

// --- Task 6 (additional coverage): cycle guard on parentId, via the real
// updateTask (not just the pure wouldCreateCycle function), and ensuring
// the two guards (parentId x dependsOnId) don't cross-contaminate. Uses its
// own tasks (r1/r2/r3, p1/p2/p3, q1/q2/q3, s1) so they don't interfere with
// the a/b/c state set up above.

async function esperaErro(fn: () => Promise<unknown>): Promise<string | null> {
  try {
    await fn();
    return null;
  } catch (e) {
    return e instanceof Error ? e.message : String(e);
  }
}

// 1) multi-hop cycle in parentId (r1->r3->r2->r1) is rejected by the real updateTask
const r1 = await createTask({ title: "R1", workspace: "pessoal" });
const r2 = await createTask({ title: "R2", workspace: "pessoal" });
const r3 = await createTask({ title: "R3", workspace: "pessoal" });
await updateTask(r2.id, { parentId: r1.id }); // r2 -> r1
await updateTask(r3.id, { parentId: r2.id }); // r3 -> r2 (cadeia r3->r2->r1)
const erroCicloParent = await esperaErro(() => updateTask(r1.id, { parentId: r3.id }));
ok(erroCicloParent !== null && /ciclo/i.test(erroCicloParent), "parentId multi-hop A->B->C->A é rejeitado por updateTask");

// 2) the write rejected above doesn't persist
const r1Depois = (await listTasks({})).find((t) => t.id === r1.id);
ok(!!r1Depois && r1Depois.parentId === null, "parentId de r1 continua null após updateTask rejeitado (não persistiu)");

// 3) changing parentId isn't falsely blocked by an unrelated dependsOnId
// chain on the same tasks
const p1 = await createTask({ title: "P1", workspace: "pessoal" });
const p2 = await createTask({ title: "P2", workspace: "pessoal" });
const p3 = await createTask({ title: "P3", workspace: "pessoal" });
await updateTask(p1.id, { dependsOnId: p2.id }); // p1 depende de p2
await updateTask(p2.id, { dependsOnId: p3.id }); // p2 depende de p3 (cadeia p1->p2->p3 em dependsOnId)
const p3ComParent = await updateTask(p3.id, { parentId: p1.id }); // sem relação com a cadeia de dependsOnId acima
ok(p3ComParent.parentId === p1.id, "mudar parentId não é bloqueado por cadeia de dependsOnId não relacionada (sem cross-contaminação)");

// 3b) vice versa: changing dependsOnId isn't falsely blocked by an unrelated
// parentId chain on the same tasks
const q1 = await createTask({ title: "Q1", workspace: "pessoal" });
const q2 = await createTask({ title: "Q2", workspace: "pessoal" });
const q3 = await createTask({ title: "Q3", workspace: "pessoal" });
await updateTask(q1.id, { parentId: q2.id }); // q1 -> q2
await updateTask(q2.id, { parentId: q3.id }); // q2 -> q3 (cadeia q1->q2->q3 em parentId)
const q3ComDepends = await updateTask(q3.id, { dependsOnId: q1.id }); // sem relação com a cadeia de parentId acima
ok(q3ComDepends.dependsOnId === q1.id, "mudar dependsOnId não é bloqueado por cadeia de parentId não relacionada (sem cross-contaminação)");

// 4) self-reference is rejected on both parentId and dependsOnId
const s1 = await createTask({ title: "S1", workspace: "pessoal" });
const erroSelfParent = await esperaErro(() => updateTask(s1.id, { parentId: s1.id }));
ok(erroSelfParent !== null && /ciclo/i.test(erroSelfParent), "parentId apontando para si mesmo é rejeitado");
const erroSelfDepends = await esperaErro(() => updateTask(s1.id, { dependsOnId: s1.id }));
ok(erroSelfDepends !== null && /ciclo/i.test(erroSelfDepends), "dependsOnId apontando para si mesmo é rejeitado");
const s1Depois = (await listTasks({})).find((t) => t.id === s1.id);
ok(!!s1Depois && s1Depois.parentId === null && s1Depois.dependsOnId === null, "s1 continua sem parentId/dependsOnId após as duas rejeições");

// --- Task 6b (plan gap): plannedTime, deadlineTime, estimateMin, sourcePath fields
// Verify createTask and updateTask leave these fields reachable (no longer silently ignored)

// 1) createTask with estimateMin persists
const t1 = await createTask({
  title: "T1",
  workspace: "pessoal",
  estimateMin: 90,
  plannedTime: "14:30",
  sourcePath: "/path/to/task",
});
ok(t1.estimateMin === 90, "estimateMin gravado via createTask");
ok(t1.plannedTime === "14:30", "plannedTime gravado via createTask");
ok(t1.sourcePath === "/path/to/task", "sourcePath gravado via createTask");

// 2) reading via listTasks confirms persistence
const t1Lido = (await listTasks({})).find((t) => t.id === t1.id);
ok(!!t1Lido && t1Lido.estimateMin === 90, "estimateMin persiste em listTasks");
ok(!!t1Lido && t1Lido.plannedTime === "14:30", "plannedTime persiste em listTasks");
ok(!!t1Lido && t1Lido.sourcePath === "/path/to/task", "sourcePath persiste em listTasks");

// 3) updateTask can set and clear deadlineTime
const t1Updated = await updateTask(t1.id, { deadlineTime: "18:00" });
ok(t1Updated.deadlineTime === "18:00", "updateTask seta deadlineTime");
const t1Limpo = await updateTask(t1.id, { deadlineTime: null });
ok(t1Limpo.deadlineTime === null, "updateTask limpa deadlineTime (seta null)");

// 4) updateTask can set and clear plannedTime
const t1PlannedSet = await updateTask(t1.id, { plannedTime: "09:00" });
ok(t1PlannedSet.plannedTime === "09:00", "updateTask seta plannedTime");
const t1PlannedClear = await updateTask(t1.id, { plannedTime: null });
ok(t1PlannedClear.plannedTime === null, "updateTask limpa plannedTime");

// 5) updateTask can set and clear sourcePath
const t1SourceSet = await updateTask(t1.id, { sourcePath: "/new/path" });
ok(t1SourceSet.sourcePath === "/new/path", "updateTask seta sourcePath");
const t1SourceClear = await updateTask(t1.id, { sourcePath: null });
ok(t1SourceClear.sourcePath === null, "updateTask limpa sourcePath");

report();
