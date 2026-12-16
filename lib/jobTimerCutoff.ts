import { initPrisma } from "./prisma.ts";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import { cortarEntradasVencidas } from "./timeEntries.ts";

export async function runJobTimerCutoff(
  agoraMs: number
): Promise<{ status: "ok" | "error"; entradasCortadas: number }> {
  const hoje = logicalDateForJob("timer-cutoff", new Date(agoraMs));
  const { id } = await comRetry(() => startJobRun("timer-cutoff", hoje));

  try {
    await initPrisma();
    const entradasCortadas = await comRetry(() => cortarEntradasVencidas(new Date(agoraMs)));

    await comRetry(() => finishJobRun(id, "ok", `${entradasCortadas} entrada(s) cortada(s)`));
    return { status: "ok", entradasCortadas };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error", entradasCortadas: 0 };
  }
}
