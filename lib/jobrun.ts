import { prisma, initPrisma } from "./prisma.ts";
import { todayCivilDate } from "./today.ts";

export type JobName =
  | "digest"
  | "backstop"
  | "verificacao"
  | "timer-cutoff"
  | "checkin-noite-envio"
  | "checkin-noite-fechamento"
  | "checkin-manha-envio"
  | "checkin-manha-leitura"
  | "despejo-voz"
  | "verificar-schema"
  | "vigia-waiting"
  | "sessoes-varredura";
export type JobStatus = "ok" | "error" | "skipped_stale";

export interface JobRun {
  id: string;
  jobName: string;
  scheduledFor: string;
  startedAt: Date;
  finishedAt: Date | null;
  status: string;
  detail: string | null;
}

// The ONE "what day is today" function for scheduled jobs (design §2/§6);
// never recalculate anywhere else. `_jobName` doesn't change the
// calculation today (all jobs share the same civil-day rollover), but it
// stays as a parameter to make explicit that this is WHERE a per-job
// offset would go if one is ever needed; never duplicating the
// calculation at the call site.
export function logicalDateForJob(_jobName: JobName, now: Date = new Date()): string {
  return todayCivilDate(now);
}

export async function startJobRun(jobName: JobName, scheduledFor: string): Promise<{ id: string }> {
  await initPrisma();
  const run = await prisma.jobRun.create({
    data: { jobName, scheduledFor, startedAt: new Date(), status: "error", detail: "em andamento" },
  });
  return { id: run.id };
}

export async function finishJobRun(id: string, status: JobStatus, detail?: string): Promise<void> {
  await initPrisma();
  await prisma.jobRun.update({
    where: { id },
    data: { finishedAt: new Date(), status, detail: detail ?? null },
  });
}

export async function getJobRun(jobName: JobName, scheduledFor: string): Promise<JobRun | null> {
  await initPrisma();
  return prisma.jobRun.findFirst({
    where: { jobName, scheduledFor },
    orderBy: { startedAt: "desc" },
  });
}

export async function hasSuccessfulRun(jobName: JobName, scheduledFor: string): Promise<boolean> {
  await initPrisma();
  const run = await prisma.jobRun.findFirst({ where: { jobName, scheduledFor, status: "ok" } });
  return run !== null;
}

// Finds the "ok"-status run for a (jobName, scheduledFor), not just the
// most recent one of any status (finding from the branch's final review,
// plan 3: getJobRun returns the most recent run of any status, and a
// dedup like checkin-manha-envio's writes a new "skipped_stale" row on
// every re-run; a consumer that needs to know WHEN the successful run
// happened, not just WHETHER it happened, has to use this function, not
// getJobRun).
export async function getSuccessfulJobRun(jobName: JobName, scheduledFor: string): Promise<JobRun | null> {
  await initPrisma();
  return prisma.jobRun.findFirst({
    where: { jobName, scheduledFor, status: "ok" },
    orderBy: { startedAt: "asc" },
  });
}

// One alert per jobName (finding from the branch's final review, plan
// 4): it used to take the 20 most recent error rows from ANY jobName and
// filter out the superseded ones; a high-frequency job with no daily
// dedup (like despejo-voz) could write hundreds of error rows the same
// day and sweep the whole banner, hiding real alerts from other jobs.
// Now, for each distinct jobName in the window, it takes only the most
// recent error not yet superseded by a more recent "ok" of the same job;
// at most 1 row per job, no matter how many times it failed.
export async function listAlertasNaoResolvidos(): Promise<JobRun[]> {
  await initPrisma();
  const doisDiasAtras = new Date(Date.now() - 2 * 24 * 60 * 60 * 1000);

  const jobs = await prisma.jobRun.findMany({
    where: { startedAt: { gte: doisDiasAtras } },
    distinct: ["jobName"],
    select: { jobName: true },
  });

  const naoSuperados: JobRun[] = [];
  for (const { jobName } of jobs) {
    const ultimoErro = await prisma.jobRun.findFirst({
      where: { jobName, status: "error", startedAt: { gte: doisDiasAtras } },
      orderBy: { startedAt: "desc" },
    });
    if (!ultimoErro) continue;
    const okMaisRecente = await prisma.jobRun.findFirst({
      where: { jobName, status: "ok", startedAt: { gt: ultimoErro.startedAt } },
    });
    if (!okMaisRecente) naoSuperados.push(ultimoErro);
  }
  naoSuperados.sort((a, b) => b.startedAt.getTime() - a.startedAt.getTime());
  return naoSuperados;
}

// Retries on SQLITE_BUSY (a transient lock; e.g. the Next server saving
// at the exact second the job fires), never on any other error type: a
// real error (bug, ntfy down) has to propagate immediately to become a
// real JobRun.status="error", not get masked behind 2 retries that
// wouldn't have helped anyway.
export async function comRetry<T>(fn: () => Promise<T>, tentativas = 2): Promise<T> {
  let ultimoErro: unknown;
  for (let i = 0; i <= tentativas; i++) {
    try {
      return await fn();
    } catch (err) {
      ultimoErro = err;
      const msg = err instanceof Error ? err.message : String(err);
      if (!msg.includes("SQLITE_BUSY") || i === tentativas) throw err;
      await new Promise((r) => setTimeout(r, 200 * (i + 1)));
    }
  }
  throw ultimoErro;
}
