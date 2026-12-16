import { createTask, listTasks, completeTask, updateTask } from "../lib/tasks.ts";
import { CursorInvalidoError, LIMITE_PADRAO, limiteEfetivo, listarComTeto, paginar } from "../lib/paginacaoTarefas.ts";
import { logWork } from "../lib/worklog.ts";
import { createSuggestion, listSuggestions, proposeNewTask, proposeNewGoal } from "../lib/suggestions.ts";
import { listGoalsArvore } from "../lib/goals.ts";
import { getPerfilTdah, listObservacoes } from "../lib/perfilTdah.ts";
import { assertValidPerfilObservacaoOrigem, type PerfilObservacaoOrigem, type EmailDigestStatus } from "../lib/validation.ts";
import { proporEmailDigestItem, listEmailDigestItems } from "../lib/emailDigest.ts";

export interface McpToolResult {
  // O SDK do MCP tipa o callback de `server.tool` esperando um objeto
  // indexável (compatível com o retorno genérico de conteúdo da tool) — sem
  // esta assinatura de índice, `tsc --noEmit` reclama em todo `async (args) =>
  // handleX(args)` passado a `server.tool` em mcp-server/index.ts.
  [x: string]: unknown;
  content: Array<{ type: "text"; text: string }>;
  isError?: boolean;
}

function ok(data: unknown): McpToolResult {
  return { content: [{ type: "text", text: JSON.stringify(data) }] };
}

function fail(err: unknown): McpToolResult {
  const message = err instanceof Error ? err.message : String(err);
  return { content: [{ type: "text", text: message }], isError: true };
}

// A rotina revisar-goals (design Goal/Roadmap §3, decisao do usuário de
// 26/08/2026) e a UNICA excecao do sistema que cria Task direto, sem
// Suggestion — ela chama este MESMO tool create_task que qualquer sessao
// interativa usa. TAREFAS_ORIGEM_AUTO=1 (setado pelo .cmd da rotina antes
// de invocar claude.exe, herdado por este processo MCP filho) e o unico
// sinal que distingue essa chamada de uma criacao normal via "mcp";
// nenhum parametro de origem exposto na tool em si, pra nao abrir brecha
// de um agente interativo "fingir" origem auto so passando um campo.
export async function handleCreateTask(args: {
  title: string;
  workspace: string;
  description?: string;
  plannedFor?: string;
  plannedTime?: string;
  deadline?: string;
  deadlineTime?: string;
  sourcePath?: string;
  parentId?: string;
  dependsOnId?: string;
  estimateMin?: number;
  goalId?: string;
}): Promise<McpToolResult> {
  try {
    const origem = process.env.TAREFAS_ORIGEM_AUTO === "1" ? "auto" : "mcp";
    return ok(await createTask(args, origem));
  } catch (err) {
    return fail(err);
  }
}

// Teto de caracteres do texto devolvido por página (o MCP local não corta a descrição: não há ver_tarefa local).
const TETO_CARACTERES_LOCAL = 60000;

// list_tasks (local): PAGINADO, padrão só NÃO concluídas (salvo status explícito), ordem estável e cursor.
// Antes devolvia todas as tarefas de uma vez (passava de 1,3 milhão de caracteres). A resposta agora é um objeto
// { total, retornadas, truncado, aviso?, proximoCursor?, tarefas }, não mais uma lista solta.
// lib/tasks.ts::listTasks não mudou: os demais chamadores internos continuam recebendo tudo.
export async function handleListTasks(args: {
  workspace?: string;
  status?: string;
  dueBefore?: string;
  limite?: number;
  cursor?: string;
}): Promise<McpToolResult> {
  try {
    const todas = await listTasks({ workspace: args.workspace, status: args.status, dueBefore: args.dueBefore });
    const base = args.status ? todas : todas.filter((t) => t.status !== "done");
    const pagina = paginar(base, { limite: args.limite, cursor: args.cursor });
    return ok(
      listarComTeto(pagina.itens, base.length, "tarefas", limiteEfetivo(args.limite ?? LIMITE_PADRAO), TETO_CARACTERES_LOCAL, {
        cursores: pagina.cursores,
        restantes: pagina.restantes,
      }),
    );
  } catch (err) {
    if (err instanceof CursorInvalidoError) return fail(new Error("Cursor inválido. Peça a primeira página de novo, sem cursor."));
    return fail(err);
  }
}

export async function handleCompleteTask(args: { id: string }): Promise<McpToolResult> {
  try {
    return ok(await completeTask(args.id, "mcp"));
  } catch (err) {
    return fail(err);
  }
}

