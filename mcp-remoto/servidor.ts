// Servidor MCP remoto, fase 1: 3 ferramentas de LEITURA, Streamable HTTP, sem sessão.
// OAuth obrigatório (etapa 4): criarApp EXIGE um provedor. Não existe modo sem autenticação.
// Escuta só em 127.0.0.1 e valida o cabeçalho Host.
// Não importa 'express' direto (o projeto não tem @types/express e o tsconfig do app inclui **/*.ts):
// o app vem de createMcpExpressApp do SDK.
import { createMcpExpressApp } from "@modelcontextprotocol/sdk/server/express.js";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/streamableHttp.js";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";
import { z } from "zod";
import { CursorInvalidoError, LIMITE_MAXIMO, LIMITE_PADRAO } from "../lib/paginacaoTarefas.ts";
import { STATUSES, WORKSPACES } from "../lib/validation.ts";
import { CORTE_DESCRICAO_LISTA, CORTE_DESCRICAO_VER, HOST, TETO_CARACTERES, type ConfigRemoto } from "./config.ts";
import { listarComTeto, projetarTarefa, type Dados } from "./projecao.ts";
import { montarOAuth, type OpcoesMontagem } from "./oauth/montar.ts";
import type { ProvedorOAuth } from "./oauth/provedor.ts";

const DATA = z.string().regex(/^\d{4}-\d{2}-\d{2}$/, "use o formato YYYY-MM-DD");

// Mensagens FIXAS e curtas. Nunca repassam texto de exceção (Prisma, caminho, SQL).
const MSG_CURSOR = "Cursor inválido. Peça a primeira página de novo, sem cursor.";
const MSG_WORKSPACE = "Workspace não disponível neste conector.";
const MSG_NAO_ENCONTRADA = "Tarefa não encontrada.";
const MSG_INTERNO = "Erro interno ao consultar as tarefas.";

function texto(dado: unknown): CallToolResult {
  return { content: [{ type: "text", text: JSON.stringify(dado) }] };
}
function erro(mensagem: string): CallToolResult {
  return { content: [{ type: "text", text: mensagem }], isError: true };
}

function registrarLog(ferramenta: string, linhas: number, ms: number): void {
  // Só horário, ferramenta, quantidade de linhas e duração. Nunca conteúdo de tarefa.
  console.log(`${new Date().toISOString()} ferramenta=${ferramenta} linhas=${linhas} ms=${ms}`);
}

