import { ok, report, resetTestDb } from "./test-helpers.ts";
import { bucketOf } from "../lib/bucket.ts";
import { todayCivilDate, proximoDiaCivil } from "../lib/today.ts";

resetTestDb("./prisma/tarefas.api-test.db");

const { NextRequest } = await import("next/server");
const { POST, GET } = await import("../app/api/tasks/route.ts");
const { PATCH } = await import("../app/api/tasks/[id]/route.ts");

const createRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "via api", workspace: "pessoal" }),
  })
);
ok(createRes.status === 201, "POST /api/tasks retorna 201");
const createdBody = await createRes.json();
ok(createdBody.task?.title === "via api", "task criada tem o título certo");

const listRes = await GET(new NextRequest("http://localhost/api/tasks?workspace=pessoal"));
ok(listRes.status === 200, "GET /api/tasks retorna 200");
const listBody = await listRes.json();
ok(listBody.tasks.length === 1, "GET retorna a task criada");

const badRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "ruim", workspace: "invalido" }),
  })
);
ok(badRes.status === 400, "workspace inválido retorna 400");

// M-1: malformed JSON used to become a 500 (request.json() outside the
// try/catch); now it's a clean 400, same handling as any other validation error.
const malformadoRes = await POST(
  new NextRequest("http://localhost/api/tasks", { method: "POST", body: "{invalido" })
);
ok(malformadoRes.status === 400, "POST com JSON malformado retorna 400");

const patchRes = await PATCH(
  new NextRequest(`http://localhost/api/tasks/${createdBody.task.id}`, {
    method: "PATCH",
    body: JSON.stringify({ complete: true }),
  }),
  { params: Promise.resolve({ id: createdBody.task.id }) }
);
ok(patchRes.status === 200, "PATCH complete retorna 200");
const patchBody = await patchRes.json();
ok(patchBody.task.status === "done", "PATCH complete marca status done");

const hojeRes = await GET(new NextRequest("http://localhost/api/tasks?view=hoje"));
ok(hojeRes.status === 200, "GET ?view=hoje retorna 200");

// A task with only a deadline (no plannedFor) needs to show up on the
// right day in the agenda; the route falls back to `plannedFor ?? deadline`
// when plannedFor is null, or the task would be invisible in any bucket
// (an old finding, fixed via this fallback; this test guards against
// regressing it).
const soDeadlineRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "só prazo", workspace: "pessoal", deadline: "2026-09-10" }),
  })
);
const soDeadlineBody = await soDeadlineRes.json();
const agendaRes = await GET(
  new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-09-10&to=2026-09-10")
);
ok(agendaRes.status === 200, "GET ?view=agenda retorna 200");
const agendaBody = await agendaRes.json();
const diaComDeadline = agendaBody.dias.find((d: { data: string }) => d.data === "2026-09-10");
ok(
  !!diaComDeadline?.tarefas.some((t: { id: string }) => t.id === soDeadlineBody.task.id),
  "tarefa só-com-deadline aparece no dia certo (fallback plannedFor ?? deadline)"
);

// isBlocked (parentId/dependsOnId dependency guard) needs a consumer: a
// blocked task (dependsOnId points to something not-done) enters the
// Waiting lane just like status:"waiting"; same lane, same handling, and
// disappears from where it would show up by default (here, No date),
// preserving the invariant of never appearing in two lanes at once.
const dependenciaRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "dependencia nao concluida", workspace: "pessoal" }),
  })
);
const dependenciaBody = await dependenciaRes.json();
const bloqueadaRes = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({
      title: "bloqueada por dependencia",
      workspace: "pessoal",
      dependsOnId: dependenciaBody.task.id,
    }),
  })
);
const bloqueadaBody = await bloqueadaRes.json();
const agendaComBloqueioRes = await GET(
  new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-09-10&to=2026-09-10")
);
const agendaComBloqueioBody = await agendaComBloqueioRes.json();
ok(
  agendaComBloqueioBody.lanes.aguardando.some((t: { id: string }) => t.id === bloqueadaBody.task.id),
  "tarefa bloqueada por dependência aparece na lane Aguardando"
);
ok(
  !agendaComBloqueioBody.lanes.semData.some((t: { id: string }) => t.id === bloqueadaBody.task.id),
  "tarefa bloqueada some de Sem data (nunca em duas lanes ao mesmo tempo)"
);

// Architectural finding (HANDOFF, pending item #2.1): a deadline-only task
// whose day falls within this calendar week, but OUTSIDE the from..to
// range the frontend asked for (e.g. "Day" mode, which asks for just
// today), used to have nowhere to show up: it doesn't match any day in
// `dias` (out of range) nor any lane (bucketOf gives "esta_semana", not
// "atrasado" or "sem_data"). `lanes.estaSemana` covers exactly this bucket,
// same as atrasado/semData: independent of the requested range, computed
// over ALL tasks; only tasks without a `plannedFor` land here (a task with
// `plannedFor` already has a guaranteed spot on the right day once the user
// navigates there; the gap was only for deadline-only, never-triaged
// tasks).
const hojeReal = todayCivilDate();
let diaEstaSemana: string | null = proximoDiaCivil(hojeReal);
for (let i = 0; i < 7 && bucketOf({ plannedFor: null, deadline: diaEstaSemana, status: "todo" }, hojeReal) !== "esta_semana"; i++) {
  diaEstaSemana = proximoDiaCivil(diaEstaSemana);
}
const aindaEstaSemana = bucketOf({ plannedFor: null, deadline: diaEstaSemana, status: "todo" }, hojeReal) === "esta_semana";
if (aindaEstaSemana) {
  const forADoRangeRes = await POST(
    new NextRequest("http://localhost/api/tasks", {
      method: "POST",
      body: JSON.stringify({ title: "prazo esta semana, ainda nao triado", workspace: "pessoal", deadline: diaEstaSemana }),
    })
  );
  const forADoRangeBody = await forADoRangeRes.json();
  // Asks for just today; simulates "Day" mode (frontend, anchor=today),
  // which doesn't include `diaEstaSemana` in the range.
  const agendaModoDiaRes = await GET(
    new NextRequest(`http://localhost/api/tasks?view=agenda&from=${hojeReal}&to=${hojeReal}`)
  );
  const agendaModoDiaBody = await agendaModoDiaRes.json();
  ok(
    agendaModoDiaBody.lanes.estaSemana.some((t: { id: string }) => t.id === forADoRangeBody.task.id),
    "tarefa só-com-deadline desta semana, fora do range pedido, aparece em lanes.estaSemana"
  );
} else {
  ok(true, "hoje é domingo civil — sem dia futuro classificável como esta_semana, teste pulado");
}

report();
