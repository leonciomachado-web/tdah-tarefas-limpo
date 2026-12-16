import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-perfil-observacoes-test.db");

const { handleListPerfilObservacoes } = await import("../mcp-server/tools.ts");
const { registrarObservacao } = await import("../lib/perfilTdah.ts");

await registrarObservacao("modo normal", "check-in-manha");
await registrarObservacao("2 tarefa(s) pendente(s) reprioritizada(s) para amanhã", "check-in-noite");
await registrarObservacao("nota manual", "manual");

const semFiltro = await handleListPerfilObservacoes({});
const listaSemFiltro = JSON.parse(semFiltro.content[0].text as string);
ok(listaSemFiltro.length === 3, "sem filtro, retorna as 3 observações");

const comOrigem = await handleListPerfilObservacoes({ origem: "check-in-manha" });
const listaComOrigem = JSON.parse(comOrigem.content[0].text as string);
ok(
  listaComOrigem.length === 1 && listaComOrigem[0].texto === "modo normal",
  "filtro por origem retorna só a observação certa"
);

const origemInvalida = await handleListPerfilObservacoes({ origem: "origem-inventada" });
ok(origemInvalida.isError === true, "origem inválida retorna erro, nunca lista vazia silenciosa");

report();
