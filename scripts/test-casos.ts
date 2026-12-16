import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.casos-test.db");

const { createTask, completeTask, updateTask } = await import("../lib/tasks.ts");
const { startTimeEntry, closeOpenTimeEntry } = await import("../lib/timeEntries.ts");
const { prisma } = await import("../lib/prisma.ts");
const { raizDoCaso, tarefasDoCaso, ultimaDaCadeia, registrarMarco, metricasDeCaso, listarCasos } = await import(
  "../lib/casos.ts"
);

// --- structure: root "revisar pedido" -> child "enviar relatório" (parentId + dependsOnId) ---
const raiz = await createTask({ title: "revisar pedido", workspace: "financas" });
const filha = await createTask({ title: "enviar relatório", workspace: "financas" });
await updateTask(filha.id, { parentId: raiz.id, dependsOnId: raiz.id });

const raizViaFilha = await raizDoCaso(filha.id);
ok(raizViaFilha !== null && raizViaFilha.id === raiz.id, "raizDoCaso sobe por parentId (a partir da filha)");
const raizViaRaiz = await raizDoCaso(raiz.id);
ok(raizViaRaiz !== null && raizViaRaiz.id === raiz.id, "raizDoCaso encontrada também a partir da própria raiz");

const tarefasCaso = await tarefasDoCaso(raiz.id);
ok(
  tarefasCaso.length === 2 && tarefasCaso.some((t) => t.id === raiz.id) && tarefasCaso.some((t) => t.id === filha.id),
  "tarefasDoCaso monta o caso inteiro (raiz + filha)",
);

const folha = ultimaDaCadeia(tarefasCaso);
ok(folha !== null && folha.id === filha.id, "última da cadeia é quem depende e ninguém depende dela");

// --- milestones ---

// FIRST timer of the case; opens on the root
const entradaRaiz = await startTimeEntry(raiz.id);
ok(entradaRaiz !== null, "timer abre normalmente na raiz");
const marcosComecouAnalise1 = await prisma.taskEvento.findMany({
  where: { taskId: raiz.id, campo: "marco:comecou" },
});
ok(
  marcosComecouAnalise1.length === 1 && marcosComecouAnalise1[0].valorNovo === entradaRaiz!.startedAt.toISOString(),
  "startTimeEntry registra marco:comecou na RAIZ, timestamp = startedAt do primeiro timer",
);

// SECOND timer of the case, on ANOTHER task in the same case; doesn't duplicate the milestone
await closeOpenTimeEntry(raiz.id, "executada");
await startTimeEntry(filha.id);
const marcosComecouAnalise2 = await prisma.taskEvento.findMany({
  where: { taskId: raiz.id, campo: "marco:comecou" },
});
ok(marcosComecouAnalise2.length === 1, "abrir um SEGUNDO timer (outra tarefa do caso) não duplica o marco");

// direct idempotency of registrarMarco
await registrarMarco(raiz.id, "comecou", new Date());
const marcosComecouAnalise3 = await prisma.taskEvento.findMany({
  where: { taskId: raiz.id, campo: "marco:comecou" },
});
ok(marcosComecouAnalise3.length === 1, "registrarMarco chamado de novo com o mesmo taskId+marco é no-op (idempotente)");

// completing the ROOT (which isn't the last in the chain) does NOT mark entregou
await closeOpenTimeEntry(filha.id, "executada");
await completeTask(raiz.id);
const marcosEntregouAntes = await prisma.taskEvento.findMany({
  where: { taskId: raiz.id, campo: "marco:entregou" },
});
ok(marcosEntregouAntes.length === 0, "concluir a RAIZ (que não é a última) NÃO marca entregou");

// completing the LEAF (last in the chain) marks entregou on the ROOT
const filhaConcluida = await completeTask(filha.id);
const marcosEntregouDepois = await prisma.taskEvento.findMany({
  where: { taskId: raiz.id, campo: "marco:entregou" },
});
ok(
  marcosEntregouDepois.length === 1 &&
    marcosEntregouDepois[0].valorNovo === filhaConcluida.completedAt!.toISOString(),
  "conclusão da folha marca entregou na raiz, com o completedAt da folha",
);

