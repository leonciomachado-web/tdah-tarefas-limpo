import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.email-digest-test.db");

const { proporEmailDigestItem, listEmailDigestItems, marcarEmailDigestItemRevisado } = await import(
  "../lib/emailDigest.ts"
);

let lancouContaInvalida = false;
try {
  await proporEmailDigestItem({
    account: "conta-inventada",
    messageId: "m1",
    remetente: "fulano@example.com",
    assunto: "Assunto",
    recebidoEm: new Date(),
    classificacao: "responder",
    resumo: "resumo qualquer",
  });
} catch {
  lancouContaInvalida = true;
}
ok(lancouContaInvalida, "proporEmailDigestItem com account inválida lança");

let lancouClassificacaoInvalida = false;
try {
  await proporEmailDigestItem({
    account: "trabalho",
    messageId: "m2",
    remetente: "fulano@example.com",
    assunto: "Assunto",
    recebidoEm: new Date(),
    classificacao: "arquivar",
    resumo: "resumo qualquer",
  });
} catch {
  lancouClassificacaoInvalida = true;
}
ok(lancouClassificacaoInvalida, "proporEmailDigestItem com classificacao inválida lança");

let lancouResumoVazio = false;
try {
  await proporEmailDigestItem({
    account: "trabalho",
    messageId: "m3",
    remetente: "fulano@example.com",
    assunto: "Assunto",
    recebidoEm: new Date(),
    classificacao: "ignorar",
    resumo: "   ",
  });
} catch {
  lancouResumoVazio = true;
}
ok(lancouResumoVazio, "proporEmailDigestItem com resumo vazio lança");

const item1 = await proporEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-1",
  remetente: "cliente@example.com",
  assunto: "Prazo da proposta",
  recebidoEm: new Date("2026-09-17T10:00:00Z"),
  classificacao: "responder",
  resumo: "Cliente cobrando prazo da proposta, tom neutro, sem urgência real.",
  rascunhoId: "draft-abc",
});
ok(item1.status === "pendente", "item novo começa pendente");
ok(item1.rascunhoId === "draft-abc", "guarda o rascunhoId quando informado");

const item2 = await proporEmailDigestItem({
  account: "pessoal",
  messageId: "gmail-msg-2",
  remetente: "newsletter@example.com",
  assunto: "Newsletter semanal",
  recebidoEm: new Date("2026-09-17T09:00:00Z"),
  classificacao: "ignorar",
  resumo: "Newsletter automática, sem ação necessária.",
});
ok(item2.rascunhoId === null, "item 'ignorar' sem rascunhoId fica null");

const todos = await listEmailDigestItems();
ok(todos.length === 2, "listEmailDigestItems sem filtro devolve os 2 itens");

const pendentes = await listEmailDigestItems({ status: "pendente" });
ok(pendentes.length === 2, "os 2 itens começam pendentes");

// Idempotência: reproponhar o MESMO messageId/account não duplica nem
// sobrescreve o resumo já gravado (design §4, Step 5).
const item1DeNovo = await proporEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-1",
  remetente: "cliente@example.com",
  assunto: "Prazo da proposta (assunto mudou)",
  recebidoEm: new Date("2026-09-17T10:00:00Z"),
  classificacao: "responder",
  resumo: "resumo diferente, não deveria sobrescrever",
});
ok(item1DeNovo.id === item1.id, "reproposta do mesmo [account, messageId] devolve a linha existente");
ok(item1DeNovo.resumo === item1.resumo, "reproposta não sobrescreve o resumo já gravado");
const aposReproposta = await listEmailDigestItems();
ok(aposReproposta.length === 2, "reproposta não cria uma linha duplicada");

// Marcar revisado.
const revisado = await marcarEmailDigestItemRevisado(item2.id);
ok(revisado.status === "revisado", "marcarEmailDigestItemRevisado muda o status");

const pendentesDepois = await listEmailDigestItems({ status: "pendente" });
ok(
  pendentesDepois.length === 1 && pendentesDepois[0].id === item1.id,
  "listEmailDigestItems({status:'pendente'}) não inclui mais o item revisado"
);

// Reproposta de um item JÁ revisado não ressuscita como pendente.
const item2DeNovo = await proporEmailDigestItem({
  account: "pessoal",
  messageId: "gmail-msg-2",
  remetente: "newsletter@example.com",
  assunto: "Newsletter semanal",
  recebidoEm: new Date("2026-09-17T09:00:00Z"),
  classificacao: "ignorar",
  resumo: "Newsletter automática, sem ação necessária.",
});
ok(item2DeNovo.status === "revisado", "reproposta de item já revisado não ressuscita como pendente");

let lancouIdInexistente = false;
try {
  await marcarEmailDigestItemRevisado("id-que-nao-existe");
} catch {
  lancouIdInexistente = true;
}
ok(lancouIdInexistente, "marcarEmailDigestItemRevisado com id inexistente lança");

report();
