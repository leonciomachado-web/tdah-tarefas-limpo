import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-perfil-tdah-test.db");

const { NextRequest } = await import("next/server");
const { GET, PATCH } = await import("../app/api/perfil-tdah/route.ts");
const { PORTA_SERVIDOR } = await import("../lib/originGuard.ts");

const ORIGEM_VALIDA = `http://localhost:${PORTA_SERVIDOR}`;

const resInicial = await GET();
ok(resInicial.status === 200, "GET /api/perfil-tdah retorna 200");
const bodyInicial = await resInicial.json();
ok(bodyInicial.diagnosticos === null, "GET inicial: diagnosticos null");
ok(bodyInicial.gatilhos === null, "GET inicial: gatilhos null");
ok(bodyInicial.regulacao === null, "GET inicial: regulacao null");
ok(Object.keys(bodyInicial).length === 3, "GET expõe só os 3 campos curados (nunca id)");

// Malformed JSON -> 400.
const resMalformado = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: "{invalido",
  })
);
ok(resMalformado.status === 400, "PATCH com JSON malformado retorna 400");

// Wrong type -> 400.
const resTipoErrado = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ diagnosticos: 123 }),
  })
);
ok(resTipoErrado.status === 400, "PATCH com diagnosticos como número retorna 400");

// Cross-site origin -> 403, even with a valid body.
const resOrigemHostil = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ diagnosticos: "x" }),
  })
);
ok(resOrigemHostil.status === 403, "PATCH com Origin cross-site retorna 403");

const apos403 = await (await GET()).json();
ok(apos403.diagnosticos === null, "PATCH com Origin cross-site não escreveu (rejeitado antes do write)");

// Valid PATCH.
const resValido = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ diagnosticos: "TDAH combinado", gatilhos: "som alto" }),
  })
);
ok(resValido.status === 200, "PATCH válido retorna 200");
const bodyValido = await resValido.json();
ok(bodyValido.diagnosticos === "TDAH combinado", "PATCH válido persiste diagnosticos");
ok(bodyValido.gatilhos === "som alto", "PATCH válido persiste gatilhos");
ok(bodyValido.regulacao === null, "PATCH válido: regulacao continua null (campo ausente)");

// A partial update doesn't touch the other fields.
const resParcial = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ regulacao: "abafador, Kindle" }),
  })
);
const bodyParcial = await resParcial.json();
ok(bodyParcial.diagnosticos === "TDAH combinado", "PATCH parcial não mexe em diagnosticos");
ok(bodyParcial.regulacao === "abafador, Kindle", "PATCH parcial seta regulacao");

// An explicit null clears the field.
const resLimpar = await PATCH(
  new NextRequest("http://localhost/api/perfil-tdah", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ diagnosticos: null }),
  })
);
const bodyLimpar = await resLimpar.json();
ok(bodyLimpar.diagnosticos === null, "PATCH com null explícito limpa diagnosticos");
ok(bodyLimpar.gatilhos === "som alto", "limpar um campo não mexe nos outros");

report();