// marco:abriu is never recorded (abertoAt is createdAt/the 'criada' event, not its own milestone)
const marcosAbriu = await prisma.taskEvento.findMany({ where: { campo: "marco:abriu" } });
ok(marcosAbriu.length === 0, "nenhum marco:abriu é gravado em nenhuma tarefa");

// --- metrics: the TWO numbers, the whole point of this phase ---
// Isolated case, with controlled dates so elapsed != active work by
// construction (not by coincidence of the test's timing).
const raizM = await createTask({ title: "M raiz", workspace: "financas" });
const filhaM = await createTask({ title: "M filha", workspace: "financas" });
await updateTask(filhaM.id, { parentId: raizM.id, dependsOnId: raizM.id });

const dezDiasAtras = new Date(Date.now() - 10 * 24 * 60 * 60 * 1000);
await prisma.task.update({ where: { id: raizM.id }, data: { createdAt: dezDiasAtras } });

// 3h of closed active work, spread across the TWO tasks in the case
const baseM = Date.now() - 5 * 24 * 60 * 60 * 1000;
await prisma.timeEntry.create({
  data: { taskId: raizM.id, startedAt: new Date(baseM), endedAt: new Date(baseM + 60 * 60000), endReason: "executada" },
}); // 1h on the root
await prisma.timeEntry.create({
  data: {
    taskId: filhaM.id,
    startedAt: new Date(baseM + 2 * 60 * 60000),
    endedAt: new Date(baseM + 4 * 60 * 60000),
    endReason: "executada",
  },
}); // 2h on the child

const entregouEm = new Date();
const filhaMConcluida = await prisma.task.update({
  where: { id: filhaM.id },
  data: { status: "done", completedAt: entregouEm },
});
const raizMRecarregada = await prisma.task.findUniqueOrThrow({ where: { id: raizM.id } });
const tarefasM = [raizMRecarregada, filhaMConcluida];
const entradasM = await prisma.timeEntry.findMany({ where: { taskId: { in: [raizM.id, filhaM.id] } } });

const metricasM = metricasDeCaso(raizMRecarregada, tarefasM, entradasM);
ok(
  metricasM.tempoDecorridoMs === entregouEm.getTime() - dezDiasAtras.getTime(),
  "tempoDecorridoMs é wall-clock (entregueAt - abertoAt)",
);
ok(metricasM.tempoTrabalhoAtivoMs === 3 * 60 * 60000, "tempoTrabalhoAtivoMs soma os timers fechados das DUAS tarefas, não só a raiz");
ok(metricasM.tempoTrabalhoAtivoMs !== metricasM.tempoDecorridoMs, "os dois números são distintos — é a razão de ser da página");

// Task 1 (Phase D): etapasConcluidas: only the child is done (root stays "todo").
ok(metricasM.etapasConcluidas === 1, "etapasConcluidas conta só a filha concluída (raiz ainda 'todo')");

// --- data honesty: the most important rule ---

// a case with NO TimeEntry at all
const raizH = await createTask({ title: "H raiz", workspace: "financas" });
const filhaHCriada = await createTask({ title: "H filha", workspace: "financas" });
const filhaH = await updateTask(filhaHCriada.id, { parentId: raizH.id, dependsOnId: raizH.id });
const metricasH = metricasDeCaso(raizH, [raizH, filhaH], []);
ok(
  metricasH.temTimer === false && metricasH.tempoTrabalhoAtivoMs === 0,
  "sem timer: temTimer===false E tempoTrabalhoAtivoMs===0 (nunca um número fabricado)",
);
ok(
  metricasH.entregueAt === null && metricasH.tempoDecorridoMs === null,
  "caso não concluído: entregueAt===null e tempoDecorridoMs===null (não inventa data nem zera o decorrido)",
);
ok(metricasH.iniciadoAt === null, "iniciadoAt===null quando não há timer — nunca inferido de updatedAt");
ok(metricasH.etapasConcluidas === 0, "etapasConcluidas===0 quando nenhuma etapa (incl. raiz) está done");

// --- case definition ---

const solta = await createTask({ title: "tarefa solta", workspace: "financas" });
ok(await raizDoCaso(solta.id) === null, "tarefa solta (parentId null, sem filhos) NÃO é raiz de caso");

