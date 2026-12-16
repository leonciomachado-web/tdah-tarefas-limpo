import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { ok, report, resetTestDb } from "./test-helpers.ts";

// resetTestDb sets process.env.DATABASE_URL — the spawned server process
// below inherits it via `env: process.env`.
resetTestDb("./prisma/tarefas.mcp-e2e-test.db");

// TAREFAS_MCP_CMD (JSON: ["caminho.exe", "arg"]) troca o servidor testado, para o porte da F5.
const [command, ...args]: string[] = process.env.TAREFAS_MCP_CMD
  ? JSON.parse(process.env.TAREFAS_MCP_CMD)
  : [process.platform === "win32" ? "npx.cmd" : "npx", "tsx", "mcp-server/index.ts"];

const transport = new StdioClientTransport({
  command,
  args,
  env: process.env as Record<string, string>,
});

const client = new Client({ name: "test-client", version: "0.1.0" });
await client.connect(transport);

const tools = await client.listTools();
ok(tools.tools.some((t) => t.name === "create_task"), "servidor expõe create_task");
ok(tools.tools.some((t) => t.name === "list_tasks"), "servidor expõe list_tasks");
ok(tools.tools.some((t) => t.name === "complete_task"), "servidor expõe complete_task");
ok(tools.tools.some((t) => t.name === "update_task"), "servidor expõe update_task");
ok(!tools.tools.some((t) => t.name === "delete_task"), "servidor NÃO expõe delete_task (fora do MVP)");
ok(tools.tools.some((t) => t.name === "list_perfil_observacoes"), "servidor expõe list_perfil_observacoes");
ok(tools.tools.some((t) => t.name === "get_perfil_tdah"), "servidor expõe get_perfil_tdah");

const created = await client.callTool({
  name: "create_task",
  arguments: { title: "tarefa e2e", workspace: "pessoal" },
});
ok(created.isError !== true, "create_task via MCP não retorna erro");

const listed = await client.callTool({
  name: "list_tasks",
  arguments: { workspace: "pessoal" },
});
const parsed = JSON.parse((listed.content as Array<{ text: string }>)[0].text);
ok(Array.isArray(parsed.tarefas) && parsed.tarefas.length === 1 && parsed.total === 1, "list_tasks via MCP retorna a tarefa criada (dentro de { total, tarefas })");

// Regression: Claude Code's Stop hook substitutes "${stop_hook_active}"
// with a STRING ("true"/"false"), never a native boolean; z.boolean() alone
// rejected every real hook call with "Expected boolean, received string"
// (MCP error -32602), even with handleLogWork/unit tests (which call the
// function directly, bypassing the schema) 100% green.
const logWorkStringTrue = await client.callTool({
  name: "log_work",
  arguments: {
    sessionId: "s-hook-string",
    promptId: "p-string-true",
    cwd: "C:\\qualquer\\projeto",
    summary: "simula a substituição ${stop_hook_active} do hook Stop",
    stopHookActive: "true",
  },
});
ok(logWorkStringTrue.isError !== true, "log_work aceita stopHookActive como STRING 'true' (formato real do hook Stop)");

const logWorkStringFalse = await client.callTool({
  name: "log_work",
  arguments: {
    sessionId: "s-hook-string",
    promptId: "p-string-false",
    cwd: "C:\\qualquer\\projeto",
    summary: "outro turno simulando o hook",
    stopHookActive: "false",
  },
});
ok(logWorkStringFalse.isError !== true, "log_work aceita stopHookActive como STRING 'false' também");

// Phase C (reduced): create_task via the real MCP protocol creates
// parentId/dependsOnId, and the resulting case shows up in
// lib/casos.ts::listarCasos.
const criadaTarefa1 = await client.callTool({
  name: "create_task",
  arguments: { title: "radar tarefa 1", workspace: "pessoal" },
});
ok(criadaTarefa1.isError !== true, "create_task (tarefa 1, sem parentId) via MCP não retorna erro");
const tarefa1 = JSON.parse((criadaTarefa1.content as Array<{ text: string }>)[0].text);

const criadaTarefa2 = await client.callTool({
  name: "create_task",
  arguments: {
    title: "radar tarefa 2",
    workspace: "pessoal",
    parentId: tarefa1.id,
    dependsOnId: tarefa1.id,
  },
});
ok(criadaTarefa2.isError !== true, "create_task (tarefa 2, com parentId/dependsOnId) via MCP não retorna erro");

const { listarCasos } = await import("../lib/casos.ts");
const casos = await listarCasos();
ok(casos.length === 1, "listarCasos enxerga exatamente um caso após criar raiz + filho via MCP");
ok(casos[0]?.raizId === tarefa1.id, "listarCasos identifica a tarefa 1 como raiz do caso");
ok(casos[0]?.qtdTarefas === 2, "listarCasos conta as duas tarefas do caso");

// Regression: deadlineTime existe na coluna (Task model) e em lib/tasks.ts
// desde o início do projeto, e já é editável manualmente em TarefaDetalhe.tsx,
// mas as tools MCP create_task/update_task nunca declararam deadlineTime no
// schema Zod — Zod descarta silenciosamente qualquer campo não declarado, então
// toda tarefa criada/editada por uma sessão do Claude Code perdia a hora do
// prazo mesmo com o valor sendo enviado.
const criadaComHora = await client.callTool({
  name: "create_task",
  arguments: { title: "enviar relatório", workspace: "pessoal", deadline: "2026-09-30", deadlineTime: "18:00" },
});
ok(criadaComHora.isError !== true, "create_task com deadline/deadlineTime via MCP não retorna erro");
const tarefaComHora = JSON.parse((criadaComHora.content as Array<{ text: string }>)[0].text);
ok(tarefaComHora.deadline === "2026-09-30", "create_task via MCP grava deadline");
ok(tarefaComHora.deadlineTime === "18:00", "create_task via MCP grava deadlineTime (não é descartado pelo schema Zod)");

const atualizadaComHora = await client.callTool({
  name: "update_task",
  arguments: { id: tarefaComHora.id, deadlineTime: "09:30" },
});
ok(atualizadaComHora.isError !== true, "update_task com deadlineTime via MCP não retorna erro");
const tarefaAtualizadaComHora = JSON.parse((atualizadaComHora.content as Array<{ text: string }>)[0].text);
ok(tarefaAtualizadaComHora.deadlineTime === "09:30", "update_task via MCP atualiza deadlineTime");

const limpaHora = await client.callTool({
  name: "update_task",
  arguments: { id: tarefaComHora.id, deadlineTime: null },
});
ok(limpaHora.isError !== true, "update_task com deadlineTime:null via MCP não retorna erro");
const tarefaSemHora = JSON.parse((limpaHora.content as Array<{ text: string }>)[0].text);
ok(tarefaSemHora.deadlineTime === null, "update_task via MCP limpa deadlineTime com null explícito");

await client.close();

report();
