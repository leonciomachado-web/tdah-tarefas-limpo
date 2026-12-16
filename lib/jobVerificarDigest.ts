import { logicalDateForJob, startJobRun, finishJobRun, hasSuccessfulRun, comRetry } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";

// Same logicalDateForJob used by the digest job; the central lesson from
// the design (§2): never two independent calculations of "what day is today".
export async function runJobVerificarDigest(
  now: Date,
  _toleranciaMin = 60
): Promise<{ status: "ok" | "alerta_enviado" | "alerta_falhou" }> {
  const hoje = logicalDateForJob("verificacao", now);
  const { id } = await comRetry(() => startJobRun("verificacao", hoje));

  const digestRodouOk = await comRetry(() => hasSuccessfulRun("digest", hoje));
  if (digestRodouOk) {
    await comRetry(() => finishJobRun(id, "ok", "digest do dia confirmado"));
    return { status: "ok" };
  }

  // Digest missing/errored beyond tolerance: 2-tier escalation (design §6):
  // resend once; if it fails again, a readable alert shows in the UI via
  // JobRun.status="error" (Task 10 reads this row, no new channel needed).
  const mensagemAlerta = `Alerta: o digest de ${hoje} não foi confirmado.`;

  let ntfyOk = true;
  let erroNtfy: string | undefined;
  try {
    await comRetry(() => enviarNtfy({ titulo: "Tarefas — atenção", mensagem: mensagemAlerta, prioridade: 4 }));
  } catch (err) {
    ntfyOk = false;
    erroNtfy = err instanceof Error ? err.message : String(err);
  }

  if (ntfyOk) {
    await comRetry(() => finishJobRun(id, "error", mensagemAlerta));
    return { status: "alerta_enviado" };
  }

  await comRetry(() => finishJobRun(id, "error", `${mensagemAlerta} Reenvio por ntfy também falhou: ${erroNtfy}`));
  return { status: "alerta_falhou" };
}
