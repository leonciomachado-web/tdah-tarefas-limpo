import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.suggestions-test.db");

const { createTask } = await import("../lib/tasks.ts");
const { createSuggestion, listSuggestions, acceptSuggestion, rejectSuggestion } = await import("../lib/suggestions.ts");

const t = await createTask({ title: "enviar relatório", workspace: "financas" });

const s1 = await createSuggestion({ taskId: t.id, kind: "deadline", value: "2026-08-04", rationale: "prazo do pedido é 04/08" });
ok(s1.status === "pending", "sugestão nasce pending");

const pendentes = await listSuggestions({ taskId: t.id });
ok(pendentes.length === 1, "listSuggestions encontra a pendente");

// Cast to Task: acceptSuggestion returns Task[] only for kind=breakdown (Task
// 1, Phase D); for any other kind (here, "deadline") the return value is
// still a single Task.
const aceita = (await acceptSuggestion(s1.id)) as { deadline: string | null };
ok(aceita.deadline === "2026-08-04", "aceitar sugestão de deadline grava o campo na Task");

const s2 = await createSuggestion({ taskId: t.id, kind: "priority", value: "alta", rationale: "prazo fatal em 5 dias" });
const rejeitada = await rejectSuggestion(s2.id);
ok(rejeitada.status === "rejected", "rejeitar marca status rejected, não apaga a linha");

// staleness (Fix 3, whole-branch review): stale = Task.updatedAt > Suggestion.createdAt,
// i.e. something touched the Task AFTER the suggestion was proposed, not "the field already has a value".
const { updateTask } = await import("../lib/tasks.ts");

// Case 1: target edited AFTER the proposal -> becomes stale.
const s3 = await createSuggestion({ taskId: t.id, kind: "plannedFor", value: "2026-08-01", rationale: "encaixa antes do prazo" });
await updateTask(t.id, { plannedFor: "2026-07-31" }); // usuário definiu manualmente, DEPOIS da sugestão
const listaComStale = await listSuggestions({ taskId: t.id, status: "pending" });
ok(!listaComStale.some((s) => s.id === s3.id), "sugestão fica stale (não aparece mais como pending) quando o alvo mudou depois dela");

// Case 2 (regression of the original bug): the Task ALREADY had plannedFor
// BEFORE the proposal (e.g. replanning an already-planned task); nothing
// changed AFTER the suggestion, so it must NOT become stale, even with the
// field filled in. The old version (non-null field = stale) hid this case
// from the moment of creation.
const t2 = await createTask({ title: "reunião de equipe", workspace: "financas", plannedFor: "2026-08-10" });
const s5 = await createSuggestion({
  taskId: t2.id,
  kind: "plannedFor",
  value: "2026-08-12",
  rationale: "conflito de agenda detectado",
});
const listaComReplanejamento = await listSuggestions({ taskId: t2.id, status: "pending" });
ok(
  listaComReplanejamento.some((s) => s.id === s5.id),
  "sugestão de plannedFor numa tarefa que JÁ tinha plannedFor (antes da proposta) continua pending, não stale"
);

// invalid kind validation
try {
  await createSuggestion({ taskId: t.id, kind: "gamificacao", value: "xyz", rationale: "teste" });
  throw new Error("deveria ter lançado erro");
} catch (e) {
  ok((e as Error).message.includes("kind inválido"), "createSuggestion rejeita kind inválido");
}

// Task 1 (Phase D) — real acceptance of kind=breakdown, with atomicity via
// inline tx.model.method() (lib/suggestions.ts). Full rewrite of this
// section: the old version (Fix 1, whole-branch review) claimed that
// acceptSuggestion THREW for breakdown; now it's the opposite — breakdown
// actually creates the subtasks, and only "order" is still unimplemented.
const { prisma } = await import("../lib/prisma.ts");

