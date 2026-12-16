import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-checkin-noite-fechamento-test.db");

const { createTask, updateTask } = await import("../lib/tasks.ts");
const { listSuggestions, createSuggestion } = await import("../lib/suggestions.ts");
const { listObservacoes } = await import("../lib/perfilTdah.ts");
const { runJobCheckinNoiteFechamento } = await import("../lib/jobCheckinNoiteFechamento.ts");

// Scenario 0: before the end of the workday -> skipped_stale, no suggestion or observation
// (final review finding: without this gate, a Windows morning catch-up
// reprioritizes the whole day and consumes the real night closure's dedup).
const diaCedo = "2026-08-24";
await createTask({ title: "pendente cedo demais", workspace: "pessoal", plannedFor: diaCedo });
const r0 = await runJobCheckinNoiteFechamento(new Date(`${diaCedo}T09:00:00-03:00`));
ok(r0.status === "skipped_stale", "antes do fim do expediente, skipped_stale");
const sug0 = await listSuggestions({ status: "pending" });
ok(sug0.length === 0, "antes do fim do expediente, nenhuma sugestão criada");
const obs0 = await listObservacoes({ origem: "check-in-noite" });
ok(obs0.length === 0, "antes do fim do expediente, nenhuma observação registrada");

const hoje = "2026-08-26";

// Scenario 1: no pending tasks -> ok, observation "none", 0 suggestions.
const r1 = await runJobCheckinNoiteFechamento(new Date(`${hoje}T23:30:00-03:00`));
ok(r1.status === "ok", "sem pendências, status ok");
const obs1 = await listObservacoes({ origem: "check-in-noite" });
ok(
  obs1.length === 1 && obs1[0].texto === "check-in de noite: nenhuma tarefa pendente",
  "sem pendências, observação registrada corretamente"
);
const sug1 = await listSuggestions({ status: "pending" });
ok(sug1.length === 0, "sem pendências, nenhuma sugestão criada");

// Scenario 2 (a different day, so it doesn't hit scenario 1's dedup).
const outroDia = "2026-08-27";
const pendente1 = await createTask({ title: "pendente 1", workspace: "pessoal", plannedFor: outroDia });
const pendente2 = await createTask({ title: "pendente 2", workspace: "pessoal", plannedFor: outroDia });
const feita = await createTask({ title: "feita", workspace: "pessoal", plannedFor: outroDia });
await updateTask(feita.id, { status: "done" });

const r2 = await runJobCheckinNoiteFechamento(new Date(`${outroDia}T23:30:00-03:00`));
ok(r2.status === "ok", "com pendências, status ok");

const sugestoes = await listSuggestions({ status: "pending" });
ok(sugestoes.length === 2, "cria 1 sugestão plannedFor por tarefa pendente (não pra a que já está done)");
ok(
  sugestoes.every((s) => s.kind === "plannedFor" && s.value === "2026-08-28"),
  "sugestão reprioriza pra amanhã (proximoDiaCivil do dia do fechamento)"
);
ok(
  new Set(sugestoes.map((s) => s.taskId)).size === 2 &&
    sugestoes.some((s) => s.taskId === pendente1.id) &&
    sugestoes.some((s) => s.taskId === pendente2.id),
  "sugestões apontam pras 2 tarefas pendentes certas"
);

const obs2 = await listObservacoes({ origem: "check-in-noite" });
ok(
  obs2.some((o) => o.texto === "check-in de noite: 2 tarefa(s) pendente(s) reprioritizada(s) para amanhã"),
  "observação do dia com pendência registra a contagem certa"
);

// Scenario 3: dedup; runs again on the same day, doesn't duplicate the suggestion or observation.
const r3 = await runJobCheckinNoiteFechamento(new Date(`${outroDia}T23:45:00-03:00`));
ok(r3.status === "skipped_stale", "já rodou ok nesse dia, vira skipped_stale");
const sugestoesDepois = await listSuggestions({ status: "pending" });
ok(sugestoesDepois.length === 2, "dedup: não cria sugestão duplicada");
const obs3 = await listObservacoes({ origem: "check-in-noite" });
ok(obs3.length === 2, "dedup: não grava observação duplicada (1 por dia já rodado)");

// Scenario 4: guards against a duplicate suggestion from an earlier partial run
// (final review finding: hasSuccessfulRun only protects AFTER the run
// finishes; if an earlier run created the suggestion but failed before finishing,
// createSuggestion alone has no dedup and would recreate the same suggestion).
const terceiroDia = "2026-08-28";
const pendenteComSugestaoPrevia = await createTask({
  title: "pendente com sugestão de execução parcial anterior",
  workspace: "pessoal",
  plannedFor: terceiroDia,
});
const pendenteSemSugestao = await createTask({
  title: "pendente sem sugestão ainda",
  workspace: "pessoal",
  plannedFor: terceiroDia,
});
await createSuggestion({
  taskId: pendenteComSugestaoPrevia.id,
  kind: "plannedFor",
  value: "2026-08-29",
  rationale: "simulando sugestão já criada por uma execução parcial anterior",
});

const r4 = await runJobCheckinNoiteFechamento(new Date(`${terceiroDia}T23:30:00-03:00`));
ok(r4.status === "ok", "com sugestão pré-existente, status ok");
const sugestoesTerceiroDiaComPrevia = await listSuggestions({ status: "pending", taskId: pendenteComSugestaoPrevia.id });
ok(
  sugestoesTerceiroDiaComPrevia.length === 1,
  "guarda: não duplica sugestão pra tarefa que já tinha uma sugestão pendente idêntica"
);
const sugestoesTerceiroDiaSemPrevia = await listSuggestions({ status: "pending", taskId: pendenteSemSugestao.id });
ok(sugestoesTerceiroDiaSemPrevia.length === 1, "guarda: ainda cria sugestão pra tarefa que não tinha nenhuma");

// Scenario 5: "waiting" depends on a third party, so the closing never suggests postponing it.
const quartoDia = "2026-08-30";
const emEspera = await createTask({ title: "aguardando terceiro", workspace: "pessoal", plannedFor: quartoDia });
await updateTask(emEspera.id, { status: "waiting" });
const r5 = await runJobCheckinNoiteFechamento(new Date(`${quartoDia}T23:30:00-03:00`));
ok(r5.status === "ok", "dia só com aguardando, status ok");
const sugestoesEspera = await listSuggestions({ status: "pending", taskId: emEspera.id });
ok(sugestoesEspera.length === 0, "não sugere adiar tarefa aguardando");

// Scenario 6: an old recurring row that still has plannedFor (the app refuses
// that today) gets no suggestion and doesn't break the closing.
const quintoDia = "2026-08-31";
const { prisma } = await import("../lib/prisma.ts");
const recorrenteLegada = await prisma.task.create({
  data: { title: "recorrente legada", workspace: "pessoal", frequency: "daily", plannedFor: quintoDia },
});
const comum = await createTask({ title: "comum do dia", workspace: "pessoal", plannedFor: quintoDia });
const r6 = await runJobCheckinNoiteFechamento(new Date(`${quintoDia}T23:30:00-03:00`));
ok(r6.status === "ok", "recorrente legada com plannedFor não derruba o fechamento");
ok((await listSuggestions({ status: "pending", taskId: recorrenteLegada.id })).length === 0, "não sugere plannedFor pra recorrente");
ok((await listSuggestions({ status: "pending", taskId: comum.id })).length === 1, "as demais continuam recebendo sugestão");

report();
