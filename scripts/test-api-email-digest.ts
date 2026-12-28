import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-email-digest-test.db");

const { NextRequest } = await import("next/server");
const { GET } = await import("../app/api/email-digest/route.ts");
const { PATCH } = await import("../app/api/email-digest/[id]/route.ts");
const { PORTA_SERVIDOR } = await import("../lib/originGuard.ts");
const { proporEmailDigestItem } = await import("../lib/emailDigest.ts");

const ORIGEM_VALIDA = `http://localhost:${PORTA_SERVIDOR}`;

const resVazio = await GET();
ok(resVazio.status === 200, "GET /api/email-digest retorna 200");
const bodyVazio = await resVazio.json();
ok(Array.isArray(bodyVazio.itens) && bodyVazio.itens.length === 0, "GET sem itens devolve lista vazia");

const item1 = await proporEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-1",
  remetente: "cliente@example.com",
  assunto: "Prazo da proposta",
  recebidoEm: new Date("2026-09-17T10:00:00Z"),
  classificacao: "responder",
  resumo: "Cliente cobrando prazo, tom neutro.",
  rascunhoId: "draft-abc",
});
const item2 = await proporEmailDigestItem({
  account: "pessoal",
  messageId: "gmail-msg-2",
  remetente: "newsletter@example.com",
  assunto: "Newsletter semanal",
  recebidoEm: new Date("2026-09-17T09:00:00Z"),
  classificacao: "ignorar",
  resumo: "Newsletter automática, sem ação necessária.",
});

const resComItens = await GET();
const bodyComItens = await resComItens.json();
ok(bodyComItens.itens.length === 2, "GET com 2 itens pendentes devolve os 2");

const resMalformado = await PATCH(
  new NextRequest(`http://localhost/api/email-digest/${item1.id}`, {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: "{invalido",
  }),
  { params: Promise.resolve({ id: item1.id }) }
);
ok(resMalformado.status === 400, "PATCH com JSON malformado retorna 400");

const resStatusErrado = await PATCH(
  new NextRequest(`http://localhost/api/email-digest/${item1.id}`, {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ status: "pendente" }),
  }),
  { params: Promise.resolve({ id: item1.id }) }
);
ok(resStatusErrado.status === 400, "PATCH com status diferente de 'revisado' retorna 400");

const resOrigemHostil = await PATCH(
  new NextRequest(`http://localhost/api/email-digest/${item1.id}`, {
    method: "PATCH",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ status: "revisado" }),
  }),
  { params: Promise.resolve({ id: item1.id }) }
);
ok(resOrigemHostil.status === 403, "PATCH com Origin cross-site retorna 403");

const aposHostil = await (await GET()).json();
ok(aposHostil.itens.length === 2, "PATCH com Origin cross-site não escreveu (item continua pendente)");

const resValido = await PATCH(
  new NextRequest(`http://localhost/api/email-digest/${item1.id}`, {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ status: "revisado" }),
  }),
  { params: Promise.resolve({ id: item1.id }) }
);
ok(resValido.status === 200, "PATCH válido retorna 200");
const bodyValido = await resValido.json();
ok(bodyValido.status === "revisado", "PATCH válido marca o item como revisado");

const resApos = await GET();
const bodyApos = await resApos.json();
ok(
  bodyApos.itens.length === 1 && bodyApos.itens[0].id === item2.id,
  "GET depois do PATCH não inclui mais o item revisado"
);

const resIdInexistente = await PATCH(
  new NextRequest("http://localhost/api/email-digest/id-inexistente", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ status: "revisado" }),
  }),
  { params: Promise.resolve({ id: "id-inexistente" }) }
);
ok(resIdInexistente.status === 404, "PATCH com id inexistente retorna 404");

report();