export async function handleUpdateTask(args: {
  id: string;
  title?: string;
  description?: string | null;
  workspace?: string;
  status?: string;
  plannedFor?: string | null;
  plannedTime?: string | null;
  deadline?: string | null;
  deadlineTime?: string | null;
  order?: number;
  sourcePath?: string | null;
  priority?: string | null;
  parentId?: string | null;
  dependsOnId?: string | null;
}): Promise<McpToolResult> {
  try {
    const { id, ...rest } = args;
    return ok(await updateTask(id, rest, "mcp"));
  } catch (err) {
    return fail(err);
  }
}

// Uma sessão do Claude Code = um processo mcp-server pela vida toda, então um
// flag em memória do módulo é suficiente para rastrear "houve edição desde o
// último log_work" — não precisa de tabela nova.
let sessaoSuja = false;

export async function handleMarkSessionDirty(_args: Record<string, never>): Promise<McpToolResult> {
  sessaoSuja = true;
  return { content: [{ type: "text", text: "ok" }] };
}

// IMPORTANTE: handleLogWork NUNCA deve retornar JSON. O hook Stop do Claude
// Code trata stdout que faz parse como JSON válido como uma possível
// "decisão" — retornar um objeto aqui injetaria decisões não intencionais em
// todo turno de toda sessão na máquina. Retornar sempre o texto literal "ok",
// em qualquer caminho (gravou, não gravou por sessão limpa, ou falhou).
export async function handleLogWork(args: {
  sessionId: string;
  promptId?: string;
  cwd: string;
  summary: string;
  stopHookActive?: boolean;
}): Promise<McpToolResult> {
  try {
    // logWork devolve null quando NÃO gravou (stopHookActive=true, ou
    // promptId duplicado) — nesses casos o turno que sujou a sessão ainda
    // não foi logado, então a flag TEM que continuar true para a próxima
    // tentativa. Limpá-la incondicionalmente aqui perdia o turno para sempre.
    if (sessaoSuja && (await logWork(args))) sessaoSuja = false;
    return { content: [{ type: "text", text: "ok" }] };
  } catch {
    // falha do hook é suave por design — nunca propagar erro que trave o loop do Claude Code
    return { content: [{ type: "text", text: "ok" }] };
  }
}

// ---------------------------------------------------------------------------
// Fase 2 — Task 15: tools propose_* e list_suggestions.
//
// SEGURANÇA: nenhum handler abaixo escreve em Task. Todos são wrappers finos
// em torno de createSuggestion/listSuggestions (lib/suggestions.ts) — a
// sugestão fica pendente até uma decisão humana explícita (accept/reject,
// Task 16), nunca aplicada automaticamente aqui.
// ---------------------------------------------------------------------------