const casos = await listarCasos();
ok(!casos.some((c) => c.raizId === solta.id), "tarefa solta (sem filhos) NÃO aparece em listarCasos()");
ok(casos.some((c) => c.raizId === raiz.id), "caso raiz+filha aparece em listarCasos()");

// a root with a child shows up even without a protocol step created
// (a finding from the integration with no entrega candidate: only task 1
// exists, with some generic child; the case exists structurally, protocolo
// stays "-")
const raizSemProtocolo = await createTask({ title: "sem candidato de entrega", workspace: "financas" });
const filhoGenerico = await createTask({ title: "sub-passo qualquer", workspace: "financas" });
await updateTask(filhoGenerico.id, { parentId: raizSemProtocolo.id }); // no dependsOnId
const casosDepois = await listarCasos();
const casoSemProtocolo = casosDepois.find((c) => c.raizId === raizSemProtocolo.id);
ok(
  casoSemProtocolo !== undefined && casoSemProtocolo.entregueAt === null,
  "raiz com filho aparece mesmo sem a etapa de protocolo criada; entregueAt fica null ('—' na UI)",
);

// completing the ROOT of this same case (with NO dependsOnId anywhere in
// the case) must NOT trigger marco:entregou; a critical bug from the
// Task 8 review: `ultimaDaCadeia` treated the root, on the loop's first
// pass, as if it were trivially the leaf itself. A completed "revisar
// análise" with no entrega candidate is the OPPOSITE of delivery.
await completeTask(raizSemProtocolo.id);
const marcosProtocoloRaizSemProtocolo = await prisma.taskEvento.findMany({
  where: { taskId: raizSemProtocolo.id, campo: "marco:entregou" },
});
ok(
  marcosProtocoloRaizSemProtocolo.length === 0,
  "concluir a RAIZ de um caso sem NENHUM dependsOnId (cadeia desconhecida) NÃO grava marco:entregou",
);
const casosAposConcluirRaiz = await listarCasos();
const casoSemProtocoloDepoisDeConcluir = casosAposConcluirRaiz.find((c) => c.raizId === raizSemProtocolo.id);
ok(
  casoSemProtocoloDepoisDeConcluir !== undefined && casoSemProtocoloDepoisDeConcluir.entregueAt === null,
  "mesmo com a raiz status:done, listarCasos() continua reportando entregueAt===null (cadeia desconhecida, não protocolável)",
);
ok(
  casoSemProtocoloDepoisDeConcluir !== undefined && casoSemProtocoloDepoisDeConcluir.etapasConcluidas === 1,
  "etapasConcluidas conta a RAIZ quando ela está done (mesma convenção de qtdTarefas — filhoGenerico continua não-done)",
);

// a chain DISCONNECTED from the root: there's a dependsOnId link somewhere
// in the case (C2 depends on C1), but the ROOT has no direct successor.
// Finding from the Task 8 re-review: the old guard
// (`existeAlgumaLigacaoPorDependsOnId`) looked at the whole case and came
// back `true` here, falling through to the root's `return atual` on the
// first pass; the same false positive the guard was supposed to eliminate,
// just via a different path. The simplified guard (only asks whether the
// ROOT has a direct successor) gets it right.
const raizR = await createTask({ title: "R raiz", workspace: "financas" });
const c1 = await createTask({ title: "C1", workspace: "financas" });
const c2 = await createTask({ title: "C2", workspace: "financas" });
await updateTask(c1.id, { parentId: raizR.id }); // dependsOnId: null
await updateTask(c2.id, { parentId: raizR.id, dependsOnId: c1.id }); // links to C1, not to the root

await completeTask(raizR.id);
const marcosProtocoloRaizDesconectada = await prisma.taskEvento.findMany({
  where: { taskId: raizR.id, campo: "marco:entregou" },
});
ok(
  marcosProtocoloRaizDesconectada.length === 0,
  "concluir a RAIZ de um caso com dependsOnId em outro lugar (C2->C1), mas SEM sucessor direto da raiz, NÃO grava marco:entregou",
);
const casosAposRaizDesconectada = await listarCasos();
const casoRaizDesconectada = casosAposRaizDesconectada.find((c) => c.raizId === raizR.id);
ok(
  casoRaizDesconectada !== undefined && casoRaizDesconectada.entregueAt === null,
  "listarCasos() continua reportando entregueAt===null para a raiz desconectada, mesmo status:done",
);

report();
