import { prisma, initPrisma } from "./prisma.ts";
import { assertValidGoalStatus } from "./validation.ts";

export interface Goal {
  id: string;
  title: string;
  description: string | null;
  status: string;
  parentGoalId: string | null;
  createdAt: Date;
  updatedAt: Date;
  completedAt: Date | null;
  // Concluidas antigas que ja sairam da tabela viva (arquivadas); contador guardado no Goal.
  // Opcional: enquanto a coluna nao existe no banco, o valor e tratado como 0.
  concluidasArquivadas?: number;
}

export interface GoalComProgresso extends Goal {
  subGoals: GoalComProgresso[];
  totalTasks: number;
  tasksConcluidas: number;
  // DIRECT Tasks of this Goal (doesn't include subGoals' tasks); the
  // /roadmap screen uses this to list each card's tasks, along with the
  // "auto" badge (Task 8/9, design §3/§4).
  tasks: TaskResumo[];
}

export interface TaskResumo {
  id: string;
  title: string;
  status: string;
  workspace: string;
  // true when the Task was created by the revisar-goals routine (TaskEvento
  // "criada" with origem="auto", design §3); becomes the "🤖 auto" badge in
  // /roadmap. false for any other origin (ui/mcp) OR a Task created before
  // this field existed (no corresponding "criada" TaskEvento).
  criadaPorRotina: boolean;
}

// Pure function: builds the Goal tree with computed progress, from flat
// lists already fetched from the database. Progress is NEVER a saved field
// (design section 1); it's always recalculated here, recursively summing
// subGoals regardless of each one's status (a paused subGoal still counts
// what's already been completed in it).
export function montarArvoreGoals(
  goals: Goal[],
  tasksPorGoal: Map<string, TaskResumo[]>
): GoalComProgresso[] {
  const porPai = new Map<string | null, Goal[]>();
  for (const g of goals) {
    const lista = porPai.get(g.parentGoalId) ?? [];
    lista.push(g);
    porPai.set(g.parentGoalId, lista);
  }
  function construir(pai: string | null): GoalComProgresso[] {
    return (porPai.get(pai) ?? []).map((g) => {
      const subGoals = construir(g.id);
      const tasks = tasksPorGoal.get(g.id) ?? [];
      // Excecao a regra de nunca guardar progresso: so as concluidas arquivadas ficam num contador do Goal.
      // Tarefa arquivada era concluida e fazia parte do total: entra nos dois lados da conta.
      const arquivadas = g.concluidasArquivadas ?? 0;
      const totalDireto = tasks.length + arquivadas;
      const concluidasDireto = tasks.filter((t) => t.status === "done").length + arquivadas;
      const totalTasks = totalDireto + subGoals.reduce((acc, s) => acc + s.totalTasks, 0);
      const tasksConcluidas = concluidasDireto + subGoals.reduce((acc, s) => acc + s.tasksConcluidas, 0);
      return { ...g, subGoals, totalTasks, tasksConcluidas, tasks };
    });
  }
  return construir(null);
}

export async function listGoalsArvore(): Promise<GoalComProgresso[]> {
  await initPrisma();
  const goals = await prisma.goal.findMany({ orderBy: { createdAt: "asc" } });
  const tasks = await prisma.task.findMany({
    where: { goalId: { not: null } },
    select: { id: true, title: true, status: true, workspace: true, goalId: true },
  });
  // criadaPorRotina comes from TaskEvento (campo="criada", origem="auto"); 1
  // query for all tasks at once, never N+1.
  const eventosCriacao = await prisma.taskEvento.findMany({
    where: { taskId: { in: tasks.map((t) => t.id) }, campo: "criada" },
    select: { taskId: true, origem: true },
  });
  const origemPorTaskId = new Map(eventosCriacao.map((e) => [e.taskId, e.origem]));

  const tasksPorGoal = new Map<string, TaskResumo[]>();
  for (const t of tasks) {
    const lista = tasksPorGoal.get(t.goalId!) ?? [];
    lista.push({
      id: t.id,
      title: t.title,
      status: t.status,
      workspace: t.workspace,
      criadaPorRotina: origemPorTaskId.get(t.id) === "auto",
    });
    tasksPorGoal.set(t.goalId!, lista);
  }
  return montarArvoreGoals(goals, tasksPorGoal);
}

export interface CreateGoalInput {
  title: string;
  description?: string;
  parentGoalId?: string | null;
}

export async function createGoal(input: CreateGoalInput): Promise<Goal> {
  await initPrisma();
  const title = input.title.trim();
  if (!title) throw new Error("title nao pode ser vazio");
  if (input.parentGoalId) {
    const pai = await prisma.goal.findUnique({ where: { id: input.parentGoalId } });
    if (!pai) throw new Error(`parentGoalId "${input.parentGoalId}" nao existe`);
  }
  return prisma.goal.create({
    data: { title, description: input.description ?? null, parentGoalId: input.parentGoalId ?? null },
  });
}

// Checks whether `possivelAncestralId` is an ancestor of `candidatoId`,
// walking up the parentGoalId chain. Used by updateGoal before moving a
// Goal, to never let a Goal become its own descendant (design section 1).
async function ehAncestralDe(possivelAncestralId: string, candidatoId: string): Promise<boolean> {
  const visitados = new Set<string>();
  let atualId: string | null = candidatoId;
  while (atualId) {
    const atual: { parentGoalId: string | null } | null = await prisma.goal.findUnique({
      where: { id: atualId },
      select: { parentGoalId: true },
    });
    if (!atual?.parentGoalId) return false;
    if (atual.parentGoalId === possivelAncestralId) return true;
    if (visitados.has(atual.parentGoalId)) return false; // ciclo ja existente, nao trava aqui
    visitados.add(atual.parentGoalId);
    atualId = atual.parentGoalId;
  }
  return false;
}

export interface UpdateGoalInput {
  title?: string;
  description?: string | null;
  status?: string;
  parentGoalId?: string | null;
}

export async function updateGoal(id: string, input: UpdateGoalInput): Promise<Goal> {
  await initPrisma();
  const data: Record<string, unknown> = {};
  if (input.title !== undefined) {
    const title = input.title.trim();
    if (!title) throw new Error("title nao pode ser vazio");
    data.title = title;
  }
  if (input.description !== undefined) data.description = input.description;
  if (input.status !== undefined) {
    data.status = assertValidGoalStatus(input.status);
    data.completedAt = input.status === "concluido" ? new Date() : null;
  }
  if (input.parentGoalId !== undefined) {
    if (input.parentGoalId === id) throw new Error("Goal nao pode ser pai de si mesmo");
    if (input.parentGoalId && (await ehAncestralDe(id, input.parentGoalId))) {
      throw new Error("moveria o Goal para dentro da propria subarvore (ciclo)");
    }
    data.parentGoalId = input.parentGoalId;
  }
  return prisma.goal.update({ where: { id }, data });
}
