import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-feed-ics-test.db");

const { NextRequest } = await import("next/server");
const { POST } = await import("../app/api/tasks/route.ts");
const { GET } = await import("../app/api/feed.ics/route.ts");
const { completeTask } = await import("../lib/tasks.ts");

await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "Enviar relatório", workspace: "financas", deadline: "2026-08-10" }),
  })
);
await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "sem deadline", workspace: "pessoal" }),
  })
);

const res = await GET();
ok(res.headers.get("content-type")?.includes("text/calendar") ?? false, "Content-Type é text/calendar");
const texto = await res.text();
ok(texto.includes("BEGIN:VCALENDAR"), "corpo é um VCALENDAR válido");
ok(texto.includes("Enviar relatório"), "tarefa com deadline aparece no feed");
ok(!texto.includes("sem deadline"), "tarefa sem deadline não aparece no feed");

// Reviewer finding (Task 17): the route filters `deadline !== null && status
// !== "done"`, but no test covered the `status !== "done"` part; create a
// task with a deadline and complete it via completeTask (the real "complete"
// flow), then confirm it disappears from the feed even with a deadline set.
const criada = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "Entregar laudo concluído", workspace: "financas", deadline: "2026-08-15" }),
  })
);
const { task: tarefaParaConcluir } = await criada.json();
await completeTask(tarefaParaConcluir.id);

const resDepoisDeConcluir = await GET();
const textoDepoisDeConcluir = await resDepoisDeConcluir.text();
ok(
  !textoDepoisDeConcluir.includes("Entregar laudo concluído"),
  "tarefa com deadline mas status=done não aparece no feed"
);

report();
