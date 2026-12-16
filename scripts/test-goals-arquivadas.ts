// Contador Goal.concluidasArquivadas no progresso dos objetivos (função pura montarArvoreGoals, sem banco).
import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.goals-arquivadas-test.db");

const { montarArvoreGoals } = await import("../lib/goals.ts");

const base = { title: "x", description: null, status: "ativo", createdAt: new Date(), updatedAt: new Date(), completedAt: null };
const taskBase = { workspace: "musica", criadaPorRotina: false };
const viva = (id: string, status: string) => ({ ...taskBase, id, title: id, status });

// 1. Sem o campo (banco antigo) ou com 0: nada muda.
const semCampo = montarArvoreGoals([{ ...base, id: "g", parentGoalId: null }], new Map([["g", [viva("a", "done"), viva("b", "todo")]]]));
ok(semCampo[0].totalTasks === 2 && semCampo[0].tasksConcluidas === 1, "sem concluidasArquivadas (banco antigo): 1 de 2, como antes");
const comZero = montarArvoreGoals([{ ...base, id: "g", parentGoalId: null, concluidasArquivadas: 0 }], new Map([["g", [viva("a", "done"), viva("b", "todo")]]]));
ok(comZero[0].totalTasks === 2 && comZero[0].tasksConcluidas === 1, "concluidasArquivadas = 0: 1 de 2");

// 2. Arquivadas entram nos dois lados: total e concluidas.
const comArq = montarArvoreGoals([{ ...base, id: "g", parentGoalId: null, concluidasArquivadas: 4 }], new Map([["g", [viva("a", "done"), viva("b", "todo")]]]));
ok(comArq[0].totalTasks === 6 && comArq[0].tasksConcluidas === 5, "4 arquivadas + (1 de 2 vivas) = 5 de 6");
ok(comArq[0].tasks.length === 2, "a lista de tarefas do objetivo continua so com as vivas");

// 3. Objetivo sem nenhuma tarefa viva, so arquivadas: 100%.
const soArq = montarArvoreGoals([{ ...base, id: "g", parentGoalId: null, concluidasArquivadas: 3 }], new Map());
ok(soArq[0].totalTasks === 3 && soArq[0].tasksConcluidas === 3 && soArq[0].tasks.length === 0, "so arquivadas: 3 de 3");

// 4. A soma recursiva usa o contador de cada subobjetivo, sem contar duas vezes.
const arvore = montarArvoreGoals(
  [
    { ...base, id: "raiz", parentGoalId: null, concluidasArquivadas: 2 },
    { ...base, id: "f1", parentGoalId: "raiz", concluidasArquivadas: 5 },
    { ...base, id: "f2", parentGoalId: "raiz", concluidasArquivadas: 0 },
  ],
  new Map([
    ["raiz", [viva("r1", "todo")]],
    ["f1", [viva("a", "done"), viva("b", "todo")]],
    ["f2", [viva("c", "done")]],
  ]),
);
const raiz = arvore[0];
const f1 = raiz.subGoals.find((g) => g.id === "f1")!;
const f2 = raiz.subGoals.find((g) => g.id === "f2")!;
ok(f1.totalTasks === 7 && f1.tasksConcluidas === 6, "f1: 5 arquivadas + 1 de 2 = 6 de 7");
ok(f2.totalTasks === 1 && f2.tasksConcluidas === 1, "f2: 1 de 1");
ok(raiz.totalTasks === 1 + 2 + 7 + 1 && raiz.tasksConcluidas === 0 + 2 + 6 + 1, "raiz soma o proprio contador (2), as vivas (1) e os subobjetivos: 9 concluidas de 11");

// 5. Contador negativo ou invalido nao e esperado; o valor guardado e usado como esta (o job de arquivo garante >= 0).
const nulo = montarArvoreGoals([{ ...base, id: "g", parentGoalId: null, concluidasArquivadas: undefined }], new Map());
ok(nulo[0].totalTasks === 0 && nulo[0].tasksConcluidas === 0, "campo undefined conta como 0");

report();
