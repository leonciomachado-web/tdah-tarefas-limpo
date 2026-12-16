import { logicalDateForJob, startJobRun, finishJobRun, comRetry, hasSuccessfulRun } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";
import { pendenciasDoDia, montarMensagemCheckinNoiteEnvio, horaLocalHHMM } from "./checkinNoite.ts";
import { getSettings } from "./settings.ts";

export async function runJobCheckinNoiteEnvio(now: Date): Promise<{ status: "ok" | "error" | "skipped_stale" }> {
  const hoje = logicalDateForJob("checkin-noite-envio", now);
  const { id } = await comRetry(() => startJobRun("checkin-noite-envio", hoje));

  try {
    const jaRodouOk = await comRetry(() => hasSuccessfulRun("checkin-noite-envio", hoje));
    if (jaRodouOk) {
      await comRetry(() => finishJobRun(id, "skipped_stale", "já enviado hoje"));
      return { status: "skipped_stale" };
    }

    const settings = await comRetry(() => getSettings());
    if (horaLocalHHMM(now) < settings.workEnd) {
      await comRetry(() => finishJobRun(id, "skipped_stale", `antes do fim do expediente (${settings.workEnd})`));
      return { status: "skipped_stale" };
    }

    const pendencias = await comRetry(() => pendenciasDoDia(hoje));
    const texto = montarMensagemCheckinNoiteEnvio(pendencias);
    if (texto !== null) {
      await enviarNtfy({ titulo: "Tarefas: fechamento do dia", mensagem: texto });
    }

    await comRetry(() => finishJobRun(id, "ok", texto ?? "nada pendente hoje"));
    return { status: "ok" };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error" };
  }
}
