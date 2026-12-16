import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.mcp-fase2-test.db");

const { handleMarkSessionDirty, handleLogWork } = await import("../mcp-server/tools.ts");

const semSujeira = await handleLogWork({ sessionId: "s1", promptId: "p1", cwd: "C:\\qualquer\\projeto", summary: "turno de leitura" });
ok(semSujeira.content[0].text === "ok", "handleLogWork sempre retorna texto 'ok', nunca JSON");
// without calling mark_session_dirty first, the turn should NOT have been recorded; checked indirectly:
// (the full "did it record or not" check lives in test-worklog.ts; the focus here is the dirty->log integration)

await handleMarkSessionDirty({});
const comSujeira = await handleLogWork({ sessionId: "s1", promptId: "p2", cwd: "C:\\qualquer\\projeto", summary: "editei um arquivo" });
ok(comSujeira.content[0].text === "ok", "handleLogWork após mark_session_dirty também retorna 'ok'");

const semSujeiraDeNovo = await handleLogWork({ sessionId: "s1", promptId: "p3", cwd: "C:\\qualquer\\projeto", summary: "outro turno de leitura" });
ok(semSujeiraDeNovo.content[0].text === "ok", "flag reseta depois do log — próximo turno limpo não deveria gravar");

// Fix 2 (whole-branch review, IMPORTANT): logWork returns null when
// stopHookActive=true (or a duplicate promptId) without recording anything;
// the dirty-session flag must NOT be cleared in that case, or the turn that
// actually did the work never gets logged (silently lost).
await handleMarkSessionDirty({});
const comSujeiraMasStopActive = await handleLogWork({
  sessionId: "s1",
  promptId: "p4",
  cwd: "C:\\qualquer\\projeto",
  summary: "tentativa durante stopHookActive",
  stopHookActive: true,
});
ok(comSujeiraMasStopActive.content[0].text === "ok", "handleLogWork com stopHookActive=true também retorna 'ok'");

const { listWorkLogsBySession } = await import("../lib/worklog.ts");
const porSessaoAntes = await listWorkLogsBySession();
const turnosS1Antes = porSessaoAntes.find((s) => s.sessionId === "s1")?.turnos.length ?? 0;
ok(turnosS1Antes === 1, "nada foi gravado enquanto stopHookActive=true (ainda só o turno p2 de antes)");

// the next real attempt (without stopHookActive) should record, since the
// flag stayed true after the failed attempt above.
const tentativaReal = await handleLogWork({ sessionId: "s1", promptId: "p5", cwd: "C:\\qualquer\\projeto", summary: "turno real que fez o trabalho" });
ok(tentativaReal.content[0].text === "ok", "tentativa real após stopHookActive também retorna 'ok'");
const porSessaoDepois = await listWorkLogsBySession();
const turnosS1Depois = porSessaoDepois.find((s) => s.sessionId === "s1")?.turnos.length ?? 0;
ok(turnosS1Depois === 2, "flag continuou suja após o no-op de stopHookActive, então o turno real foi gravado (não perdido)");

const { handleProposeDeadline, handleListSuggestions } = await import("../mcp-server/tools.ts");
const { createTask } = await import("../lib/tasks.ts");

const t = await createTask({ title: "recorrer da decisão", workspace: "financas" });

const proposta = await handleProposeDeadline({ taskId: t.id, deadline: "2026-08-04", rationale: "prazo recursal" });
ok(!proposta.isError, "propose_deadline não retorna erro");

const lista = await handleListSuggestions({ taskId: t.id });
const parsed = JSON.parse(lista.content[0].text);
ok(parsed.length === 1 && parsed[0].status === "pending", "list_suggestions mostra a sugestão pendente");

// check that the Task was NOT changed:
const { listTasks } = await import("../lib/tasks.ts");
const [tarefaRelida] = await listTasks({ workspace: "financas" });
ok(tarefaRelida.deadline === null, "propose_deadline NUNCA escreve em Task.deadline diretamente");

const { handleProposeNewTask } = await import("../mcp-server/tools.ts");

const propostaNova = await handleProposeNewTask({
  title: "Responder e-mail do cliente",
  workspace: "financas",
  rationale: "e-mail pedindo retorno até sexta",
});
ok(!propostaNova.isError, "propose_new_task com args válidos não retorna erro");
const parsedNova = JSON.parse(propostaNova.content[0].text);
ok(parsedNova.kind === "newTask", "propose_new_task cria Suggestion com kind newTask");
ok(JSON.parse(parsedNova.value).title === "Responder e-mail do cliente", "propose_new_task grava o title esperado em value");

const propostaWorkspaceInvalido = await handleProposeNewTask({
  title: "tarefa qualquer",
  workspace: "workspace-que-nao-existe",
  rationale: "teste",
});
ok(propostaWorkspaceInvalido.isError === true, "propose_new_task com workspace inválido retorna isError:true");

// M-4 (dedup DUE_DATE_SHAPE/DUE_DATE_SHAPE_NULLABLE in mcp-server/index.ts):
// update_task needs to accept plannedFor/deadline null to clear the field;
// no MCP script exercised this path before this task.
const { handleUpdateTask } = await import("../mcp-server/tools.ts");

const tarefaComDatas = await createTask({
  title: "tarefa com datas pra limpar",
  workspace: "pessoal",
  plannedFor: "2026-08-10",
  deadline: "2026-08-15",
});

const respostaLimpeza = await handleUpdateTask({
  id: tarefaComDatas.id,
  plannedFor: null,
  deadline: null,
});
ok(!respostaLimpeza.isError, "update_task com plannedFor/deadline null não retorna erro");
const tarefaLimpa = JSON.parse(respostaLimpeza.content[0].text);
ok(tarefaLimpa.plannedFor === null, "update_task com plannedFor:null limpa o campo");
ok(tarefaLimpa.deadline === null, "update_task com deadline:null limpa o campo");

report();
