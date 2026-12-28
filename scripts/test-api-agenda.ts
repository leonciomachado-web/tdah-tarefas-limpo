import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-agenda-test.db");

const { NextRequest } = await import("next/server");
const { POST, GET } = await import("../app/api/tasks/route.ts");
const { PATCH } = await import("../app/api/tasks/[id]/route.ts");

async function criar(body: object) {
  const res = await POST(new NextRequest("http://localhost/api/tasks", { method: "POST", body: JSON.stringify(body) }));
  return (await res.json()).task;
}

const t1 = await criar({ title: "hoje 1", workspace: "pessoal", plannedFor: "2026-07-30", estimateMin: 60 });
const t2 = await criar({ title: "atrasada", workspace: "pessoal", plannedFor: "2026-07-25" });
const t3 = await criar({ title: "sem data", workspace: "pessoal" });

const res = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-07-30&to=2026-08-05"));
ok(res.status === 200, "GET view=agenda retorna 200");
const body = await res.json();
ok(Array.isArray(body.dias) && body.dias.length === 7, "devolve 7 dias (from..to inclusive)");
ok(body.dias[0].data === "2026-07-30", "primeiro dia é o from");
ok(body.dias[0].tarefas.some((t: any) => t.id === t1.id), "t1 aparece no dia 2026-07-30");
ok(typeof body.dias[0].percentual === "number", "dia tem percentual calculado");
ok(body.lanes.atrasado.some((t: any) => t.id === t2.id), "t2 aparece na lane de atrasados");
ok(body.lanes.semData.some((t: any) => t.id === t3.id), "t3 aparece na lane sem data");

const reorderRes = await PATCH(
  new NextRequest(`http://localhost/api/tasks/${t1.id}`, {
    method: "PATCH",
    body: JSON.stringify({ order: 500 }),
  }),
  { params: Promise.resolve({ id: t1.id }) }
);
ok(reorderRes.status === 200, "PATCH order direto (gap ordering) retorna 200");

report();
