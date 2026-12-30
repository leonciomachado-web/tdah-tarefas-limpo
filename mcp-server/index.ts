#!/usr/bin/env node
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";
import {
  handleCreateTask,
  handleListTasks,
  handleCompleteTask,
  handleUpdateTask,
  handleMarkSessionDirty,
  handleLogWork,
  handleProposePlannedFor,
  handleProposeDeadline,
  handleProposeDependency,
  handleProposeParent,
  handleProposeBreakdown,
  handleProposePlan,
  handleListSuggestions,
  handleProposeNewTask,
  handleListPerfilObservacoes,
  handleGetPerfilTdah,
  handleProposeEmailDigestItem,
  handleListEmailDigestItems,
  handleListGoals,
  handleProposeNewGoal,
  handleProposeLinkGoal,
} from "./tools.ts";
import {
  WORKSPACES,
  STATUSES,
  PRIORITIES,
  SUGGESTION_KINDS,
  SUGGESTION_STATUSES,
  PERFIL_OBSERVACAO_ORIGENS,
  EMAIL_DIGEST_CONTAS,
  EMAIL_DIGEST_CLASSIFICACOES,
  EMAIL_DIGEST_STATUSES,
} from "../lib/validation.ts";

const server = new McpServer({ name: "tarefas", version: "0.1.0" });

const DUE_DATE_BASE = z.string().regex(/^\d{4}-\d{2}-\d{2}$/, "use o formato YYYY-MM-DD");
const DUE_DATE_SHAPE = DUE_DATE_BASE.optional();
// Variante nullable+optional pra update_task: lá null é um valor válido
// (limpa o campo), diferente de create_task/propose_new_task, onde o campo
// só existe ou não existe.
const DUE_DATE_SHAPE_NULLABLE = DUE_DATE_BASE.nullable().optional();

const TIME_BASE = z.string().regex(/^\d{2}:\d{2}$/, "use o formato HH:MM");
const TIME_SHAPE = TIME_BASE.optional();
const TIME_SHAPE_NULLABLE = TIME_BASE.nullable().optional();

// Mesmas variáveis e mesmos padrões do MCP em Rust (`rust/tarefas-mcp/src/contrato.rs`).
const NOME = process.env.TAREFAS_NOME_USUARIO || "the user";
const AREAS = process.env.TAREFAS_CONTRATO_AREAS ?? " (financas/atelier/musica/produtos/comercial)";
const PASTAS = process.env.TAREFAS_CONTRATO_PASTAS ?? "um caso em financas/casos/, um projeto em produtos/, etc.";

server.tool(
  "create_task",
  "Cria uma tarefa pessoal. Infira `workspace` pelo diretório da sessão atual usando o " +
    `roteamento do CLAUDE.md raiz${AREAS}; se a sessão ` +
    "não estiver em nenhum workspace conhecido, pergunte antes de criar — nunca assuma " +
    "`pessoal` como default silencioso. Preencha `sourcePath` com o caminho absoluto " +
    "completo sempre que a tarefa estiver ligada a uma pasta real (" +
    `${PASTAS}) — isso liga o ícone de pasta e o ` +
    "botão 'retomar no Claude Code' no card; nunca deixe um caminho relativo ou parcial. " +
    "Use `parentId` para criar esta tarefa já como filha de outra na árvore de decomposição, " +
    "`dependsOnId` para já nascer dependente de outra tarefa, e `estimateMin` para estimar a " +
    "duração em minutos — útil para criar um caso completo (raiz + descendentes amarrados) " +
    "num só passo. Use `goalId` para vincular esta tarefa a um Goal existente (list_goals primeiro) " +
    "APENAS quando isso for pedido explícito do " + `${NOME} na conversa ou parte de uma decomposição de ` +
    "um Goal já aceito por ele (mesma norma de parentId/dependsOnId acima) — se a ideia de vincular " +
    "uma tarefa JÁ EXISTENTE a um Goal for iniciativa sua, sem pedido explícito, use " +
    "propose_link_goal em vez de goalId aqui, que exige aceite humano antes de aplicar.",
  {
    title: z.string().min(1),
    workspace: z.enum(WORKSPACES),
    description: z.string().optional(),
    plannedFor: DUE_DATE_SHAPE,
    plannedTime: TIME_SHAPE,
    deadline: DUE_DATE_SHAPE,
    deadlineTime: TIME_SHAPE,
    sourcePath: z.string().optional(),
    parentId: z.string().min(1).optional(),
    dependsOnId: z.string().min(1).optional(),
    estimateMin: z.number().int().positive().optional(),
    goalId: z.string().min(1).optional(),
  },
  async (args) => handleCreateTask(args)
);

