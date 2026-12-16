import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-verificar-test.db");

const { startJobRun, finishJobRun } = await import("../lib/jobrun.ts");
const { runJobVerificarDigest } = await import("../lib/jobVerificarDigest.ts");

const fetchOriginal = globalThis.fetch;
process.env.NTFY_URL = "https://ntfy.example.com";

// Scenario 1: today's digest already ran ok; verification does nothing, no alert.
let chamouFetch = false;
globalThis.fetch = (async () => {
  chamouFetch = true;
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

const { id } = await startJobRun("digest", "2026-08-01");
await finishJobRun(id, "ok", "tudo certo");
const r1 = await runJobVerificarDigest(new Date("2026-08-01T08:30:00-03:00"));
ok(r1.status === "ok", "digest já rodou ok — verificação não alerta");
ok(!chamouFetch, "sem falha real, não manda nenhum ntfy de alerta");

// Scenario 2: today's digest is MISSING; resends once via ntfy (succeeds).
const r2 = await runJobVerificarDigest(new Date("2026-08-02T08:30:00-03:00"));
ok(r2.status === "alerta_enviado", "digest ausente => tenta reenviar e consegue");
ok(chamouFetch, "chamou o ntfy pra alertar sobre o digest ausente");

// Scenario 3: digest missing AND ntfy fails; records an alert for the UI to show (JobRun with status=error and a readable detail).
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
const r3 = await runJobVerificarDigest(new Date("2026-08-03T08:30:00-03:00"));
ok(r3.status === "alerta_falhou", "digest ausente E ntfy falha => alerta_falhou (não silencioso)");

const { getJobRun } = await import("../lib/jobrun.ts");
const runVerificacao = await getJobRun("verificacao", "2026-08-03");
ok(
  runVerificacao !== null && runVerificacao.status === "error" && (runVerificacao.detail ?? "").length > 0,
  "JobRun da verificação registra o alerta com detail legível — é isso que a UI (Task 10) lê"
);

globalThis.fetch = fetchOriginal;
report();
