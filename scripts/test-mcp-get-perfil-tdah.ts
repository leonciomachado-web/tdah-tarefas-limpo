import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-get-perfil-tdah-test.db");

const { handleGetPerfilTdah } = await import("../mcp-server/tools.ts");
const { updatePerfilTdah } = await import("../lib/perfilTdah.ts");

// Perfil ainda vazio: devolve os 3 campos como null, sem erro.
const vazio = await handleGetPerfilTdah();
ok(vazio.isError !== true, "perfil vazio não retorna erro");
const perfilVazio = JSON.parse(vazio.content[0].text as string);
ok(
  perfilVazio.diagnosticos === null && perfilVazio.gatilhos === null && perfilVazio.regulacao === null,
  "perfil vazio devolve os 3 campos null"
);

// Perfil preenchido: devolve exatamente o que foi gravado.
await updatePerfilTdah({
  diagnosticos: "diag de teste",
  gatilhos: "gatilho de teste",
  regulacao: "regulacao de teste",
});
const cheio = await handleGetPerfilTdah();
const perfilCheio = JSON.parse(cheio.content[0].text as string);
ok(
  perfilCheio.diagnosticos === "diag de teste" &&
    perfilCheio.gatilhos === "gatilho de teste" &&
    perfilCheio.regulacao === "regulacao de teste",
  "perfil preenchido devolve os 3 campos gravados"
);

report();
