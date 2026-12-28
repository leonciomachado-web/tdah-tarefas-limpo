import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-objetivos-test.db");

const { NextRequest } = await import("next/server");
const { GET } = await import("../app/api/objetivos/[raizId]/route.ts");
const { POST } = await import("../app/api/tasks/route.ts");
const { prisma } = await import("../lib/prisma.ts");

// 404: raizId that doesn't exist.
const resInexistente = await GET(new NextRequest("http://localhost/api/objetivos/nao-existe"), {
  params: Promise.resolve({ raizId: "nao-existe" }),
});
ok(resInexistente.status === 404, "raizId inexistente retorna 404");

// 404: the task exists but is standalone (no children); tarefasDoCaso(raizId)
// returns just [task], length===1.
const soltaRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "tarefa solta", workspace: "financas" }),
  })
);
const soltaBody = await soltaRes.json();
const resSolta = await GET(new NextRequest(`http://localhost/api/objetivos/${soltaBody.task.id}`), {
  params: Promise.resolve({ raizId: soltaBody.task.id }),
});
ok(resSolta.status === 404, "raiz sem filhos (tarefasDoCaso length===1) retorna 404");

// 200 with ordering: creates a root + 2 children, and forces the second
// child's createdAt to BEFORE the first; only that way is ordering by
// createdAt asc distinguishable from creation/BFS order.
const raizRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "objetivo com etapas", workspace: "financas" }),
  })
);
const raizBody = await raizRes.json();
const raizId = raizBody.task.id;

const filha1Res = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "etapa 1 (criada primeiro)", workspace: "financas", parentId: raizId }),
  })
);
const filha1Body = await filha1Res.json();

const filha2Res = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "etapa 2 (criada depois, mas createdAt mais antigo)",
      workspace: "financas",
      parentId: raizId,
    }),
  })
);
const filha2Body = await filha2Res.json();

await prisma.task.update({
  where: { id: filha2Body.task.id },
  data: { createdAt: new Date(Date.now() - 60 * 60 * 1000) },
});

const resOk = await GET(new NextRequest(`http://localhost/api/objetivos/${raizId}`), { params: Promise.resolve({ raizId }) });
ok(resOk.status === 200, "raiz com filhos retorna 200");
const body = await resOk.json();
ok(body.raiz.id === raizId, "resposta tem raiz correta");
ok(Array.isArray(body.etapas) && body.etapas.length === 3, "etapas inclui raiz + 2 filhas (3 no total)");
ok(
  body.etapas[0].id === filha2Body.task.id,
  "etapas vêm ordenadas por createdAt asc — a filha2 (createdAt mais antigo) vem primeiro, mesmo criada depois"
);
ok(
  body.etapas.some((e: { id: string }) => e.id === filha1Body.task.id),
  "etapas inclui a filha1"
);

report();
