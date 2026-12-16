import { ok, report } from "./test-helpers.ts";
import { enviarNtfy, topicoAlerta, topicoAlertaEhPublicoPadrao } from "../lib/ntfy.ts";

const fetchOriginal = globalThis.fetch;

// No NTFY_URL configured — should throw, never fail silently.
delete process.env.NTFY_URL;
let lancouSemUrl = false;
try {
  await enviarNtfy({ titulo: "t", mensagem: "m" });
} catch {
  lancouSemUrl = true;
}
ok(lancouSemUrl, "sem NTFY_URL configurada, enviarNtfy lança (não fica em silêncio)");

// Success — fetch stub that checks the payload.
process.env.NTFY_URL = "https://ntfy.example.com";
let payloadRecebido: any = null;
globalThis.fetch = (async (_url: string, init: RequestInit) => {
  payloadRecebido = JSON.parse(init.body as string);
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

await enviarNtfy({ titulo: "Digest", mensagem: "Atrasadas: 2." });
ok(payloadRecebido.title === "Digest" && payloadRecebido.message === "Atrasadas: 2.", "enviarNtfy monta o payload certo");
ok(payloadRecebido.topic === "tarefas-digest", "topico fixo do projeto (default, sem NTFY_TOPIC)");

// Tópico do alerta (prazo fatal / aprovação): padrão público, ou o nome privado de NTFY_TOPICO_PRAZO.
delete process.env.NTFY_TOPICO_PRAZO;
ok(topicoAlerta() === "tarefas-prazo-fatal" && topicoAlertaEhPublicoPadrao(), "sem NTFY_TOPICO_PRAZO, usa o padrão público e avisa");
process.env.NTFY_TOPICO_PRAZO = "tarefas-privado-teste-abc123";
ok(topicoAlerta() === "tarefas-privado-teste-abc123" && !topicoAlertaEhPublicoPadrao(), "com NTFY_TOPICO_PRAZO válido, usa o tópico privado");
process.env.NTFY_TOPICO_PRAZO = "../nome estranho";
ok(topicoAlerta() === "tarefas-prazo-fatal", "nome inválido (path/espaço) cai no padrão, nunca vira path estranho");
delete process.env.NTFY_TOPICO_PRAZO;

// HTTP failure — should throw (never just log).
globalThis.fetch = (async () => ({ ok: false, status: 500 })) as unknown as typeof fetch;
let lancouOn500 = false;
try {
  await enviarNtfy({ titulo: "t", mensagem: "m" });
} catch {
  lancouOn500 = true;
}
ok(lancouOn500, "resposta HTTP não-ok faz enviarNtfy lançar");

// Network failure (fetch rejects) — should propagate, not swallow.
globalThis.fetch = (async () => {
  throw new Error("network down");
}) as unknown as typeof fetch;
let propagouErroRede = false;
try {
  await enviarNtfy({ titulo: "t", mensagem: "m" });
} catch {
  propagouErroRede = true;
}
ok(propagouErroRede, "erro de rede do fetch propaga, não é engolido");

globalThis.fetch = fetchOriginal;
report();
