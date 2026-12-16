import { prisma, initPrisma } from "./prisma.ts";
import { updateTask, createTask, type CreateTaskInput, type Task } from "./tasks.ts";
import {
  isValidSuggestionKind,
  assertValidWorkspace,
  assertRecorrenteSemPlannedFor,
  SUGGESTION_KINDS,
} from "./validation.ts";
import { limparTexto } from "./sanitizar.ts";
import type { Goal } from "./goals.ts";

export interface CreateSuggestionInput {
  taskId?: string;
  kind: string;
  value: string;
  rationale: string;
  batchId?: string;
}

export async function createSuggestion(input: CreateSuggestionInput) {
  await initPrisma();
  if (!isValidSuggestionKind(input.kind)) {
    throw new Error(`kind inválido: "${input.kind}". Use um de: ${SUGGESTION_KINDS.join(", ")}`);
  }
  // Explicit invariant: only "newTask"/"newGoal" can be missing a taskId
  // (the proposal is for something that doesn't exist yet). Every other
  // kind is a suggestion ABOUT an existing Task and needs a taskId; fail
  // here, early and with a clear message, instead of letting Prisma's FK
  // blow up further down.
  const SEM_TASK_ID = new Set(["newTask", "newGoal"]);
  if (SEM_TASK_ID.has(input.kind) && input.taskId) {
    throw new Error(
      `kind "${input.kind}" não deve referenciar taskId — use plannedFor/deadline/.../linkGoal para sugestões sobre uma tarefa existente`
    );
  }
  if (!SEM_TASK_ID.has(input.kind) && !input.taskId) {
    throw new Error(`taskId é obrigatório para kind "${input.kind}"`);
  }
  // Refuse at creation: accepting it would always fail, leaving it pending forever.
  if (input.kind === "plannedFor") {
    const alvo = await prisma.task.findUnique({ where: { id: input.taskId! }, select: { frequency: true } });
    assertRecorrenteSemPlannedFor(alvo?.frequency, input.value);
  }
  return prisma.suggestion.create({
    data: { ...input, value: limparTexto(input.value), rationale: limparTexto(input.rationale) },
  });
}

export interface ProposeNewTaskInput {
  title: string;
  workspace: string;
  description?: string;
  plannedFor?: string;
  deadline?: string;
  rationale: string;
}

// Validates the workspace BEFORE writing; a proposal with an invalid
// workspace should never become a pending Suggestion that's guaranteed to
// fail at accept time (createTask would throw the same error, but only
// once someone clicks Accept, days later).
//
// Deliberately no sourcePath field (a finding from the review gate): the
// only source of proposeNewTask today is untrusted email content, and
// app/api/abrir-claude interpolates sourcePath unescaped into a generated
// .cmd. An instruction like "leave sourcePath empty" in the agent's prompt
// is no defense at all against injection; the real defense is the code
// never accepting that field from that source.
export async function proposeNewTask(input: ProposeNewTaskInput) {
  await initPrisma();
  assertValidWorkspace(input.workspace);
  const { rationale, ...proposta } = input;
  return createSuggestion({
    kind: "newTask",
    value: JSON.stringify(proposta),
    rationale,
  });
}

export interface ProposeNewGoalInput {
  title: string;
  description?: string;
  parentGoalId?: string;
  rationale: string;
}

// Same pattern as proposeNewTask: never creates the Goal directly, only
// the pending Suggestion (kind=newGoal). parentGoalId is only validated at
// accept time (lib/goals.ts::createGoal), not here; the proposal may
// legitimately reference a parent Goal that doesn't even exist yet
// (proposed in the same batch via propose_plan, accepted before this item).
export async function proposeNewGoal(input: ProposeNewGoalInput) {
  await initPrisma();
  const { rationale, ...proposta } = input;
  return createSuggestion({ kind: "newGoal", value: JSON.stringify(proposta), rationale });
}