export function criarServidorMcp(dados: Dados, config: ConfigRemoto): McpServer {
  const server = new McpServer({ name: "tarefas-remoto", version: "0.1.0" });
  const permitidos = config.workspacesPermitidos;

  server.tool(
    "listar_tarefas",
    "Lista tarefas do usuário (somente leitura), em páginas. " +
      "Sem `status`, devolve só tarefas NÃO concluídas; para ver concluídas peça status=done. " +
      "Filtros opcionais: workspace, status, dueBefore (YYYY-MM-DD, filtra a data PLANEJADA plannedFor, não o prazo). " +
      "Ordem: não concluídas primeiro; dentro delas, data planejada mais cedo primeiro (sem data por último), depois prazo. " +
      `Cada página traz até \`limite\` tarefas (padrão ${LIMITE_PADRAO}, máximo ${LIMITE_MAXIMO}) e no máximo 60.000 caracteres. ` +
      "`total` conta todas as tarefas do filtro. Se `truncado` vier true, peça a próxima página repetindo os mesmos filtros e passando `cursor` = `proximoCursor`. " +
      "A descrição vem cortada em 500 caracteres (`descriptionTruncada`); use ver_tarefa para ler mais.",
    {
      workspace: z.enum(WORKSPACES).optional(),
      status: z.enum(STATUSES).optional(),
      dueBefore: DATA.optional(),
      limite: z.number().int().min(1).max(LIMITE_MAXIMO).optional(),
      cursor: z.string().min(1).max(400).optional(),
    },
    async (args): Promise<CallToolResult> => {
      const inicio = Date.now();
      try {
        if (args.workspace && !permitidos.includes(args.workspace)) return erro(MSG_WORKSPACE);
        const limite = args.limite ?? LIMITE_PADRAO;
        const pagina = await dados.listarTarefas(
          { workspace: args.workspace, status: args.status, dueBefore: args.dueBefore },
          permitidos,
          { limite, cursor: args.cursor },
        );
        const saida = pagina.tarefas.map((t) => projetarTarefa(t, CORTE_DESCRICAO_LISTA));
        const resposta = listarComTeto(saida, pagina.total, "tarefas", limite, TETO_CARACTERES, {
          cursores: pagina.cursores,
          restantes: pagina.restantes,
        });
        registrarLog("listar_tarefas", Number(resposta.retornadas), Date.now() - inicio);
        return texto(resposta);
      } catch (e) {
        if (e instanceof CursorInvalidoError) return erro(MSG_CURSOR);
        console.error(`erro listar_tarefas: ${e instanceof Error ? e.name : "desconhecido"}`);
        return erro(MSG_INTERNO);
      }
    },
  );

  server.tool(
    "listar_objetivos",
    "Lista os objetivos (Goals) do usuário em lista plana, em pré-ordem da árvore (somente leitura). " +
      "Cada item traz id, title, status, parentGoalId e o progresso (totalTasks, tasksConcluidas, somando os subobjetivos). " +
      "Não traz as tarefas de cada objetivo (use listar_tarefas) nem descrição. Máximo 50 itens.",
    {},
    async (): Promise<CallToolResult> => {
      const inicio = Date.now();
      try {
        const nos = await dados.listarObjetivos(permitidos);
        const resposta = listarComTeto(nos, nos.length, "objetivos");
        registrarLog("listar_objetivos", Number(resposta.retornadas), Date.now() - inicio);
        return texto(resposta);
      } catch (e) {
        console.error(`erro listar_objetivos: ${e instanceof Error ? e.name : "desconhecido"}`);
        return erro(MSG_INTERNO);
      }
    },
  );

  server.tool(
    "ver_tarefa",
    "Mostra uma tarefa do usuário pelo id (somente leitura), com os mesmos campos de listar_tarefas. " +
      "A descrição vem cortada em 4.000 caracteres (`descriptionTruncada`).",
    { id: z.string().min(1).max(64) },
    async (args): Promise<CallToolResult> => {
      const inicio = Date.now();
      try {
        const t = await dados.verTarefa(args.id, permitidos);
        // Mesma mensagem para "não existe" e "workspace fora da lista": não revela que o id existe.
        if (!t) return erro(MSG_NAO_ENCONTRADA);
        registrarLog("ver_tarefa", 1, Date.now() - inicio);
        return texto(projetarTarefa(t, CORTE_DESCRICAO_VER));
      } catch (e) {
        console.error(`erro ver_tarefa: ${e instanceof Error ? e.name : "desconhecido"}`);
        return erro(MSG_INTERNO);
      }
    },
  );

  return server;
}

// Tipos do express não existem aqui: req/res/next ficam explicitamente `any`.
/* eslint-disable @typescript-eslint/no-explicit-any */
export function criarApp(dados: Dados, config: ConfigRemoto, provedor: ProvedorOAuth, montagem: OpcoesMontagem) {
  const app = createMcpExpressApp({ host: HOST, allowedHosts: config.hostsPermitidos });
  app.disable("x-powered-by");
  montarOAuth(app, provedor, montagem);

  // Modo SEM SESSÃO: servidor e transporte novos a cada requisição (padrão stateless do SDK).
  app.post("/mcp", async (req: any, res: any) => {
    const server = criarServidorMcp(dados, config);
    const transport = new StreamableHTTPServerTransport({ sessionIdGenerator: undefined });
    res.on("close", () => {
      void transport.close();
      void server.close();
    });
    try {
      await server.connect(transport);
      await transport.handleRequest(req, res, req.body);
    } catch {
      if (!res.headersSent) {
        res.status(500).json({ jsonrpc: "2.0", error: { code: -32603, message: "Erro interno." }, id: null });
      }
    }
  });

  const metodoNaoPermitido = (_req: any, res: any) => {
    res
      .status(405)
      .set("Allow", "POST")
      .json({ jsonrpc: "2.0", error: { code: -32000, message: "Método não permitido." }, id: null });
  };
  app.get("/mcp", metodoNaoPermitido);
  app.delete("/mcp", metodoNaoPermitido);

  // Qualquer outra rota: 404 curto (o padrão do Express devolveria HTML com o caminho).
  app.use((_req: any, res: any) => {
    res.status(404).json({ erro: "Não encontrado." });
  });
  // Erro de corpo (JSON inválido etc.): 400 curto, sem a pilha que o Express mostraria fora de produção.
  app.use((_err: any, _req: any, res: any, _next: any) => {
    if (res.headersSent) return;
    res.status(400).json({ erro: "Requisição inválida." });
  });

  return app;
}
