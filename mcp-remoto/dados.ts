// Acesso ao banco, SÓ LEITURA. Este módulo importa o Prisma no escopo do módulo:
// quem o carrega precisa ter definido DATABASE_URL ANTES e usar import() dinâmico
// (ver index.ts). Nenhuma chamada daqui escreve no banco.
import { prisma } from "../lib/prisma.ts";
import { montarArvoreGoals, type Goal, type TaskResumo } from "../lib/goals.ts";
import { paginar } from "../lib/paginacaoTarefas.ts";
import {
  achatarObjetivos,
  type Dados,
  type FiltroTarefas,
  type OpcoesPagina,
  type PaginaTarefas,
  type TarefaBruta,
} from "./projecao.ts";

// Lista positiva de colunas lidas (o Prisma só traz estas; googleEventId e goalId nem saem do banco).
const SELECT_TAREFA = {
  id: true,
  title: true,
  description: true,
  workspace: true,
  status: true,
  plannedFor: true,
  plannedTime: true,
  deadline: true,
  deadlineTime: true,
  priority: true,
  sourcePath: true,
  sourceSessionId: true,
} as const;

export function criarDados(): Dados {
  return {
    async listarTarefas(filtro: FiltroTarefas, permitidos: string[], pagina: OpcoesPagina = {}): Promise<PaginaTarefas> {
      const where: Record<string, unknown> = {
        workspace: filtro.workspace ? filtro.workspace : { in: permitidos },
        // Padrão: só NÃO concluídas. Concluídas só quando o pedido diz status "done" (ou outro status explícito).
        status: filtro.status ? filtro.status : { not: "done" },
      };
      // Mesma semântica de lib/tasks.ts: dueBefore filtra a data PLANEJADA (plannedFor), não o prazo.
      if (filtro.dueBefore) where.plannedFor = { lte: filtro.dueBefore };

      // 1) Só colunas leves, para ordenar, contar e achar a página (nunca carrega descrições do resto).
      const leves = await prisma.task.findMany({
        where,
        select: { id: true, status: true, plannedFor: true, deadline: true, order: true, createdAt: true },
      });
      const { itens, cursores, restantes } = paginar(leves, pagina);
      if (itens.length === 0) return { total: leves.length, tarefas: [], cursores: [], restantes: 0 };

      // 2) Só para as escolhidas, as colunas completas aprovadas.
      const completas = await prisma.task.findMany({
        where: { id: { in: itens.map((t) => t.id) } },
        select: SELECT_TAREFA,
      });
      const porId = new Map<string, TarefaBruta>(completas.map((t) => [t.id, t]));
      const tarefas: TarefaBruta[] = [];
      const cursoresOk: string[] = [];
      itens.forEach((t, i) => {
        const bruta = porId.get(t.id);
        if (bruta) {
          tarefas.push(bruta);
          cursoresOk.push(cursores[i]);
        }
      });
      return { total: leves.length, tarefas, cursores: cursoresOk, restantes };
    },

    async verTarefa(id: string, permitidos: string[]) {
      return prisma.task.findFirst({
        where: { id, workspace: { in: permitidos } },
        select: SELECT_TAREFA,
      });
    },

    async listarObjetivos(permitidos: string[]) {
      const goals = (await prisma.goal.findMany({ orderBy: { createdAt: "asc" } })) as Goal[];
      const tasks = await prisma.task.findMany({
        where: { goalId: { not: null }, workspace: { in: permitidos } },
        select: { id: true, status: true, goalId: true },
      });
      // montarArvoreGoals (lib/goals.ts) só usa id e status para o progresso; o resto é preenchimento
      // e NUNCA chega à saída (achatarObjetivos copia só os campos aprovados).
      const tasksPorGoal = new Map<string, TaskResumo[]>();
      for (const t of tasks) {
        const lista = tasksPorGoal.get(t.goalId!) ?? [];
        lista.push({ id: t.id, title: "", status: t.status, workspace: "", criadaPorRotina: false });
        tasksPorGoal.set(t.goalId!, lista);
      }
      return achatarObjetivos(montarArvoreGoals(goals, tasksPorGoal));
    },
  };
}

export async function desconectar(): Promise<void> {
  await prisma.$disconnect();
}