export interface ListSuggestionsFilter {
  taskId?: string;
  status?: string;
}

// Staleness is computed at read time: a "pending" suggestion is stale when
// the target Task has been touched (by ANY edit, via updateTask) AFTER the
// suggestion was created; not when the proposed field simply "already has
// a value". The old version compared "target field is non-null", which
// forever hid any suggestion proposed for a field that already had a value
// at proposal time (e.g. propose_planned_for on a task that already had a
// plannedFor; a common replanning case). The real "went stale" signal is
// "something changed on the Task after the proposal", captured by
// comparing Task.updatedAt (kept up to date by Prisma on every updateTask)
// against Suggestion.createdAt.
export async function listSuggestions(filter: ListSuggestionsFilter = {}) {
  await initPrisma();
  const where: Record<string, unknown> = {};
  if (filter.taskId) where.taskId = filter.taskId;
  if (filter.status) where.status = filter.status;
  const sugestoes = await prisma.suggestion.findMany({ where, include: { task: true } });

  if (filter.status !== "pending") return sugestoes;

  // A "newTask" suggestion has no target Task (s.task comes back null with
  // taskId nullable); with no target, staleness doesn't apply: "went
  // stale" only makes sense for "something changed on the Task after the
  // proposal", and here there's no Task at all yet. Without this
  // `!s.task ||`, s.task.updatedAt throws a TypeError as soon as a pending
  // suggestion of this kind exists.
  return sugestoes.filter((s) => !s.task || s.task.updatedAt.getTime() <= s.createdAt.getTime());
}

