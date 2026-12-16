import { logicalDateForJob, startJobRun, finishJobRun, comRetry, hasSuccessfulRun } from "./jobrun.ts";
import { pendenciasDoDia, horaLocalHHMM } from "./checkinNoite.ts";
import { createSuggestion, listSuggestions } from "./suggestions.ts";
import { registrarObservacao } from "./perfilTdah.ts";
import { proximoDiaCivil } from "./today.ts";
import { getSettings } from "./settings.ts";

export async function runJobCheckinNoiteFechamento(now: Date): Promise<{ status: "ok" | "error" | "skipped_stale" }> {
  const hoje = logicalDateForJob("checkin-noite-fechamento", now);
  const { id } = await comRetry(() => startJobRun("checkin-noite-fechamento", hoje));

  try {
    const jaRodouOk = await comRetry(() => hasSuccessfulRun("checkin-noite-fechamento", hoje));
    if (jaRodouOk) {
      await comRetry(() => finishJobRun(id, "skipped_stale", "já fechado hoje"));
      return { status: "skipped_stale" };
    }

    const settings = await comRetry(() => getSettings());
    if (horaLocalHHMM(now) < settings.workEnd) {
      await comRetry(() => finishJobRun(id, "skipped_stale", `antes do fim do expediente (${settings.workEnd})`));
      return { status: "skipped_stale" };
    }

    const pendencias = await comRetry(() => pendenciasDoDia(hoje));
    // "waiting" depends on a third party: postponing it is not suggested.
    // jobVigiaWaiting brings it back once its date is overdue.
    // Recurring tasks never take plannedFor, so there's nothing to postpone either.
    const pendentes = pendencias.pendentes.filter((t) => t.status !== "waiting" && t.frequency === null);
    const amanha = proximoDiaCivil(hoje);

    // Defense against re-running after a partial failure (finding from
    // the branch's final review): hasSuccessfulRun only protects after
    // the run FINISHES; if registrarObservacao/finishJobRun fails after
    // the suggestions were already created, a retry would recreate the
    // same suggestions, since createSuggestion has no dedup of its own.
    // Skips any task that already has an identical pending suggestion
    // (same task, plannedFor, same tomorrow value).
    const sugestoesPendentes = await comRetry(() => listSuggestions({ status: "pending" }));
    for (const tarefa of pendentes) {
      const jaTemSugestao = sugestoesPendentes.some(
        (s) => s.taskId === tarefa.id && s.kind === "plannedFor" && s.value === amanha
      );
      if (jaTemSugestao) continue;
      await comRetry(() =>
        createSuggestion({
          taskId: tarefa.id,
          kind: "plannedFor",
          value: amanha,
          rationale: "check-in de noite: tarefa prevista pra hoje continuava pendente no fechamento do dia",
        })
      );
    }

    const textoObs =
      pendentes.length > 0
        ? `check-in de noite: ${pendentes.length} tarefa(s) pendente(s) reprioritizada(s) para amanhã`
        : "check-in de noite: nenhuma tarefa pendente";
    await comRetry(() => registrarObservacao(textoObs, "check-in-noite"));

    await comRetry(() => finishJobRun(id, "ok", textoObs));
    return { status: "ok" };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error" };
  }
}