export async function handleProposePlannedFor(args: {
  taskId: string;
  plannedFor: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({
        taskId: args.taskId,
        kind: "plannedFor",
        value: args.plannedFor,
        rationale: args.rationale,
      })
    );
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeDeadline(args: {
  taskId: string;
  deadline: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({
        taskId: args.taskId,
        kind: "deadline",
        value: args.deadline,
        rationale: args.rationale,
      })
    );
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeDependency(args: {
  taskId: string;
  dependsOnId: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({
        taskId: args.taskId,
        kind: "dependsOn",
        value: args.dependsOnId,
        rationale: args.rationale,
      })
    );
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeParent(args: {
  taskId: string;
  parentId: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({
        taskId: args.taskId,
        kind: "parent",
        value: args.parentId,
        rationale: args.rationale,
      })
    );
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeBreakdown(args: {
  taskId: string;
  titles: string[];
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({
        taskId: args.taskId,
        kind: "breakdown",
        value: JSON.stringify(args.titles),
        rationale: args.rationale,
      })
    );
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposePlan(args: {
  items: Array<{ taskId?: string; kind: string; value: string; rationale: string }>;
}): Promise<McpToolResult> {
  try {
    const batchId = crypto.randomUUID();
    const criadas = [];
    for (const item of args.items) {
      criadas.push(await createSuggestion({ ...item, batchId }));
    }
    return ok(criadas);
  } catch (err) {
    return fail(err);
  }
}

export async function handleListSuggestions(args: {
  taskId?: string;
  status?: string;
}): Promise<McpToolResult> {
  try {
    return ok(await listSuggestions(args));
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeNewTask(args: {
  title: string;
  workspace: string;
  description?: string;
  plannedFor?: string;
  deadline?: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(await proposeNewTask(args));
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeEmailDigestItem(args: {
  account: string;
  messageId: string;
  remetente: string;
  assunto: string;
  recebidoEm: string;
  classificacao: string;
  resumo: string;
  rascunhoId?: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await proporEmailDigestItem({
        ...args,
        recebidoEm: new Date(args.recebidoEm),
      })
    );
  } catch (err) {
    return fail(err);
  }
}

// ---------------------------------------------------------------------------
// Goal/Roadmap/Blueprint — mesma garantia de seguranca do bloco acima: nenhum
// handler aqui cria Goal nem vincula Task a Goal diretamente. list_goals e
// so leitura; propose_new_goal e propose_link_goal so criam Suggestion
// pendente (aceite explicito via acceptSuggestion, lib/suggestions.ts).
// ---------------------------------------------------------------------------

export async function handleListGoals(_args: Record<string, never>): Promise<McpToolResult> {
  try {
    return ok(await listGoalsArvore());
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeNewGoal(args: {
  title: string;
  description?: string;
  parentGoalId?: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(await proposeNewGoal(args));
  } catch (err) {
    return fail(err);
  }
}

export async function handleProposeLinkGoal(args: {
  taskId: string;
  goalId: string;
  rationale: string;
}): Promise<McpToolResult> {
  try {
    return ok(
      await createSuggestion({ taskId: args.taskId, kind: "linkGoal", value: args.goalId, rationale: args.rationale })
    );
  } catch (err) {
    return fail(err);
  }
}

// Só leitura: wrapper fino em torno de listEmailDigestItems (lib/emailDigest.ts).
// Usado pela rotina externa digestao-email (mailbox MCP) para descobrir, ANTES de
// buscar e-mail, quais [account, messageId] já foram registrados em execuções
// anteriores (pendente ou revisado) — evita reprocessar/re-rascunhar a mesma
// mensagem toda vez que a rotina roda (achado da revisão final do plano: sem
// filtro de data e sem marcar como lida, o mesmo e-mail não-lido reaparecia em
// toda execução e create_draft criava um rascunho novo cada dia).
export async function handleListEmailDigestItems(args: {
  status?: EmailDigestStatus;
  recebidoDesde?: string;
  somenteIds?: boolean;
}): Promise<McpToolResult> {
  try {
    const filter: { status?: EmailDigestStatus; recebidoDesde?: Date; somenteIds?: boolean } = {};
    if (args.status) filter.status = args.status;
    if (args.recebidoDesde) filter.recebidoDesde = new Date(`${args.recebidoDesde}T00:00:00Z`);
    if (args.somenteIds) filter.somenteIds = true;
    return ok(await listEmailDigestItems(filter));
  } catch (err) {
    return fail(err);
  }
}

// ---------------------------------------------------------------------------
// Task 4 (plano 3, "check-in de manhã") — tool list_perfil_observacoes.
//
// Só leitura: wrapper fino em torno de listObservacoes (lib/perfilTdah.ts).
// Expõe o histórico do Perfil TDAH pra uma rotina de IA checar (ex.: o modo
// registrado no check-in de manhã do dia) antes de decidir se age.
// ---------------------------------------------------------------------------

export async function handleListPerfilObservacoes(args: {
  origem?: string;
  desde?: string;
}): Promise<McpToolResult> {
  try {
    const filtro: { origem?: PerfilObservacaoOrigem; desde?: Date } = {};
    if (args.origem) filtro.origem = assertValidPerfilObservacaoOrigem(args.origem);
    if (args.desde) filtro.desde = new Date(`${args.desde}T00:00:00`);
    return ok(await listObservacoes(filtro));
  } catch (err) {
    return fail(err);
  }
}

// ---------------------------------------------------------------------------
// Tool get_perfil_tdah.
//
// Só leitura: wrapper fino em torno de getPerfilTdah (lib/perfilTdah.ts).
// Entrega os três campos curados do Perfil (diagnosticos, gatilhos, regulacao)
// pra uma rotina de IA ler ANTES de propor passos, igual ao "manual pessoal
// colado nas instruções da IA". Conteúdo sensível: vale só dentro do app e
// do MCP local; nunca copiar pra notificação ntfy (regra de privacidade do
// design do Perfil TDAH, §4.1 e §4.2).
// ---------------------------------------------------------------------------

export async function handleGetPerfilTdah(): Promise<McpToolResult> {
  try {
    return ok(await getPerfilTdah());
  } catch (err) {
    return fail(err);
  }
}