server.tool(
  "list_tasks",
  "Lista tarefas em PÁGINAS, com filtros opcionais de workspace, status e data-limite (dueBefore, sobre a data planejada). " +
    "Sem `status`, devolve só tarefas NÃO concluídas; para concluídas peça status=done. " +
    "Resposta: { total, retornadas, truncado, aviso?, proximoCursor?, tarefas }. Até `limite` tarefas por página " +
    "(padrão 50, máximo 200) e no máximo 60.000 caracteres. Se `truncado` vier true, peça a próxima página repetindo " +
    "os mesmos filtros com `cursor` = `proximoCursor`.",
  {
    workspace: z.enum(WORKSPACES).optional(),
    status: z.enum(STATUSES).optional(),
    dueBefore: DUE_DATE_SHAPE,
    limite: z.number().int().min(1).max(200).optional(),
    cursor: z.string().min(1).max(400).optional(),
  },
  async (args) => handleListTasks(args)
);

server.tool(
  "complete_task",
  "Marca uma tarefa como concluída pelo id.",
  { id: z.string().min(1) },
  async (args) => handleCompleteTask(args)
);

server.tool(
  "update_task",
  "Atualiza campos parciais de uma tarefa existente pelo id. Use para edição " +
    `pedida explicitamente pelo ${NOME} na conversa (ex.: "muda o prazo pra sexta", ` +
    "\"marca prioridade alta\", \"isso depende daquela outra\"). Para sugerir " +
    "plannedFor, deadline, parentId ou dependsOnId por iniciativa própria da IA " +
    "(sem pedido explícito), use propose_planned_for/propose_deadline/propose_parent/" +
    "propose_dependency — essas exigem aceite humano antes de aplicar.",
  {
    id: z.string().min(1),
    title: z.string().min(1).optional(),
    description: z.string().nullable().optional(),
    workspace: z.enum(WORKSPACES).optional(),
    status: z.enum(STATUSES).optional(),
    plannedFor: DUE_DATE_SHAPE_NULLABLE,
    plannedTime: TIME_SHAPE_NULLABLE,
    deadline: DUE_DATE_SHAPE_NULLABLE,
    deadlineTime: TIME_SHAPE_NULLABLE,
    order: z.number().int().optional(),
    sourcePath: z.string().nullable().optional(),
    priority: z.enum(PRIORITIES).nullable().optional(),
    parentId: z.string().nullable().optional(),
    dependsOnId: z.string().nullable().optional(),
  },
  async (args) => handleUpdateTask(args)
);

// Norma de uso (não estrutural — a tool não tem como saber sozinha se um
// valor já foi rejeitado sem essa consulta prévia): toda tool propose_*
// inclui esta instrução na descrição, mesmo padrão de norma-via-descrição
// já usado em create_task (Fase 1) para inferência de workspace.
const NAO_REPROPOR =
  "Antes de propor, chame list_suggestions com status='rejected' para este taskId e não " +
  "repita um valor já rejeitado para o mesmo kind.";

server.tool(
  "propose_planned_for",
  "Propõe uma data para trabalhar a tarefa (plannedFor). NUNCA escreve na tarefa diretamente — " +
    "cria uma sugestão pendente que só é aplicada quando um humano aceita (ver Task 16/UI). " +
    NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    plannedFor: z
      .string()
      .regex(/^\d{4}-\d{2}-\d{2}$/, "use o formato YYYY-MM-DD"),
    rationale: z.string().min(1),
  },
  async (args) => handleProposePlannedFor(args)
);

server.tool(
  "propose_deadline",
  "Propõe um prazo-limite para a tarefa (deadline). NUNCA escreve na tarefa diretamente — " +
    "cria uma sugestão pendente que só é aplicada quando um humano aceita (ver Task 16/UI). " +
    NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    deadline: z
      .string()
      .regex(/^\d{4}-\d{2}-\d{2}$/, "use o formato YYYY-MM-DD"),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeDeadline(args)
);

server.tool(
  "propose_dependency",
  "Propõe que a tarefa dependa de outra (dependsOnId) — ou seja, que só possa avançar depois " +
    "que a outra for concluída. NUNCA escreve na tarefa diretamente — cria uma sugestão pendente " +
    "que só é aplicada quando um humano aceita (ver Task 16/UI). " + NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    dependsOnId: z.string().min(1),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeDependency(args)
);

