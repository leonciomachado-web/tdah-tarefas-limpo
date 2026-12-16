import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-settings-ics-test.db");

const { NextRequest } = await import("next/server");
const { GET, PUT } = await import("../app/api/settings/ics/route.ts");

const antes = await (await GET()).json();
ok(antes.url === null, "sem configuração prévia, url é null");

const putRes = await PUT(
  new NextRequest("http://localhost/api/settings/ics", { method: "PUT", body: JSON.stringify({ url: "https://calendar.google.com/x.ics" }) })
);
ok(putRes.status === 200, "PUT retorna 200");

const depois = await (await GET()).json();
ok(depois.url === "https://calendar.google.com/x.ics", "GET reflete a URL configurada");

// M-1: malformed JSON used to become a 500 (request.json() outside the
// try/catch); now it's a clean 400.
const malformadoRes = await PUT(
  new NextRequest("http://localhost/api/settings/ics", { method: "PUT", body: "{invalido" })
);
ok(malformadoRes.status === 400, "PUT com JSON malformado retorna 400");

report();
