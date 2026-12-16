import { logicalDateForJob, startJobRun, finishJobRun, comRetry, hasSuccessfulRun } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";
import { horaLocalHHMM } from "./checkinNoite.ts";
import { getSettings } from "./settings.ts";

export async function runJobCheckinManhaEnvio(now: Date): Promise<{ status: "ok" | "error" | "skipped_stale" }> {
  const hoje = logicalDateForJob("checkin-manha-envio", now);
  const { id } = await comRetry(() => startJobRun("checkin-manha-envio", hoje));

  try {
    const jaRodouOk = await comRetry(() => hasSuccessfulRun("checkin-manha-envio", hoje));
    if (jaRodouOk) {
      await comRetry(() => finishJobRun(id, "skipped_stale", "já enviado hoje"));
      return { status: "skipped_stale" };
    }

    const settings = await comRetry(() => getSettings());
    if (horaLocalHHMM(now) < settings.workStart) {
      await comRetry(() => finishJobRun(id, "skipped_stale", `antes do início do expediente (${settings.workStart})`));
      return { status: "skipped_stale" };
    }

    await enviarNtfy({
      titulo: "Tarefas: como está hoje?",
      mensagem: "Modo normal ou disfunção hoje? Responda só com uma palavra: normal ou disfuncao. No app: abra o tópico e toque no botão de enviar. Prazo 09:50.",
    });

    await comRetry(() => finishJobRun(id, "ok", "pergunta enviada"));
    return { status: "ok" };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error" };
  }
}
