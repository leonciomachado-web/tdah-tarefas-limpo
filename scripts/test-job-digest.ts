import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-digest-test.db");

const { createTask, updateTask, listTasksEstagnadas } = await import("../lib/tasks.ts");
const { registrarOcorrencia, marcarOcorrencia } = await import("../lib/ocorrencias.ts");
const { getJobRun } = await import("../lib/jobrun.ts");
const { runJobDigest } = await import("../lib/jobDigest.ts");

const fetchOriginal = globalThis.fetch;
let ultimoPayload: any = null;
process.env.NTFY_URL = "https://ntfy.example.com";
globalThis.fetch = (async (_url: string, init: RequestInit) => {
  ultimoPayload = JSON.parse(init.body as string);
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

// Scenario 1: nothing noteworthy => records JobRun ok, doesn't send ntfy.
const agora1 = new Date("2026-08-01T07:30:00-03:00");
const r1 = await runJobDigest(agora1);
ok(r1.status === "ok", "sem conteúdo, ainda assim status=ok (rodou e não achou nada != não rodou)");
ok(ultimoPayload === null, "sem conteúdo, não chama o ntfy");
const run1 = await getJobRun("digest", "2026-08-01");
ok(run1 !== null && run1.status === "ok", "JobRun gravado mesmo sem enviar nada");

// Scenario 2: an overdue task + a recurrence due today => sends ntfy.
await createTask({ title: "atrasada", workspace: "pessoal", plannedFor: "2026-07-30" });
const recorrente = await createTask({
  title: "beber água",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-08-01",
});
const agora2 = new Date("2026-08-02T07:30:00-03:00");
const r2 = await runJobDigest(agora2);
ok(r2.status === "ok", "com conteúdo, status=ok");
ok(ultimoPayload !== null && (ultimoPayload.message as string).includes("Atrasadas"), "ntfy chamado com o digest de verdade");

// Honest backfill: the 2026-08-01 occurrence (the day before the 2nd run, with the
// job never having run before that) should have been recorded in TaskOcorrencia.
const { prisma } = await import("../lib/prisma.ts");
const ocorrenciaBackfill = await prisma.taskOcorrencia.findUnique({
  where: { taskId_date: { taskId: recorrente.id, date: "2026-08-01" } },
});
ok(ocorrenciaBackfill !== null && ocorrenciaBackfill.isDue === true, "backfill grava TaskOcorrencia do dia perdido (2026-08-01)");

// CRITICAL reviewer finding (F2 branch final review): the next day's backfill must
// not erase a completion recorded the day before. Marks "today"'s
// occurrence (2026-08-02, scenario 2's day) as completed, runs
// the next day's digest (2026-08-03, before the time cutoff); that
// run's backfillOcorrencias covers exactly 2026-08-02 (ultimoOk); and
// confirms the completion survived.
await marcarOcorrencia(recorrente.id, "2026-08-02", true);
const agora25 = new Date("2026-08-03T07:30:00-03:00");
const r25 = await runJobDigest(agora25);
ok(r25.status === "ok", "digest do dia seguinte roda normalmente (antes do corte de horário)");
const ocorrenciaAposBackfillSeguinte = await prisma.taskOcorrencia.findUnique({
  where: { taskId_date: { taskId: recorrente.id, date: "2026-08-02" } },
});
ok(
  ocorrenciaAposBackfillSeguinte !== null && ocorrenciaAposBackfillSeguinte.completed === true,
  "backfill do dia seguinte NÃO reseta completed=true da ocorrência já concluída (bug crítico corrigido)"
);

// Scenario 3: time cutoff; after noon, doesn't catch up, records skipped_stale.
const agoraTarde = new Date("2026-08-03T14:00:00-03:00");
const r3 = await runJobDigest(agoraTarde);
ok(r3.status === "skipped_stale", "depois do meio-dia, catch-up é pulado (skipped_stale)");

// Scenario 4: ntfy fails => status=error, but JobRun is still recorded.
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
const agora4 = new Date("2026-08-04T07:30:00-03:00");
const r4 = await runJobDigest(agora4); // the earlier "overdue" task is still there
ok(r4.status === "error", "falha real do ntfy vira status=error (nunca escondida)");

// --- Scenario 5: stalled task detection ---
// Backdating is done by writing createdAt/TaskEvento.createdAt directly via
// prisma (same technique used above for the TaskOcorrencia backfill). All the
// "N days ago" arithmetic in this scenario anchors on `agora5` (a fixed fake
// date), never on Date.now(). Real bug found on 2026-08-17: when the
// backdating anchored on the real clock and the comparison used the fixed `agora5`,
// the scenario's newest task (e31, 31 days) had only a 1-day margin;
// it shrank with every real day that passed since the test was written, until
// it crossed the 30-day threshold and the test broke on its own (see _HANDOFF.md).
const agora5 = new Date("2026-08-05T07:30:00-03:00");
function diasAntesDe(referencia: Date, dias: number): Date {
  return new Date(referencia.getTime() - dias * 24 * 60 * 60 * 1000);
}

globalThis.fetch = (async (_url: string, init: RequestInit) => {
  ultimoPayload = JSON.parse(init.body as string);
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

// 5.1: the fallback uses the most recent event, not the task's creation.
const tEditadaRecente = await createTask({ title: "editada recente, criada há muito", workspace: "pessoal" });
await updateTask(tEditadaRecente.id, { description: "atualizando para gerar TaskEvento" }); // new TaskEvento, createdAt = real now
await prisma.task.update({ where: { id: tEditadaRecente.id }, data: { createdAt: diasAntesDe(agora5, 60) } });
const estagnadas1 = await listTasksEstagnadas(agora5);
ok(
  !estagnadas1.some((t) => t.id === tEditadaRecente.id),
  "tarefa com evento recente não é estagnada mesmo com createdAt envelhecido (fallback usa o evento, não a criação)",
);

// 5.2: fallback to createdAt when there's no TaskEvento at all.
const tSemEvento = await createTask({ title: "sem evento, envelhecida", workspace: "pessoal" });
await prisma.taskEvento.deleteMany({ where: { taskId: tSemEvento.id } });
const createdAtAntigo = diasAntesDe(agora5, 45);
await prisma.task.update({ where: { id: tSemEvento.id }, data: { createdAt: createdAtAntigo } });
const estagnadas2 = await listTasksEstagnadas(agora5);
const achada2 = estagnadas2.find((t) => t.id === tSemEvento.id);
ok(achada2 !== undefined, "tarefa sem nenhum TaskEvento usa createdAt como fallback e aparece como estagnada");
ok(
  achada2 !== undefined && Math.abs(achada2.ultimaAtividade.getTime() - createdAtAntigo.getTime()) < 1000,
  "ultimaAtividade do fallback é igual ao createdAt da tarefa",
);
await updateTask(tSemEvento.id, { status: "done" }); // moves it out of the way for the following scenarios (5.4/5.5)

// 5.3: an old recurring task doesn't count, even with 30+ days without an event.
const tRecorrente = await createTask({
  title: "recorrente antiga",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-01-01",
});
await prisma.taskEvento.deleteMany({ where: { taskId: tRecorrente.id } });
await prisma.task.update({ where: { id: tRecorrente.id }, data: { createdAt: diasAntesDe(agora5, 90) } });
const estagnadas3 = await listTasksEstagnadas(agora5);
ok(
  !estagnadas3.some((t) => t.id === tRecorrente.id),
  "tarefa recorrente (frequency != null) nunca aparece como estagnada, mesmo antiga (feita via TaskOcorrencia, não TaskEvento)",
);
await updateTask(tRecorrente.id, { status: "done" }); // moves it out of the way for the following scenarios

// 5.3b: an old "waiting" task doesn't count (finding from the review gate; it's the
// dominant status of the real flow, a delivery awaiting the client's reply).
const tWaiting = await createTask({ title: "aguardando orgao", workspace: "pessoal" });
await updateTask(tWaiting.id, { status: "waiting" });
await prisma.taskEvento.deleteMany({ where: { taskId: tWaiting.id } });
await prisma.task.update({ where: { id: tWaiting.id }, data: { createdAt: diasAntesDe(agora5, 90) } });
const estagnadas3b = await listTasksEstagnadas(agora5);
ok(
  !estagnadas3b.some((t) => t.id === tWaiting.id),
  "tarefa status=waiting nunca aparece como estagnada, mesmo antiga (aguardando terceiro, não negligência)",
);
await updateTask(tWaiting.id, { status: "done" }); // moves it out of the way for the following scenarios

// 5.4: ordering (oldest first).
async function criarEstagnada(title: string, dias: number) {
  const t = await createTask({ title, workspace: "pessoal" });
  await prisma.taskEvento.deleteMany({ where: { taskId: t.id } });
  await prisma.task.update({ where: { id: t.id }, data: { createdAt: diasAntesDe(agora5, dias) } });
  return t;
}
const e40 = await criarEstagnada("estagnada 40d", 40);
const e35 = await criarEstagnada("estagnada 35d", 35);
const e33 = await criarEstagnada("estagnada 33d", 33);
const e31 = await criarEstagnada("estagnada 31d", 31);
const todasEstagnadas = await listTasksEstagnadas(agora5);
const idsRelevantes = new Set([e40.id, e35.id, e33.id, e31.id]);
const relevantesOrdenadas = todasEstagnadas.filter((t) => idsRelevantes.has(t.id));
ok(relevantesOrdenadas.length === 4, "listTasksEstagnadas devolve as 4 tarefas estagnadas criadas neste cenário");
ok(
  relevantesOrdenadas.map((t) => t.id).join(",") === [e40.id, e35.id, e33.id, e31.id].join(","),
  "listTasksEstagnadas ordena da mais antiga (maior diasParado) para a mais nova",
);

// 5.5: digest integration; the message sends only the COUNT, never titles
// (privacy finding from the review gate: a task title here is a case/client
// name, and ntfy goes out over the network to a self-hosted server).
// The expected count is recomputed here (doesn't reuse relevantesOrdenadas)
// purely for readability; with everything anchored on agora5 (see the top of
// Scenario 5), the two values are always identical, independent of the real
// clock.
const estagnadasNoDigest = await listTasksEstagnadas(agora5);
const r5 = await runJobDigest(agora5);
ok(r5.status === "ok", "digest com tarefas estagnadas ainda roda ok");
const msg5 = (ultimoPayload?.message as string) ?? "";
ok(
  msg5.includes(`Estagnadas 30+ dias: ${estagnadasNoDigest.length}`),
  "mensagem do digest mostra só a contagem de tarefas estagnadas",
);
ok(
  !msg5.includes("estagnada 40d") && !msg5.includes("estagnada 35d") && !msg5.includes("estagnada 33d"),
  "mensagem do digest NUNCA inclui título de tarefa (privacidade)",
);

// --- Scenario 6: email digest integration (design 2026-09-18-digestao-email-design.md §6) ---
const { proporEmailDigestItem } = await import("../lib/emailDigest.ts");
await proporEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-digest-1",
  remetente: "cliente@example.com",
  assunto: "Prazo da proposta",
  recebidoEm: new Date("2026-08-06T09:00:00Z"),
  classificacao: "responder",
  resumo: "Cliente cobrando prazo da proposta, tom neutro.",
});
const agora6 = new Date("2026-08-06T07:30:00-03:00");
const r6 = await runJobDigest(agora6);
ok(r6.status === "ok", "digest com item de e-mail pendente ainda roda ok");
const msg6 = (ultimoPayload?.message as string) ?? "";
ok(msg6.includes("E-mails novos no digest: 1"), "mensagem do digest mostra a contagem de e-mails pendentes");
ok(
  !msg6.includes("Prazo da proposta") && !msg6.includes("cliente@example.com"),
  "mensagem do digest NUNCA inclui assunto/remetente de e-mail (privacidade)"
);

// Scenario 7: only e-mails that arrived since the previous successful digest are counted.
const run6 = await getJobRun("digest", "2026-08-06");
const itemAntigo = await prisma.emailDigestItem.findFirstOrThrow({ where: { messageId: "gmail-msg-digest-1" } });
await prisma.emailDigestItem.update({
  where: { id: itemAntigo.id },
  data: { createdAt: new Date(run6!.startedAt.getTime() - 60_000) },
});
await proporEmailDigestItem({
  account: "trabalho",
  messageId: "gmail-msg-digest-2",
  remetente: "outro@example.com",
  assunto: "Novo",
  recebidoEm: new Date("2026-08-06T12:00:00Z"),
  classificacao: "responder",
  resumo: "Item novo.",
});
const novo = await prisma.emailDigestItem.findFirstOrThrow({ where: { messageId: "gmail-msg-digest-2" } });
await prisma.emailDigestItem.update({
  where: { id: novo.id },
  data: { createdAt: new Date(run6!.startedAt.getTime() + 60_000) },
});
const r7 = await runJobDigest(new Date("2026-08-07T07:30:00-03:00"));
ok(r7.status === "ok", "digest do dia seguinte roda ok");
ok(
  ((ultimoPayload?.message as string) ?? "").includes("E-mails novos no digest: 1"),
  "conta só o e-mail que entrou desde o digest anterior, não o total pendente",
);

globalThis.fetch = fetchOriginal;
report();
