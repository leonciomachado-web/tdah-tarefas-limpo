import { ok, report, resetTestDb } from "./test-helpers.ts";
import type { PerfilObservacaoOrigem } from "../lib/validation.ts";

resetTestDb("./prisma/tarefas.perfil-tdah-test.db");

const { getPerfilTdah, updatePerfilTdah, registrarObservacao, listObservacoes } = await import("../lib/perfilTdah.ts");
const { prisma } = await import("../lib/prisma.ts");

// --- PerfilTdah (singleton) ---

const inicial = await getPerfilTdah();
ok(inicial.diagnosticos === null, "diagnosticos começa null");
ok(inicial.gatilhos === null, "gatilhos começa null");
ok(inicial.regulacao === null, "regulacao começa null");

const depoisSet = await updatePerfilTdah({ diagnosticos: "TDAH combinado, laudo 2024" });
ok(depoisSet.diagnosticos === "TDAH combinado, laudo 2024", "updatePerfilTdah grava diagnosticos");
ok(depoisSet.gatilhos === null, "updatePerfilTdah parcial não mexe em gatilhos");

const depoisSegundoSet = await updatePerfilTdah({ gatilhos: "som de liquidificador, ambiente lotado" });
const releitura = await getPerfilTdah();
ok(releitura.diagnosticos === "TDAH combinado, laudo 2024", "getPerfilTdah mantém diagnosticos entre updates parciais");
ok(releitura.gatilhos === "som de liquidificador, ambiente lotado", "getPerfilTdah reflete o segundo update");
ok(depoisSegundoSet.gatilhos === "som de liquidificador, ambiente lotado", "updatePerfilTdah devolve o registro atualizado");

const depoisLimpar = await updatePerfilTdah({ diagnosticos: null });
ok(depoisLimpar.diagnosticos === null, "updatePerfilTdah com null explícito limpa o campo");
ok(depoisLimpar.gatilhos === "som de liquidificador, ambiente lotado", "limpar um campo não mexe nos outros");

// --- PerfilObservacao (append-only) ---

let lancouOrigemInvalida = false;
try {
  // Cast: deliberately invalid value to exercise the runtime defense
  // (assertValidPerfilObservacaoOrigem) even though the parameter is now typed.
  await registrarObservacao("texto qualquer", "origem-inventada" as PerfilObservacaoOrigem);
} catch {
  lancouOrigemInvalida = true;
}
ok(lancouOrigemInvalida, "registrarObservacao com origem inválida lança");

let lancouTextoVazio = false;
try {
  await registrarObservacao("   ", "manual");
} catch {
  lancouTextoVazio = true;
}
ok(lancouTextoVazio, "registrarObservacao com texto vazio/só espaço lança");

const obs1 = await registrarObservacao("  respondeu 'disfuncao' ao check-in  ", "check-in-manha");
ok(obs1.texto === "respondeu 'disfuncao' ao check-in", "registrarObservacao salva o texto já trimado");
ok(obs1.origem === "check-in-manha", "registrarObservacao salva a origem");

const obs2 = await registrarObservacao("feito: 3 de 5 tarefas", "check-in-noite");
const obs3 = await registrarObservacao("nota manual do usuário", "manual");

const todasObs = await listObservacoes();
ok(todasObs.length === 3, "listObservacoes sem filtro devolve as 3 observações");
ok(todasObs[0].id === obs3.id, "listObservacoes ordena da mais recente para a mais antiga");

const soManha = await listObservacoes({ origem: "check-in-manha" });
ok(soManha.length === 1 && soManha[0].id === obs1.id, "listObservacoes filtra por origem");

// Backdating to test the `desde` filter; same technique as scripts/test-job-digest.ts.
await prisma.perfilObservacao.update({ where: { id: obs1.id }, data: { createdAt: new Date("2026-01-01T00:00:00Z") } });
const recentes = await listObservacoes({ desde: new Date("2026-06-01T00:00:00Z") });
ok(
  recentes.length === 2 && !recentes.some((o) => o.id === obs1.id),
  "listObservacoes com `desde` exclui observação backdated"
);

report();
