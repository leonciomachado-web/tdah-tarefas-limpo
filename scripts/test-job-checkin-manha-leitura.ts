import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-checkin-manha-leitura-test.db");

const { startJobRun, finishJobRun } = await import("../lib/jobrun.ts");
const { listObservacoes } = await import("../lib/perfilTdah.ts");
const { runJobCheckinManhaLeitura } = await import("../lib/jobCheckinManhaLeitura.ts");

const fetchOriginal = globalThis.fetch;
process.env.NTFY_URL = "https://ntfy.example.com";

function respostaNdjson(mensagens: Array<{ id: string; event: string; time: number; message?: string }>): string {
  return mensagens.map((m) => JSON.stringify(m)).join("\n") + "\n";
}

// Scenario 1: no send recorded today -> skipped_stale, no observation.
const hoje1 = "2026-08-26";
globalThis.fetch = (async () => ({ ok: true, status: 200, text: async () => "" }) as Response) as typeof fetch;
const r1 = await runJobCheckinManhaLeitura(new Date(`${hoje1}T08:30:00-03:00`));
ok(r1.status === "skipped_stale", "sem envio registrado hoje, skipped_stale");
const obs1 = await listObservacoes({ origem: "check-in-manha" });
ok(obs1.length === 0, "sem envio registrado, nenhuma observação criada");

// Scenario 2: send recorded, response "normal".
const hoje2 = "2026-08-27";
const envio2 = await startJobRun("checkin-manha-envio", hoje2);
await finishJobRun(envio2.id, "ok", "pergunta enviada");
globalThis.fetch = (async () =>
  ({ ok: true, status: 200, text: async () => respostaNdjson([{ id: "m1", event: "message", time: 1000, message: "normal" }]) }) as Response
) as typeof fetch;
const r2 = await runJobCheckinManhaLeitura(new Date(`${hoje2}T08:45:00-03:00`));
ok(r2.status === "ok", "com envio + resposta normal, status ok");
const obs2 = await listObservacoes({ origem: "check-in-manha" });
ok(
  obs2.some((o) => o.texto === "check-in de manhã: modo normal"),
  "resposta 'normal' registrada corretamente"
);

// Scenario 3: send recorded, response "disfuncao" (with accent/case variation),
// mixed in with a non-message event (ignored).
const hoje3 = "2026-08-28";
const envio3 = await startJobRun("checkin-manha-envio", hoje3);
await finishJobRun(envio3.id, "ok", "pergunta enviada");
globalThis.fetch = (async () =>
  ({
    ok: true,
    status: 200,
    text: async () =>
      respostaNdjson([
        { id: "m2", event: "open", time: 999 },
        { id: "m3", event: "message", time: 1500, message: "Disfunção" },
      ]),
  }) as Response
) as typeof fetch;
const r3 = await runJobCheckinManhaLeitura(new Date(`${hoje3}T08:45:00-03:00`));
ok(r3.status === "ok", "com envio + resposta disfuncao, status ok");
const obs3 = await listObservacoes({ origem: "check-in-manha" });
ok(
  obs3.some((o) => o.texto === "check-in de manhã: modo disfuncao"),
  "resposta 'Disfunção' (acento/caixa) reconhecida e registrada como disfuncao"
);

// Scenario 4: send recorded, no recognized response.
const hoje4 = "2026-08-29";
const envio4 = await startJobRun("checkin-manha-envio", hoje4);
await finishJobRun(envio4.id, "ok", "pergunta enviada");
globalThis.fetch = (async () => ({ ok: true, status: 200, text: async () => "" }) as Response) as typeof fetch;
const r4 = await runJobCheckinManhaLeitura(new Date(`${hoje4}T08:45:00-03:00`));
ok(r4.status === "ok", "com envio, sem resposta, status ainda ok");
const obs4 = await listObservacoes({ origem: "check-in-manha" });
ok(
  obs4.some((o) => o.texto === "check-in de manhã: sem resposta reconhecida hoje"),
  "sem resposta reconhecida, observação registra isso explicitamente"
);

// Scenario 5: dedup; runs again on the same day, doesn't duplicate the observation.
const r5 = await runJobCheckinManhaLeitura(new Date(`${hoje4}T09:00:00-03:00`));
ok(r5.status === "skipped_stale", "já rodou ok nesse dia, vira skipped_stale");
const obs5 = await listObservacoes({ origem: "check-in-manha" });
ok(obs5.length === 3, "dedup: não grava observação duplicada (3 dias com envio válido até aqui: 27, 28, 29)");

// Scenario 6: failure reading ntfy -> status error.
const hoje6 = "2026-08-30";
const envio6 = await startJobRun("checkin-manha-envio", hoje6);
await finishJobRun(envio6.id, "ok", "pergunta enviada");
globalThis.fetch = (async () => ({ ok: false, status: 500, text: async () => "" }) as Response) as typeof fetch;
const r6 = await runJobCheckinManhaLeitura(new Date(`${hoje6}T08:45:00-03:00`));
ok(r6.status === "error", "falha ao ler o ntfy vira status error");

// Scenario 7 (branch final review finding): the send ran successfully and then ran
// again (skipped_stale) on the same day; the read has to keep finding the run that
// succeeded, not the most recent one (which could be skipped_stale and would wrongly
// make the read think the question was never sent today).
const hoje7 = "2026-09-01";
const envio7Ok = await startJobRun("checkin-manha-envio", hoje7);
await finishJobRun(envio7Ok.id, "ok", "pergunta enviada");
const envio7StaleDepois = await startJobRun("checkin-manha-envio", hoje7);
await finishJobRun(envio7StaleDepois.id, "skipped_stale", "já enviado hoje");
globalThis.fetch = (async () =>
  ({ ok: true, status: 200, text: async () => respostaNdjson([{ id: "m9", event: "message", time: 2000, message: "normal" }]) }) as Response
) as typeof fetch;
const r7 = await runJobCheckinManhaLeitura(new Date(`${hoje7}T08:45:00-03:00`));
ok(r7.status === "ok", "envio com run ok seguido de run skipped_stale no mesmo dia: leitura ainda funciona (não confunde skipped_stale com pergunta não enviada)");
const obs7 = await listObservacoes({ origem: "check-in-manha" });
ok(
  obs7.some((o) => o.texto === "check-in de manhã: modo normal" && o.id !== undefined),
  "leitura de fato leu e registrou a resposta, usando o run que teve sucesso"
);

globalThis.fetch = fetchOriginal;
report();
