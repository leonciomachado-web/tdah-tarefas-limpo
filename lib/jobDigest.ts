import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";
import { montarDigest } from "./digest.ts";
import { listTasks, listTasksEstagnadas } from "./tasks.ts";
import { bucketOf } from "./bucket.ts";
import { listSuggestions } from "./suggestions.ts";
import { listEmailDigestItems } from "./emailDigest.ts";
import { regraDeTask, shouldDo } from "./recurrence.ts";
import { registrarOcorrencia } from "./ocorrencias.ts";
import { proximoDiaCivil } from "./today.ts";

const HORA_LIMITE_CATCHUP = 12; // past this, a "late" digest no longer serves the morning purpose

function diaAnterior(d: string): string {
  const data = new Date(`${d}T00:00:00`);
  data.setDate(data.getDate() - 1);
  const ano = data.getFullYear();
  const mes = String(data.getMonth() + 1).padStart(2, "0");
  const dia = String(data.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

// Honest backfill (design §4): writes a TaskOcorrencia for every day due
// of every active recurring task, from `desde` through `ateInclusive`.
// Never collapses multiple missed days into 1 (rejected Habitica's
// multiDaysCountAsOneDay); every day due becomes 1 row.
async function backfillOcorrencias(hoje: string, ultimaExecucaoOk: string | null): Promise<void> {
  const ontem = diaAnterior(hoje);
  // desde = the very day of the last successful run, NOT the next day: the
  // normal run never persists a TaskOcorrencia for its own "today" (only
  // backfillOcorrencias writes, and only for days < hoje of that run), so
  // if a recurring task is created/backdated AFTER that day already ran,
  // with a startDate covering that day, its occurrence would never be
  // recorded if we skipped to the next day here. registrarOcorrencia is an
  // idempotent upsert, so reprocessing the day of the last successful run
  // is safe (bug found while running the brief's test; an isolated,
  // mechanical fix).
  const desde = ultimaExecucaoOk ?? ontem;
  if (desde > ontem) return; // nothing to do; already covered through yesterday

  const recorrentesAtivas = (await comRetry(() => listTasks({}))).filter(
    (t) => t.frequency !== null && t.status !== "done"
  );
  for (let d = desde; d <= ontem; d = proximoDiaCivil(d)) {
    for (const t of recorrentesAtivas) {
      const regra = regraDeTask(t);
      if (regra && d >= regra.startDate && shouldDo(d, regra)) {
        await comRetry(() => registrarOcorrencia(t.id, d, { isDue: true }));
      }
    }
  }
}

export async function runJobDigest(now: Date): Promise<{ status: "ok" | "error" | "skipped_stale" }> {
  const hoje = logicalDateForJob("digest", now);
  const { id } = await comRetry(() => startJobRun("digest", hoje));

  // Time cutoff: a "7:30am" digest delivered at 2pm has already missed
  // its purpose (design §6); skips the catch-up without marking it as an
  // error.
  const horaLocal = Number(
    new Intl.DateTimeFormat("en-US", { timeZone: "America/Sao_Paulo", hour: "2-digit", hour12: false }).format(now)
  );
  if (horaLocal >= HORA_LIMITE_CATCHUP) {
    await comRetry(() => finishJobRun(id, "skipped_stale", `corte de horário (${horaLocal}h)`));
    return { status: "skipped_stale" };
  }

  try {
    const anterior = await comRetry(() => getJobRunOkAnterior(hoje));
    await backfillOcorrencias(hoje, anterior?.scheduledFor ?? null);

    const todas = await comRetry(() => listTasks({}));
    const ativas = todas.filter((t) => t.status !== "done");
    const atrasadas = ativas.filter((t) => bucketOf(t, hoje) === "atrasado").length;
    const doDia = ativas.filter((t) => bucketOf(t, hoje) === "hoje").length;

    const recorrentesAtivas = ativas.filter((t) => t.frequency !== null);
    const recorrenciasDevidasHoje = recorrentesAtivas.filter((t) => {
      const regra = regraDeTask(t);
      return regra !== null && shouldDo(hoje, regra);
    }).length;

    const pendentes = await comRetry(() => listSuggestions({ status: "pending" }));
    const estagnadas = await comRetry(() => listTasksEstagnadas(now));
    const emailPendentes = await comRetry(() => listEmailDigestItems({ status: "pendente" }));

    // Only what arrived since the previous digest: the all-time pending total
    // grows without bound and says nothing about today. First run ever: 24h.
    const corteEmail = anterior?.startedAt ?? new Date(now.getTime() - 24 * 60 * 60 * 1000);
    const emailNovos = emailPendentes.filter((e) => e.createdAt > corteEmail);

    const texto = montarDigest({
      atrasadas,
      hoje: doDia,
      recorrenciasDevidasHoje,
      sugestoesPendentes: pendentes.length,
      tarefasEstagnadasCount: estagnadas.length,
      emailDigestPendentes: emailNovos.length,
    });

    if (texto !== null) {
      await enviarNtfy({ titulo: "Tarefas — bom dia", mensagem: texto });
    }

    await comRetry(() => finishJobRun(id, "ok", texto ?? "nada digno de nota hoje"));
    return { status: "ok" };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error" };
  }
}

async function getJobRunOkAnterior(hoje: string): Promise<{ scheduledFor: string; startedAt: Date } | null> {
  const { prisma, initPrisma } = await import("./prisma.ts");
  await initPrisma();
  const anterior = await prisma.jobRun.findFirst({
    where: { jobName: "digest", status: "ok", scheduledFor: { lt: hoje } },
    orderBy: { scheduledFor: "desc" },
  });
  return anterior;
}
