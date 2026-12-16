import { ok, report, resetTestDb } from "./test-helpers.ts";
import { limparLinha, limparTexto, validarSourcePath } from "../lib/sanitizar.ts";

console.log("limparLinha / limparTexto");
ok(limparLinha("a\u0000b\u001b[31mc\r\nd\te") === "a b [31mc d e", "controles e quebras viram espaço");
ok(limparLinha("  oi\u202eevil\u200b  fim ") === "oi evil fim", "bidi e zero-width viram espaço; trim");
ok(limparLinha("a\nb\r\nc") === "a b c", "quebras de linha viram espaço");
ok(limparTexto("a\r\nb\u0000c\u202e\td") === "a\nbc\td", "texto: mantém \\n e \\t, tira controle e bidi");
ok(limparTexto("<script>x</script> \"; rm -rf") === "<script>x</script> \"; rm -rf", "não tenta escapar HTML nem shell (React escapa)");

console.log("validarSourcePath");
const bom = ["E:\\work\\produtos\\tarefas", "E:\\work\\financas\\casos\\x y", "E:\\work\\a&b\\100%", "E:\\work\\versões"];
for (const p of bom) {
  let r = "";
  try { r = validarSourcePath(p); } catch { r = "ERRO"; }
  ok(r === p, `aceita ${p}`);
}
const ruim = [
  "E:\\work\\x\u0000", "E:\\work\\x\n", "E:\\work\\\"x\"", "E:\\work\\x|calc", "E:\\work\\x;calc", "E:\\work\\`x`",
  "E:\\work\\$(x)", "E:\\work\\a.txt:stream", "http://evil", "\\\\srv\\share", "\\\\?\\C:\\x", "E:\\work\\\u202eevil",
  "E:\\" + "a".repeat(600), "E:\\work\\*",
];
for (const p of ruim) {
  let r = "ACEITO";
  try { validarSourcePath(p); } catch { r = "ERRO"; }
  ok(r === "ERRO", `rejeita ${JSON.stringify(p).slice(0, 40)}`);
}

console.log("integração: createTask, updateTask, logWork, createSuggestion, MCP");
resetTestDb("./prisma/test-sanitizar.db");
const { createTask, updateTask } = await import("../lib/tasks.ts");
const { logWork } = await import("../lib/worklog.ts");
const { createSuggestion } = await import("../lib/suggestions.ts");
const { handleCreateTask, handleLogWork, handleMarkSessionDirty } = await import("../mcp-server/tools.ts");

const t = await createTask(
  { title: "  Pagar\u0000 boleto\u202e\nurgente ", workspace: "pessoal", description: "linha1\r\nlinha2\u001b[0m", sourcePath: "E:\\work\\produtos\\tarefas" },
  "mcp",
);
ok(t.title === "Pagar boleto urgente", `título limpo (${JSON.stringify(t.title)})`);
ok(t.description === "linha1\nlinha2[0m", `descrição limpa (${JSON.stringify(t.description)})`);
let erro = "";
try { await createTask({ title: "x", workspace: "pessoal", sourcePath: "E:\\work\\x\"&calc" }); } catch (e) { erro = (e as Error).message; }
ok(/sourcePath/.test(erro), "createTask rejeita sourcePath perigoso");
erro = "";
try { await updateTask(t.id, { sourcePath: "\\\\srv\\share" }, "mcp"); } catch (e) { erro = (e as Error).message; }
ok(/UNC/.test(erro), "updateTask rejeita UNC");
const u = await updateTask(t.id, { title: "Novo\u0007 título", description: null, sourcePath: null }, "mcp");
ok(u.title === "Novo título" && u.description === null && u.sourcePath === null, "updateTask limpa título e aceita null");
erro = "";
try { await updateTask(t.id, { title: "\u0000\u200b " }, "mcp"); } catch (e) { erro = (e as Error).message; }
ok(/vazio/.test(erro), "título só de controles vira vazio e é rejeitado");

const r = await handleCreateTask({ title: "via mcp\u0000", workspace: "pessoal", sourcePath: "E:\\work\\x|y" });
ok(r.isError === true, "MCP create_task devolve erro para sourcePath perigoso");

const w = await logWork({ sessionId: "s1", cwd: "E:\\work\\x\u0000", summary: "fim\u001b]0;título\u0007 ok\u202e" });
ok(w !== null && w.summary === "fim]0;título ok" && !w.cwd.includes("\u0000"), `log_work limpo (${JSON.stringify(w?.summary)})`);
await handleMarkSessionDirty({} as Record<string, never>);
const lw = await handleLogWork({ sessionId: "s2", cwd: "E:\\work", summary: "ok" });
ok(lw.content[0].text === "ok", "handleLogWork segue devolvendo 'ok' literal");

const s = await createSuggestion({ taskId: t.id, kind: "plannedFor", value: "2026-12-01\u0000", rationale: "porque\u202e sim\r\n" });
ok(s.value === "2026-12-01" && s.rationale === "porque sim", `suggestion limpa (${JSON.stringify(s.rationale)})`);

report();
