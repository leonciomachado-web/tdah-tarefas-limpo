import { writeFileSync, renameSync, unlinkSync, statSync } from "node:fs";
import path from "node:path";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import {
  resolverPastas,
  garantirPastas,
  listarAudiosPendentes,
  arquivarTranscricoesAntigas,
  caminhoSemColisao,
} from "./despejoVoz.ts";
import { transcreverAudio, executarTranscricaoReal, type ExecutorTranscricao } from "./transcricao.ts";
import { registrarObservacao } from "./perfilTdah.ts";

export interface ResultadoJobDespejoVoz {
  status: "ok" | "error";
  transcritos: number;
  falharam: number;
  arquivados: number;
}

const LOCK_ABANDONADO_MS = 60 * 60 * 1000;

// Finding from the fix's review: acquiring the lock involves two cases
// beyond the happy path. (1) If the lock already exists but is recent,
// another run really is in progress, give up. (2) If the lock exists but
// is too old (process killed, Windows ExecutionTimeLimit, a reboot
// mid-job), it would never have been released in the finally; treat it
// as abandoned and take over the lock ourselves, once.
function adquirirLock(lockPath: string): boolean {
  try {
    writeFileSync(lockPath, String(process.pid), { flag: "wx" });
    return true;
  } catch (err) {
    if ((err as NodeJS.ErrnoException).code !== "EEXIST") throw err;
  }
  try {
    const idadeMs = Date.now() - statSync(lockPath).mtimeMs;
    if (idadeMs < LOCK_ABANDONADO_MS) return false;
    unlinkSync(lockPath);
    writeFileSync(lockPath, String(process.pid), { flag: "wx" });
    return true;
  } catch {
    return false;
  }
}

// No hasSuccessfulRun/daily dedup on purpose (unlike the plan 2/3 jobs):
// this job processes whatever is in `entrada/` on every run, and
// idempotency comes from the file itself leaving that folder once
// processed, not from a civil-day lock.
export async function runJobDespejoVoz(
  now: Date,
  executor: ExecutorTranscricao = executarTranscricaoReal
): Promise<ResultadoJobDespejoVoz> {
  const hoje = logicalDateForJob("despejo-voz", now);
  const { id } = await comRetry(() => startJobRun("despejo-voz", hoje));

  const base = process.env.DESPEJO_VOZ_PASTA_BASE;
  if (!base) {
    await comRetry(() => finishJobRun(id, "error", "DESPEJO_VOZ_PASTA_BASE não configurada"));
    return { status: "error", transcritos: 0, falharam: 0, arquivados: 0 };
  }

  let lockPath: string | null = null;
  try {
    // Ensures the folders exist BEFORE trying the lock (finding from
    // the fix's review: in the old order, a base folder that didn't
    // exist yet made the lock's writeFileSync fail with ENOENT, and that
    // error fell into the same "lock busy" catch, reporting "ok"
    // forever without ever processing anything).
    const pastas = resolverPastas(base);
    garantirPastas(pastas);

    // Simple file-based lock (finding from the final review: with no
    // lock at all, two overlapping runs of the same job, plausible
    // since this job has no daily dedup and runs frequently, would
    // process the same audio twice and race over the same rename).
    lockPath = path.join(base, ".despejo-voz.lock");
    if (!adquirirLock(lockPath)) {
      lockPath = null; // not ours, the finally shouldn't try to release it
      await comRetry(() => finishJobRun(id, "ok", "outra execução já em andamento (lock ativo), pulando esta passada"));
      return { status: "ok", transcritos: 0, falharam: 0, arquivados: 0 };
    }

    let transcritos = 0;
    let falharam = 0;
    let primeiroErro: string | null = null;

    for (const caminhoAudio of listarAudiosPendentes(pastas.entrada)) {
      const nomeArquivo = path.basename(caminhoAudio);
      const nomeBase = path.basename(caminhoAudio, path.extname(caminhoAudio));
      try {
        const texto = await transcreverAudio(caminhoAudio, executor);
        const destinoTexto = caminhoSemColisao(path.join(pastas.pendentes, `${nomeBase}.txt`));
        writeFileSync(destinoTexto, texto, "utf-8");
        const destinoAudio = caminhoSemColisao(path.join(pastas.processadosAudio, nomeArquivo));
        renameSync(caminhoAudio, destinoAudio);
        transcritos++;
      } catch (err) {
        const mensagem = err instanceof Error ? err.message : String(err);
        if (primeiroErro === null) primeiroErro = `${nomeArquivo}: ${mensagem}`;
        console.error(`despejo-voz: falha ao processar ${nomeArquivo}: ${mensagem}`);
        try {
          const destinoFalha = caminhoSemColisao(path.join(pastas.falhou, nomeArquivo));
          renameSync(caminhoAudio, destinoFalha);
        } catch {
          // the file may already have been moved/removed by another
          // concurrent run; doesn't stop processing the rest.
        }
        falharam++;
      }
    }

    const arquivados = arquivarTranscricoesAntigas(pastas.pendentes, pastas.processadosTexto, now.getTime()).length;

    if (transcritos > 0) {
      await comRetry(() =>
        registrarObservacao(`despejo de voz: ${transcritos} áudio(s) transcrito(s)`, "despejo-voz")
      );
    }

    const detalhe =
      `${transcritos} transcrito(s), ${falharam} falharam, ${arquivados} arquivo(s) de texto arquivado(s)` +
      (primeiroErro !== null ? ` (1º erro: ${primeiroErro})` : "");
    await comRetry(() => finishJobRun(id, "ok", detalhe));
    return { status: "ok", transcritos, falharam, arquivados };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error", transcritos: 0, falharam: 0, arquivados: 0 };
  } finally {
    if (lockPath) {
      try {
        unlinkSync(lockPath);
      } catch {
        // the lock may already have been removed; nothing to do.
      }
    }
  }
}
