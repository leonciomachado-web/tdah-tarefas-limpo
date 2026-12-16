import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.jobrun-test.db");

const { logicalDateForJob, startJobRun, finishJobRun, getJobRun, hasSuccessfulRun, comRetry } = await import(
  "../lib/jobrun.ts"
);

const hoje = logicalDateForJob("digest", new Date("2026-08-01T07:30:00-03:00"));
ok(hoje === "2026-08-01", "logicalDateForJob calcula a data civil America/Sao_Paulo");

const { id } = await startJobRun("digest", hoje);
ok(typeof id === "string" && id.length > 0, "startJobRun grava e devolve id");

let run = await getJobRun("digest", hoje);
ok(run !== null && run.status === "error" && run.finishedAt === null, "run recém-iniciado fica status=error/finishedAt=null até finishJobRun (evita falso 'ok' se o processo morrer no meio)");

await finishJobRun(id, "ok", "2 atrasadas, 1 sugestão");
run = await getJobRun("digest", hoje);
ok(run !== null && run.status === "ok" && run.finishedAt !== null, "finishJobRun atualiza status e finishedAt");

ok(await hasSuccessfulRun("digest", hoje), "hasSuccessfulRun true depois de status=ok");
ok(!(await hasSuccessfulRun("backstop", hoje)), "hasSuccessfulRun false pra jobName diferente");
ok(!(await hasSuccessfulRun("digest", "2026-08-02")), "hasSuccessfulRun false pra scheduledFor diferente");

// comRetry: succeeds on the 2nd attempt after simulating SQLITE_BUSY
let chamadas = 0;
const resultado = await comRetry(async () => {
  chamadas++;
  if (chamadas < 2) throw new Error("SQLITE_BUSY: database is locked");
  return "ok-na-segunda";
});
ok(resultado === "ok-na-segunda" && chamadas === 2, "comRetry tenta de novo em erro SQLITE_BUSY e devolve o resultado");

let propagou = false;
try {
  await comRetry(async () => {
    throw new Error("erro real, não é lock");
  });
} catch {
  propagou = true;
}
ok(propagou, "comRetry NÃO retenta erro que não é SQLITE_BUSY — propaga na hora");

const { id: idErro } = await startJobRun("digest", "2026-09-01");
await finishJobRun(idErro, "error", "ntfy falhou de verdade");
const { listAlertasNaoResolvidos } = await import("../lib/jobrun.ts");
const alertas = await listAlertasNaoResolvidos();
ok(alertas.some((a) => a.scheduledFor === "2026-09-01" && a.status === "error"), "listAlertasNaoResolvidos lista linhas com status=error");

// Reviewer finding (F2 branch's final review): an error row already
// "superseded" by a MORE RECENT status=ok row of the SAME jobName can't
// keep showing up forever in the alerts banner; otherwise an error from a
// week ago never disappears, even with every following day ok. Uses
// timestamps relative to the real Date.now() (not fixed 2026 dates) to
// land inside the 2-day window that listAlertasNaoResolvidos applies
// against the process's real clock.
const { prisma } = await import("../lib/prisma.ts");
const agoraReal = Date.now();
const umDiaAtras = new Date(agoraReal - 24 * 60 * 60 * 1000);
const agora = new Date(agoraReal);

// jobName "backstop": error followed by a more recent ok => no longer shows up.
const runErroSuperado = await prisma.jobRun.create({
  data: {
    jobName: "backstop",
    scheduledFor: "2026-09-01",
    startedAt: umDiaAtras,
    finishedAt: umDiaAtras,
    status: "error",
    detail: "erro superado",
  },
});
await prisma.jobRun.create({
  data: {
    jobName: "backstop",
    scheduledFor: "2026-09-02",
    startedAt: agora,
    finishedAt: agora,
    status: "ok",
    detail: "rodou bem no dia seguinte",
  },
});
const alertasApos1 = await listAlertasNaoResolvidos();
ok(
  !alertasApos1.some((a) => a.id === runErroSuperado.id),
  "erro superado por um ok mais recente do MESMO jobName NÃO aparece mais no banner"
);

// jobName "verificacao": the error is the most recent (no ok after it) => keeps showing up.
const runErroAtivo = await prisma.jobRun.create({
  data: {
    jobName: "verificacao",
    scheduledFor: "2026-09-01",
    startedAt: agora,
    finishedAt: agora,
    status: "error",
    detail: "ainda não resolvido",
  },
});
const alertasApos2 = await listAlertasNaoResolvidos();
ok(
  alertasApos2.some((a) => a.id === runErroAtivo.id),
  "erro sem ok mais recente do mesmo jobName CONTINUA aparecendo no banner"
);

// Final review finding (plan 4): a high-frequency job with several
// unsuperseded error rows contributes only 1 line to the banner, not all of them.
for (let i = 0; i < 5; i++) {
  await prisma.jobRun.create({
    data: {
      jobName: "despejo-voz",
      scheduledFor: "2026-09-01",
      startedAt: new Date(agoraReal - (5 - i) * 60 * 1000),
      finishedAt: new Date(agoraReal - (5 - i) * 60 * 1000),
      status: "error",
      detail: `falha ${i}`,
    },
  });
}
const alertasApos3 = await listAlertasNaoResolvidos();
const despejoVozAlertas = alertasApos3.filter((a) => a.jobName === "despejo-voz");
ok(despejoVozAlertas.length === 1, "job de alta frequência com várias linhas de erro não superadas contribui só 1 linha pro banner");

report();
