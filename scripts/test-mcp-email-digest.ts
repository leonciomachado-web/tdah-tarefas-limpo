import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-email-digest-test.db");

const { handleProposeEmailDigestItem, handleListEmailDigestItems } = await import("../mcp-server/tools.ts");
const { listEmailDigestItems } = await import("../lib/emailDigest.ts");

const res1 = await handleProposeEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-1",
  remetente: "cliente@example.com",
  assunto: "Prazo da proposta",
  recebidoEm: "2026-09-17T10:00:00Z",
  classificacao: "responder",
  resumo: "Cliente cobrando prazo, tom neutro.",
  rascunhoId: "draft-abc",
});
ok(res1.isError !== true, "propose_email_digest_item aceita um item válido");
const item1 = JSON.parse(res1.content[0].text as string);
ok(item1.status === "pendente", "item criado começa pendente");

const resContaInvalida = await handleProposeEmailDigestItem({
  account: "conta-inventada",
  messageId: "gmail-msg-2",
  remetente: "x@example.com",
  assunto: "Assunto",
  recebidoEm: "2026-09-17T10:00:00Z",
  classificacao: "ignorar",
  resumo: "resumo",
});
ok(resContaInvalida.isError === true, "account inválida retorna erro, nunca sucesso silencioso");

const resDuplicado = await handleProposeEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-1",
  remetente: "cliente@example.com",
  assunto: "Assunto mudou",
  recebidoEm: "2026-09-17T10:00:00Z",
  classificacao: "responder",
  resumo: "resumo diferente",
});
const itemDuplicado = JSON.parse(resDuplicado.content[0].text as string);
ok(itemDuplicado.id === item1.id, "chamar de novo com o mesmo [account, messageId] devolve a linha existente");

const todos = await listEmailDigestItems();
ok(todos.length === 1, "não duplicou linha no banco");

const res2 = await handleProposeEmailDigestItem({
  account: "pessoal",
  messageId: "gmail-msg-2",
  remetente: "newsletter@example.com",
  assunto: "Newsletter semanal",
  recebidoEm: "2026-09-17T09:00:00Z",
  classificacao: "ignorar",
  resumo: "Newsletter automática, sem ação necessária.",
});
ok(res2.isError !== true, "propose_email_digest_item aceita um segundo item válido");
const item2 = JSON.parse(res2.content[0].text as string);

const resListSemFiltro = await handleListEmailDigestItems({});
ok(resListSemFiltro.isError !== true, "list_email_digest_items sem filtro não retorna erro");
const listaSemFiltro = JSON.parse(resListSemFiltro.content[0].text as string);
ok(
  listaSemFiltro.length === 2 && listaSemFiltro.some((i: { id: string }) => i.id === item1.id),
  "list_email_digest_items sem filtro devolve os itens já propostos"
);

const resListPendente = await handleListEmailDigestItems({ status: "pendente" });
const listaPendente = JSON.parse(resListPendente.content[0].text as string);
ok(
  listaPendente.length === 2,
  "list_email_digest_items com status='pendente' devolve os 2 itens (nenhum revisado ainda)"
);

const { marcarEmailDigestItemRevisado } = await import("../lib/emailDigest.ts");
await marcarEmailDigestItemRevisado(item2.id);

const resListRevisado = await handleListEmailDigestItems({ status: "revisado" });
const listaRevisado = JSON.parse(resListRevisado.content[0].text as string);
ok(
  listaRevisado.length === 1 && listaRevisado[0].id === item2.id,
  "list_email_digest_items com status='revisado' respeita o filtro"
);

const resSoIds = await handleListEmailDigestItems({ somenteIds: true });
const listaSoIds = JSON.parse(resSoIds.content[0].text as string);
ok(
  listaSoIds.length === 2 && Object.keys(listaSoIds[0]).sort().join(",") === "account,messageId",
  "somenteIds=true devolve só account e messageId"
);

const resDesdeFuturo = await handleListEmailDigestItems({ recebidoDesde: "2099-01-01", somenteIds: true });
ok(JSON.parse(resDesdeFuturo.content[0].text as string).length === 0, "recebidoDesde no futuro não devolve nada");

const resDesde = await handleListEmailDigestItems({ recebidoDesde: "2026-09-17", somenteIds: true });
ok(JSON.parse(resDesde.content[0].text as string).length === 2, "recebidoDesde=2026-09-17 inclui os 2 itens");

const resDesdeCompleto = await handleListEmailDigestItems({ recebidoDesde: "2026-09-17" });
ok(
  "resumo" in JSON.parse(resDesdeCompleto.content[0].text as string)[0],
  "sem somenteIds a linha continua completa"
);

report();
