import { logicalDateForJob, startJobRun, finishJobRun, comRetry, hasSuccessfulRun, getSuccessfulJobRun } from "./jobrun.ts";
import { lerMensagensNtfy } from "./ntfy.ts";
import { interpretarRespostaCheckinManha } from "./checkinManha.ts";
import { registrarObservacao } from "./perfilTdah.ts";

export async function runJobCheckinManhaLeitura(now: Date): Promise<{ status: "ok" | "error" | "skipped_stale" }> {
  const hoje = logicalDateForJob("checkin-manha-leitura", now);
  const { id } = await comRetry(() => startJobRun("checkin-manha-leitura", hoje));

  try {
    const jaRodouOk = await comRetry(() => hasSuccessfulRun("checkin-manha-leitura", hoje));
    if (jaRodouOk) {
      await comRetry(() => finishJobRun(id, "skipped_stale", "já lido hoje"));
      return { status: "skipped_stale" };
    }

    const envio = await comRetry(() => getSuccessfulJobRun("checkin-manha-envio", hoje));
    if (envio === null) {
      await comRetry(() => finishJobRun(id, "skipped_stale", "pergunta de hoje ainda não foi enviada"));
      return { status: "skipped_stale" };
    }

    const desdeSegundos = Math.floor(envio.startedAt.getTime() / 1000);
    const mensagens = await comRetry(() => lerMensagensNtfy(desdeSegundos));

    let modo: "normal" | "disfuncao" | null = null;
    for (const msg of mensagens) {
      const interpretado = interpretarRespostaCheckinManha(msg.texto);
      if (interpretado !== null) {
        modo = interpretado;
        break;
      }
    }

    // The exact text "check-in de manhã: modo disfuncao" is read literally by
    // E:\work\_sistema\rotinas\prompts\checkin-manha-disfuncao.md (outside
    // this repo, not traceable by grep or by test); any change to this
    // text needs to be mirrored there too.
    const textoObs =
      modo === null ? "check-in de manhã: sem resposta reconhecida hoje" : `check-in de manhã: modo ${modo}`;
    await comRetry(() => registrarObservacao(textoObs, "check-in-manha"));

    await comRetry(() => finishJobRun(id, "ok", textoObs));
    return { status: "ok" };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error" };
  }
}