server.tool(
  "propose_parent",
  "Propõe uma tarefa-pai (parentId) para esta tarefa na árvore de decomposição. NUNCA escreve " +
    "na tarefa diretamente — cria uma sugestão pendente que só é aplicada quando um humano " +
    "aceita (ver Task 16/UI). " + NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    parentId: z.string().min(1),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeParent(args)
);

server.tool(
  "propose_breakdown",
  "Propõe quebrar a tarefa em subtarefas, uma lista de títulos. NUNCA cria tarefas nem escreve " +
    "na tarefa diretamente — cria uma única sugestão pendente (kind=breakdown, value = JSON dos " +
    "títulos) que só é aplicada quando um humano aceita (ver Task 16/UI). " + NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    titles: z.array(z.string().min(1)).min(1),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeBreakdown(args)
);

server.tool(
  "propose_plan",
  "Propõe um lote de sugestões relacionadas (várias tarefas e/ou vários kinds de uma vez), " +
    "agrupadas sob um mesmo batchId para revisão conjunta. NUNCA escreve em Task diretamente — " +
    "cada item do lote vira uma sugestão pendente própria, aplicada individualmente só quando " +
    "um humano aceita (ver Task 16/UI). " + NAO_REPROPOR,
  {
    items: z
      .array(
        z.object({
          taskId: z.string().min(1).optional(),
          kind: z.enum(SUGGESTION_KINDS),
          value: z.string().min(1),
          rationale: z.string().min(1),
        })
      )
      .min(1),
  },
  async (args) => handleProposePlan(args)
);

server.tool(
  "list_suggestions",
  "Lista sugestões (propostas de plannedFor/deadline/dependsOn/parent/breakdown/etc.), com " +
    "filtros opcionais de taskId e status. Só leitura — não decide nem altera nada. Use com " +
    "status='rejected' antes de qualquer propose_* para não repropor um valor já recusado.",
  {
    taskId: z.string().min(1).optional(),
    status: z.enum(SUGGESTION_STATUSES).optional(),
  },
  async (args) => handleListSuggestions(args)
);

server.tool(
  "propose_new_task",
  "Propõe uma tarefa NOVA (que ainda não existe no app) a partir de algo encontrado fora do app " +
    "(e-mail, calendário, conversa). NUNCA chama create_task diretamente — cria uma sugestão pendente " +
    "(kind=newTask) que só vira Task de verdade quando um humano aceita. Antes de propor, chame " +
    "list_tasks e list_suggestions (status='pending' e 'rejected') para não duplicar algo já " +
    "rastreado ou já recusado. Se não tiver confiança sobre o workspace certo, use 'pessoal' e " +
    "explique a incerteza em rationale — errar o workspace aqui só custa uma rejeição, não polui dado real.",
  {
    title: z.string().min(1),
    workspace: z.enum(WORKSPACES),
    description: z.string().optional(),
    plannedFor: DUE_DATE_SHAPE,
    deadline: DUE_DATE_SHAPE,
    rationale: z.string().min(1),
  },
  async (args) => handleProposeNewTask(args)
);

server.tool(
  "list_goals",
  "Lista a arvore de Goals (objetivos de longo prazo, cross-workspace) com progresso calculado " +
    "(tasks concluidas / total, somado recursivamente dos subGoals). Só leitura.",
  {},
  async () => handleListGoals({})
);