// (a) accepting a breakdown with 2+ titles creates N Tasks with the correct
// parentId and workspace inherited from the target; the suggestion becomes
// accepted. Subtasks are NOT chained to each other via dependsOnId (decision already made).
const tAlvo = await createTask({ title: "revisar pedido grande", workspace: "financas" });
const s4 = await createSuggestion({
  taskId: tAlvo.id,
  kind: "breakdown",
  value: JSON.stringify(["ler escopo", "checar requisitos de entrada", "montar rascunho"]),
  rationale: "tarefa grande demais, quebrar em passos",
});
const subtarefas = (await acceptSuggestion(s4.id)) as Array<{
  id: string;
  title: string;
  workspace: string;
  parentId: string | null;
  dependsOnId: string | null;
}>;
ok(Array.isArray(subtarefas) && subtarefas.length === 3, "acceptSuggestion(breakdown) retorna as 3 subtarefas criadas");
ok(subtarefas.every((tk) => tk.parentId === tAlvo.id), "todas as subtarefas têm parentId = tarefa-alvo");
ok(subtarefas.every((tk) => tk.workspace === tAlvo.workspace), "todas as subtarefas herdam o workspace do alvo");
ok(
  subtarefas.every((tk) => tk.dependsOnId === null),
  "subtarefas NÃO ficam encadeadas por dependsOnId entre si (decisão já tomada)"
);
const s4Recarregada = await prisma.suggestion.findUniqueOrThrow({ where: { id: s4.id } });
ok(
  s4Recarregada.status === "accepted" && s4Recarregada.decidedAt !== null,
  "sugestão breakdown vira accepted, com decidedAt preenchido"
);

// (b) malformed JSON in value throws a clear error, suggestion stays pending.
const sMalformada = await createSuggestion({
  taskId: tAlvo.id,
  kind: "breakdown",
  value: "{ isso não é json válido",
  rationale: "teste de JSON malformado",
});
try {
  await acceptSuggestion(sMalformada.id);
  throw new Error("deveria ter lançado erro");
} catch (e) {
  ok((e as Error).message.includes("JSON"), "JSON malformado em value lança erro claro");
}
const sMalformadaRecarregada = await prisma.suggestion.findUniqueOrThrow({ where: { id: sMalformada.id } });
ok(sMalformadaRecarregada.status === "pending", "sugestão com JSON malformado continua pending");

// (c) empty title in the middle of the array: throws an error AND no
// subtask gets recorded; only truly passes if lib/suggestions.ts actually
// uses tx.model.method(). Proven via prisma.task.count before/after (not
// just "it threw"): this is the most serious requirement in this plan
// (risk note from the brief).
const contagemAntes = await prisma.task.count();
const sTituloVazio = await createSuggestion({
  taskId: tAlvo.id,
  kind: "breakdown",
  value: JSON.stringify(["passo 1 válido", "   ", "passo 3 válido"]),
  rationale: "teste de atomicidade — título vazio no meio",
});
try {
  await acceptSuggestion(sTituloVazio.id);
  throw new Error("deveria ter lançado erro");
} catch (e) {
  ok((e as Error).message.includes("título vazio"), "título vazio no meio do array lança erro claro");
}
const contagemDepois = await prisma.task.count();
ok(
  contagemDepois === contagemAntes,
  "ATOMICIDADE: prisma.task.count() antes === depois — nenhuma subtask fica gravada quando um título no meio é vazio"
);
const sTituloVazioRecarregada = await prisma.suggestion.findUniqueOrThrow({ where: { id: sTituloVazio.id } });
ok(sTituloVazioRecarregada.status === "pending", "sugestão com título vazio no meio continua pending");

// (d) kind=order still throws the unsupported error (decision already
// made: no MCP tool produces this kind today, don't implement it).
const sOrder = await createSuggestion({ taskId: tAlvo.id, kind: "order", value: "3", rationale: "teste de kind=order" });
try {
  await acceptSuggestion(sOrder.id);
  throw new Error("deveria ter lançado erro");
} catch (e) {
  ok(
    (e as Error).message.includes("order") && (e as Error).message.includes("não é suportado"),
    "acceptSuggestion continua lançando erro claro para kind=order"
  );
}

// (e) re-accepting an already-accepted suggestion throws the new guard's error (step 1).
try {
  await acceptSuggestion(s4.id);
  throw new Error("deveria ter lançado erro");
} catch (e) {
  ok(
    (e as Error).message.includes("já foi decidid"),
    "reaceitar uma sugestão já accepted lança erro do guard de reaceite"
  );
}

report();
