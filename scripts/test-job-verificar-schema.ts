import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-verificar-schema-test.db");

const { runJobVerificarSchema } = await import("../lib/jobVerificarSchema.ts");
const { getJobRun } = await import("../lib/jobrun.ts");

const fetchOriginal = globalThis.fetch;
process.env.NTFY_URL = "https://ntfy.example.com";

// Scenario 1: schema up to date — no alert, no ntfy call.
let chamouFetch = false;
globalThis.fetch = (async () => {
  chamouFetch = true;
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

const r1 = await runJobVerificarSchema(new Date("2026-08-01T10:00:00-03:00"), async () => ({
  emDia: true,
  saida: "Database schema is up to date!",
}));
ok(r1.status === "ok", "schema em dia — não alerta");
ok(!chamouFetch, "sem drift, não manda ntfy");

// Scenario 2: drift detected — sends ntfy alert and records a readable JobRun.
const r2 = await runJobVerificarSchema(new Date("2026-08-02T10:00:00-03:00"), async () => ({
  emDia: false,
  saida: "The column `main.Task.goalId` does not exist in the current database.",
}));
ok(r2.status === "alerta_enviado", "drift detectado => manda ntfy e registra alerta");
ok(chamouFetch, "chamou o ntfy pra alertar sobre o drift");

const run2 = await getJobRun("verificar-schema", "2026-08-02");
ok(
  run2 !== null && run2.status === "error" && (run2.detail ?? "").includes("goalId"),
  "JobRun registra o alerta com a saída real do prisma migrate status (a UI/Task 10 lê isso)",
);

// Scenario 3: drift AND ntfy fails — still a readable, non-silent alert.
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
const r3 = await runJobVerificarSchema(new Date("2026-08-03T10:00:00-03:00"), async () => ({
  emDia: false,
  saida: "drift detected: 1 migration table oddity",
}));
ok(r3.status === "alerta_falhou", "drift E ntfy falha => alerta_falhou (não silencioso)");

const run3 = await getJobRun("verificar-schema", "2026-08-03");
ok(
  run3 !== null && run3.status === "error" && (run3.detail ?? "").includes("Reenvio por ntfy também falhou"),
  "JobRun registra que o próprio ntfy falhou, não só o drift original",
);

globalThis.fetch = fetchOriginal;
report();
