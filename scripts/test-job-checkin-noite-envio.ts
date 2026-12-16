import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-checkin-noite-envio-test.db");

const { createTask } = await import("../lib/tasks.ts");
const { updateSettings } = await import("../lib/settings.ts");
const { runJobCheckinNoiteEnvio } = await import("../lib/jobCheckinNoiteEnvio.ts");

const fetchOriginal = globalThis.fetch;
let ultimoPayload: any = null;
process.env.NTFY_URL = "https://ntfy.example.com";
globalThis.fetch = (async (_url: string, init: RequestInit) => {
  ultimoPayload = JSON.parse(init.body as string);
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

await updateSettings({ workEnd: "18:00" });

// Scenario 1: before the end of the workday -> skipped_stale, no ntfy.
const antesDoFim = new Date("2026-08-26T20:30:00Z"); // 17:30 local (UTC-3)
const r1 = await runJobCheckinNoiteEnvio(antesDoFim);
ok(r1.status === "skipped_stale", "antes do workEnd, skipped_stale");
ok(ultimoPayload === null, "antes do workEnd, não manda ntfy");

// Scenario 2: after the end of the workday, nothing pending -> ok, no ntfy.
const aposFim = new Date("2026-08-26T21:30:00Z"); // 18:30 local
const r2 = await runJobCheckinNoiteEnvio(aposFim);
ok(r2.status === "ok", "sem pendências, status ok mesmo sem mandar nada");
ok(ultimoPayload === null, "sem pendências, não manda ntfy (esconde quando tudo bem)");

// Scenario 3: dedup; already ran ok today, running again doesn't resend even with a new pending item.
await createTask({ title: "pendente criada depois do envio", workspace: "pessoal", plannedFor: "2026-08-26" });
const r3 = await runJobCheckinNoiteEnvio(new Date("2026-08-26T22:00:00Z"));
ok(r3.status === "skipped_stale", "já rodou ok hoje, roda de novo vira skipped_stale");
ok(ultimoPayload === null, "dedup: não reenvia ntfy no mesmo dia");

// Scenario 4: a different day, with something pending -> sends ntfy with just a count (never a title).
await createTask({ title: "SEGREDO nome do cliente", workspace: "pessoal", plannedFor: "2026-08-27" });
const outroDia = new Date("2026-08-27T21:30:00Z"); // 18:30 local, 27/08
const r4 = await runJobCheckinNoiteEnvio(outroDia);
ok(r4.status === "ok", "dia com pendência, status ok");
ok(ultimoPayload !== null, "dia com pendência, manda ntfy");
ok((ultimoPayload.message as string).includes("1 de 1"), "mensagem mostra a contagem certa");
ok(ultimoPayload.title === "Tarefas: fechamento do dia", "título neutro no aviso da noite");
ok(!(ultimoPayload.message as string).includes("SEGREDO"), "mensagem NUNCA inclui título de tarefa (privacidade)");

// Scenario 5: ntfy failure -> status error.
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
await createTask({ title: "outra pendente", workspace: "pessoal", plannedFor: "2026-08-28" });
const r5 = await runJobCheckinNoiteEnvio(new Date("2026-08-28T21:30:00Z"));
ok(r5.status === "error", "falha do ntfy vira status error");

globalThis.fetch = fetchOriginal;
report();