export async function acceptSuggestion(id: string): Promise<Task | Task[] | Goal> {
  await initPrisma();
  const sugestao = await prisma.suggestion.findUniqueOrThrow({ where: { id }, include: { task: true } });

  // Re-accept guard (a security prerequisite, Phase D Task 1): deciding a
  // suggestion is a ONE-time action. Without this guard, re-accepting an
  // already-decided suggestion would, for a "breakdown", create the SAME
  // subtasks again (no existing test called acceptSuggestion twice on the
  // same suggestion until now, but nothing prevented it).
  if (sugestao.status !== "pending") {
    throw new Error(`sugestão já foi decidida (status="${sugestao.status}") — não pode ser aceita de novo`);
  }

  // "order" has a composite effect (reorder a batch) with no accept
  // implementation yet; no MCP tool produces this kind today (decision
  // already made: not implemented in this phase). Fail loudly here: the
  // HTTP route returns 400 and the suggestion stays "pending", available
  // for a future decision.
  if (sugestao.kind === "order") {
    throw new Error(
      `Aceitar sugestões do tipo "${sugestao.kind}" ainda não é suportado (fica pra uma fase futura).`
    );
  }

  // "breakdown": creates N subtasks (parentId = target task), workspace
  // inherited from the target, WITHOUT chained dependsOnId between them
  // (decision already made). Real atomicity: inline tx.model.method(),
  // same pattern as lib/timeEntries.ts; NEVER lib/tasks.ts's
  // createTask()/registrarEvento() in here, because those functions use
  // the global `prisma` (not this transaction's `tx`) and so would NOT be
  // atomic inside a prisma.$transaction: if title N failed, titles 1..N-1
  // would already have been genuinely committed (a finding from the plan's review gate).
  if (sugestao.kind === "breakdown") {
    let titulos: unknown;
    try {
      titulos = JSON.parse(sugestao.value);
    } catch {
      throw new Error("valor da sugestão breakdown não é um JSON válido");
    }
    if (!Array.isArray(titulos) || titulos.some((t) => typeof t !== "string")) {
      throw new Error("valor da sugestão breakdown precisa ser um array de strings (títulos)");
    }
    // Safe `!`: createSuggestion refuses to create any kind != "newTask"
    // without a taskId (the same invariant as `sugestao.taskId!` further
    // below), and the onDelete:Cascade FK guarantees the referenced Task
    // exists as long as the Suggestion does.
    const alvo = sugestao.task!;
    return prisma.$transaction(async (tx) => {
      const criadas: Task[] = [];
      for (const tituloBruto of titulos as string[]) {
        const title = tituloBruto.trim();
        // An empty title in the middle of the array tears down the whole
        // transaction; without this running inside the SAME `tx`, a
        // subtask created before the empty title would end up genuinely
        // committed (not atomic). Proven in the test via prisma.task.count before/after.
        if (!title) throw new Error("título vazio na lista de breakdown — nenhuma subtarefa é criada");
        const nova = await tx.task.create({
          data: { title, workspace: alvo.workspace, parentId: alvo.id },
        });
        await tx.taskEvento.create({
          data: { taskId: nova.id, campo: "criada", valorAntigo: null, valorNovo: nova.title, origem: "ui" },
        });
        criadas.push(nova);
      }
      await tx.suggestion.update({ where: { id }, data: { status: "accepted", decidedAt: new Date() } });
      return criadas;
    });
  }
  // "newTask" has no effect on an existing Task; the effect IS creating
  // the Task. `origem: "ui"` follows the same rule as the others: the
  // decision is made by clicking Accept, even though the value came from
  // a Suggestion. Backfill: links the Suggestion to the newly created Task (never left orphaned).
  if (sugestao.kind === "newTask") {
    const proposta = JSON.parse(sugestao.value) as CreateTaskInput;
    const novaTarefa = await createTask(proposta, "ui");
    await prisma.suggestion.update({
      where: { id },
      data: { status: "accepted", decidedAt: new Date(), taskId: novaTarefa.id },
    });
    return novaTarefa;
  }
  // "newGoal": genuinely creates the Goal (the effect is creating, same
  // logic as "newTask" above). If createGoal throws (e.g. a nonexistent
  // parentGoalId), the error propagates BEFORE the prisma.suggestion.update
  // below; the Suggestion stays "pending", never "accepted" on a failure.
  if (sugestao.kind === "newGoal") {
    const { createGoal } = await import("./goals.ts");
    const proposta = JSON.parse(sugestao.value) as { title: string; description?: string; parentGoalId?: string };
    const novoGoal = await createGoal(proposta);
    await prisma.suggestion.update({ where: { id }, data: { status: "accepted", decidedAt: new Date() } });
    return novoGoal;
  }
  // "linkGoal": links an existing Task (sugestao.taskId, guaranteed by
  // createSuggestion's guard) to an existing Goal (sugestao.value).
  if (sugestao.kind === "linkGoal") {
    const tarefaAtualizada = await updateTask(sugestao.taskId!, { goalId: sugestao.value });
    await prisma.suggestion.update({ where: { id }, data: { status: "accepted", decidedAt: new Date() } });
    return tarefaAtualizada;
  }
  const efeito: Record<string, unknown> = {};
  if (sugestao.kind === "plannedFor") efeito.plannedFor = sugestao.value;
  if (sugestao.kind === "deadline") efeito.deadline = sugestao.value;
  if (sugestao.kind === "priority") efeito.priority = sugestao.value;
  if (sugestao.kind === "dependsOn") efeito.dependsOnId = sugestao.value;
  if (sugestao.kind === "parent") efeito.parentId = sugestao.value;
  // Safe `!`: createSuggestion refuses to create any kind != "newTask"
  // without a taskId, so every kind that reaches this point has a guaranteed taskId.
  const tarefaAtualizada = await updateTask(sugestao.taskId!, efeito);
  await prisma.suggestion.update({ where: { id }, data: { status: "accepted", decidedAt: new Date() } });
  return tarefaAtualizada;
}

export async function rejectSuggestion(id: string) {
  await initPrisma();
  return prisma.suggestion.update({ where: { id }, data: { status: "rejected", decidedAt: new Date() } });
}