server.tool(
  "propose_new_goal",
  "Propoe um Goal NOVO (objetivo de longo prazo, cross-workspace). NUNCA cria o Goal diretamente " +
    "- cria uma sugestao pendente (kind=newGoal) que so vira Goal de verdade quando um humano aceita. " +
    "Use parentGoalId para propor como subGoal de um Goal ja existente (list_goals primeiro).",
  {
    title: z.string().min(1),
    description: z.string().optional(),
    parentGoalId: z.string().min(1).optional(),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeNewGoal(args)
);

server.tool(
  "propose_link_goal",
  "Propoe vincular uma Task existente a um Goal. NUNCA escreve na Task diretamente - cria uma " +
    "sugestao pendente (kind=linkGoal) que so e aplicada quando um humano aceita. " + NAO_REPROPOR,
  {
    taskId: z.string().min(1),
    goalId: z.string().min(1),
    rationale: z.string().min(1),
  },
  async (args) => handleProposeLinkGoal(args)
);

server.tool(
  "mark_session_dirty",
  "Uso interno — chamada automaticamente por um hook PostToolUse após Write/Edit. Não chamar manualmente.",
  {},
  async () => handleMarkSessionDirty({})
);

server.tool(
  "log_work",
  "Uso interno — chamada automaticamente pelo hook Stop ao fim de cada turno. Não chamar manualmente.",
  {
    sessionId: z.string(),
    promptId: z.string().optional(),
    cwd: z.string(),
    summary: z.string(),
    // A substituição de "${stop_hook_active}" pelo hook Stop produz uma
    // STRING ("true"/"false"), não um boolean nativo — z.boolean() sozinho
    // rejeitava toda chamada real do hook (só passava em teste manual com
    // boolean literal). Aceita os dois formatos e normaliza para boolean.
    stopHookActive: z
      .union([z.boolean(), z.string()])
      .optional()
      .transform((v) => v === true || v === "true"),
  },
  async (args) => handleLogWork(args)
);

server.tool(
  "list_perfil_observacoes",
  "Lista o histórico do Perfil TDAH (observações auto-alimentadas pelos check-ins e outras " +
    "automações), com filtros opcionais de origem e data. Só leitura. Use pra checar o modo do " +
    "check-in de manhã do dia (origem='check-in-manha') antes de decidir se age em modo disfunção.",
  {
    origem: z.enum(PERFIL_OBSERVACAO_ORIGENS).optional(),
    desde: DUE_DATE_SHAPE,
  },
  async (args) => handleListPerfilObservacoes(args)
);

server.tool(
  "get_perfil_tdah",
  "Devolve os três campos curados do Perfil TDAH: diagnosticos, gatilhos e regulacao (texto livre, " +
    "ou null se ainda vazio). Só leitura. Use ANTES de propor passos, quebras de tarefa ou " +
    "reprioridades (check-in de manhã em modo disfunção, despejo de voz), pra respeitar o que trava " +
    "e o que ajuda na regulação. Conteúdo sensível: nunca copie estes campos pro corpo de " +
    "notificação ntfy nem pra fora do app.",
  {},
  async () => handleGetPerfilTdah()
);

server.tool(
  "propose_email_digest_item",
  "Registra um item do digest diário de e-mail (rotina externa digestao-email, mailbox MCP) para " +
    "revisão humana na tela /email do app. Faz upsert por [account, messageId]: se o item já existir " +
    "(pendente ou já revisado), NÃO sobrescreve nada, só devolve a linha existente, evitando duplicar " +
    "o mesmo e-mail em execuções sucessivas e ressuscitar um item já revisado. Nunca aplica nada no " +
    "e-mail além de um rascunho (create_draft do mailbox MCP) já criado ANTES desta chamada, passe o " +
    "id do rascunho em rascunhoId quando houver.",
  {
    account: z.enum(EMAIL_DIGEST_CONTAS),
    messageId: z.string().min(1),
    remetente: z.string().min(1),
    assunto: z.string().min(1),
    recebidoEm: z.string(),
    classificacao: z.enum(EMAIL_DIGEST_CLASSIFICACOES),
    resumo: z.string().min(1),
    rascunhoId: z.string().optional(),
  },
  async (args) => handleProposeEmailDigestItem(args)
);

server.tool(
  "list_email_digest_items",
  "Lista os itens já registrados do digest de e-mail, com filtro opcional de status " +
    "('pendente' ou 'revisado'). Só leitura — não decide nem altera nada. Use ANTES de buscar " +
    "e-mail na rotina externa digestao-email para descobrir quais [account, messageId] já foram " +
    "processados em execuções anteriores (pendente OU revisado) e pular essas mensagens " +
    "inteiramente: sem esse filtro prévio, o mesmo e-mail não-lido reaparece em toda execução " +
    "(a busca não tem limite de data e não marca a mensagem como lida) e um rascunho novo seria " +
    "criado a cada dia para a mesma mensagem. A lista completa passa de 400 mil caracteres: a rotina " +
    "deve passar somenteIds=true (devolve só {account, messageId}) e recebidoDesde (YYYY-MM-DD, " +
    "data de 8 dias atrás, maior que a janela de 7 dias da busca) para a resposta caber.",
  {
    status: z.enum(EMAIL_DIGEST_STATUSES).optional(),
    recebidoDesde: DUE_DATE_SHAPE,
    somenteIds: z
      .union([z.boolean(), z.enum(["true", "false"])])
      .optional()
      .transform((v) => v === true || v === "true"),
  },
  async (args) => handleListEmailDigestItems(args)
);

const transport = new StdioServerTransport();
await server.connect(transport);
