import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-checkin-manha-envio-test.db");

const { updateSettings } = await import("../lib/settings.ts");
const { runJobCheckinManhaEnvio } = await import("../lib/jobCheckinManhaEnvio.ts");

const fetchOriginal = globalThis.fetch;
let ultimoPayload: any = null;
process.env.NTFY_URL = "https://ntfy.example.com";
globalThis.fetch = (async (_url: string, init: RequestInit) => {
  ultimoPayload = JSON.parse(init.body as string);
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

await updateSettings({ workStart: "09:00" });

// Scenario 1: before the workday starts -> skipped_stale, no ntfy.
const antesDoInicio = new Date("2026-08-26T11:30:00Z"); // 08:30 local (UTC-3)
const r1 = await runJobCheckinManhaEnvio(antesDoInicio);
ok(r1.status === "skipped_stale", "antes do workStart, skipped_stale");
ok(ultimoPayload === null, "antes do workStart, não manda ntfy");

// Scenario 2: at/after the workday starts -> ok, ntfy sent with the fixed question.
const aposInicio = new Date("2026-08-26T12:30:00Z"); // 09:30 local
const r2 = await runJobCheckinManhaEnvio(aposInicio);
ok(r2.status === "ok", "após o workStart, status ok");
ok(ultimoPayload !== null, "após o workStart, manda ntfy");
ok(
  ultimoPayload.message === "Modo normal ou disfunção hoje? Responda só com uma palavra: normal ou disfuncao. No app: abra o tópico e toque no botão de enviar. Prazo 09:50.",
  "mensagem é a pergunta fixa, sem conteúdo de tarefa nenhum"
);
ok(ultimoPayload.title === "Tarefas: como está hoje?", "título diferente do digest das 07:30");

// Scenario 3: dedup; already ran ok today, running again doesn't resend.
ultimoPayload = null;
const r3 = await runJobCheckinManhaEnvio(new Date("2026-08-26T13:00:00Z"));
ok(r3.status === "skipped_stale", "já rodou ok hoje, roda de novo vira skipped_stale");
ok(ultimoPayload === null, "dedup: não reenvia ntfy no mesmo dia");

// Scenario 4: ntfy failure -> status error.
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
const outroDia = new Date("2026-08-27T12:30:00Z"); // 09:30 local, 27/08
const r4 = await runJobCheckinManhaEnvio(outroDia);
ok(r4.status === "error", "falha do ntfy vira status error");

globalThis.fetch = fetchOriginal;
report();
