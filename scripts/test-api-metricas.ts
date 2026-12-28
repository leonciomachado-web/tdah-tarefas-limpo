import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-metricas-test.db");

const { NextRequest } = await import("next/server");
const { GET } = await import("../app/api/metricas/route.ts");
const { POST } = await import("../app/api/tasks/route.ts");
const { PATCH: PATCH_ID } = await import("../app/api/tasks/[id]/route.ts");

// Create a complete case: root + child, with tempoDecorridoMs filled in
const raizRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "Entrada — revisar pedido: 12345-67.89012.3456789 (TJDG)",
      workspace: "produtos",
    }),
  })
);
ok(raizRes.status === 201, "POST raiz retorna 201");
const raizBody = await raizRes.json();
const raizId = raizBody.task.id;

const filhaRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "Enviar relatório",
      workspace: "produtos",
      parentId: raizId,
      dependsOnId: raizId,
    }),
  })
);
ok(filhaRes.status === 201, "POST filha retorna 201");
const filhaBody = await filhaRes.json();
const filhaId = filhaBody.task.id;

// Mark the child as complete to fill in tempoDecorridoMs
const completaRes = await PATCH_ID(
  new NextRequest(`http://localhost/api/tasks/${filhaId}`, {
    method: "PATCH",
    body: JSON.stringify({ complete: true }),
  }),
  { params: Promise.resolve({ id: filhaId }) }
);
ok(completaRes.status === 200, "PATCH complete retorna 200");

// Create a second in-progress case (no tempoDecorridoMs; null)
const raiz2Res = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "Entrada — revisar pedido: 99999-99.99999.9999999 (TJDG)",
      workspace: "produtos",
    }),
  })
);
ok(raiz2Res.status === 201, "POST raiz2 retorna 201");
const raiz2Body = await raiz2Res.json();
const raiz2Id = raiz2Body.task.id;

const filha2Res = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "Analisar",
      workspace: "produtos",
      parentId: raiz2Id,
      dependsOnId: raiz2Id,
    }),
  })
);
ok(filha2Res.status === 201, "POST filha2 retorna 201");
const filha2Body = await filha2Res.json();

// Now call GET /api/metricas
const metricasRes = await GET(new NextRequest("http://localhost/api/metricas"));
ok(metricasRes.status === 200, "GET /api/metricas retorna 200");

const metricasBody = await metricasRes.json();
ok(metricasBody.casos !== undefined, "resposta tem propriedade 'casos'");
ok(Array.isArray(metricasBody.casos), "casos é um array");
ok(metricasBody.casos.length === 2, "retorna 2 casos");

// Check structure and required fields
const caso1 = metricasBody.casos[0];
ok(caso1.raizId !== undefined, "caso tem raizId");
ok(caso1.titulo !== undefined, "caso tem titulo");
ok(caso1.workspace !== undefined, "caso tem workspace");
ok(caso1.processo !== undefined, "caso tem processo (pode ser null)");
ok(caso1.abertoAt !== undefined, "caso tem abertoAt");
ok(caso1.tempoDecorridoMs !== undefined, "caso tem tempoDecorridoMs");
ok(caso1.tempoTrabalhoAtivoMs !== undefined, "caso tem tempoTrabalhoAtivoMs");
ok(caso1.temTimer !== undefined, "caso tem temTimer");
ok(caso1.qtdTarefas !== undefined, "caso tem qtdTarefas");

// Check ordering: tempoDecorridoMs descending, null values last
// The first case has tempoDecorridoMs (complete), the second is null (in progress)
ok(metricasBody.casos[0].tempoDecorridoMs !== null, "primeiro caso tem tempoDecorridoMs preenchido");
ok(metricasBody.casos[1].tempoDecorridoMs === null, "segundo caso tem tempoDecorridoMs null");

// Check that an in-progress case doesn't invent entregueAt
const caseEmAndamento = metricasBody.casos.find((c: any) => c.raizId === raiz2Id);
ok(caseEmAndamento.entregueAt === null, "caso em andamento não inventa protocolo");

// Check that cases with temTimer:false aren't silently transformed
const caso1temTimer = metricasBody.casos.find((c: any) => c.raizId === raizId);
ok(caso1temTimer !== undefined, "encontra primeiro caso");
ok(typeof caso1temTimer.temTimer === "boolean", "temTimer é boolean");

report();
