import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-suggestions-test.db");

const { NextRequest } = await import("next/server");
const { PATCH } = await import("../app/api/suggestions/[id]/route.ts");
const { createTask } = await import("../lib/tasks.ts");
const { createSuggestion } = await import("../lib/suggestions.ts");

// The only one of the 6 mutable routes with no HTTP-level test before this
// phase (test-suggestions.ts tests lib/suggestions.ts directly, without
// going through NextRequest/route.ts); this file covers the happy path via
// HTTP, same pattern as scripts/test-api-settings-ics.ts.
const t = await createTask({ title: "enviar relatório", workspace: "financas" });
const s1 = await createSuggestion({
  taskId: t.id,
  kind: "deadline",
  value: "2026-08-04",
  rationale: "prazo do pedido é 04/08",
});

const acceptRes = await PATCH(
  new NextRequest(`http://localhost/api/suggestions/${s1.id}`, {
    method: "PATCH",
    body: JSON.stringify({ accept: true }),
  }),
  { params: Promise.resolve({ id: s1.id }) }
);
ok(acceptRes.status === 200, "PATCH accept:true retorna 200");
const acceptBody = await acceptRes.json();
ok(acceptBody.resultado.deadline === "2026-08-04", "aceitar grava o deadline sugerido na Task");

const s2 = await createSuggestion({
  taskId: t.id,
  kind: "priority",
  value: "alta",
  rationale: "prazo fatal em 5 dias",
});
const rejectRes = await PATCH(
  new NextRequest(`http://localhost/api/suggestions/${s2.id}`, { method: "PATCH", body: JSON.stringify({}) }),
  { params: Promise.resolve({ id: s2.id }) }
);
ok(rejectRes.status === 200, "PATCH sem accept:true rejeita a sugestão (200)");
const rejectBody = await rejectRes.json();
ok(rejectBody.resultado.status === "rejected", "rejeitar marca status rejected");

// M-1: malformed JSON becomes a clean 400, not a 500.
const malformadoRes = await PATCH(
  new NextRequest(`http://localhost/api/suggestions/${s1.id}`, { method: "PATCH", body: "{invalido" }),
  { params: Promise.resolve({ id: s1.id }) }
);
ok(malformadoRes.status === 400, "PATCH com JSON malformado retorna 400");

report();
