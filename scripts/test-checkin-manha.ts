import { ok, report } from "./test-helpers.ts";

const { interpretarRespostaCheckinManha } = await import("../lib/checkinManha.ts");
const { lerMensagensNtfy } = await import("../lib/ntfy.ts");

// --- interpretarRespostaCheckinManha ---

ok(interpretarRespostaCheckinManha("normal") === "normal", "reconhece 'normal' exato");
ok(interpretarRespostaCheckinManha("Normal") === "normal", "reconhece 'Normal' com maiúscula");
ok(interpretarRespostaCheckinManha("  NORMAL  ") === "normal", "reconhece com espaço e caixa alta");
ok(interpretarRespostaCheckinManha("disfuncao") === "disfuncao", "reconhece 'disfuncao' sem acento");
ok(interpretarRespostaCheckinManha("disfunção") === "disfuncao", "reconhece 'disfunção' com acento");
ok(interpretarRespostaCheckinManha("Disfunção") === "disfuncao", "reconhece com acento e maiúscula");
ok(interpretarRespostaCheckinManha("talvez") === null, "texto não reconhecido devolve null, nunca adivinha");
ok(interpretarRespostaCheckinManha("") === null, "texto vazio devolve null");
ok(
  interpretarRespostaCheckinManha("Modo normal ou disfunção hoje? Responda só com uma palavra: normal ou disfuncao. No app: abra o tópico e toque no botão de enviar. Prazo 09:50.") === null,
  "a pergunta do próprio job (que contém a palavra 'normal') não é confundida com uma resposta"
);

// --- lerMensagensNtfy ---

const fetchOriginal = globalThis.fetch;

delete process.env.NTFY_URL;
let lancouSemUrl = false;
try {
  await lerMensagensNtfy(1000);
} catch {
  lancouSemUrl = true;
}
ok(lancouSemUrl, "sem NTFY_URL configurada, lerMensagensNtfy lança (não fica em silêncio)");

process.env.NTFY_URL = "https://ntfy.example.com";
let urlChamada: string | null = null;
globalThis.fetch = (async (url: string) => {
  urlChamada = url;
  const corpo =
    JSON.stringify({ id: "a1", event: "open", time: 100 }) +
    "\n" +
    JSON.stringify({ id: "a2", event: "message", time: 1500, message: "disfuncao" }) +
    "\n";
  return { ok: true, status: 200, text: async () => corpo } as Response;
}) as typeof fetch;

const mensagens = await lerMensagensNtfy(1000);
ok(urlChamada !== null && (urlChamada as string).includes("since=1000"), "lerMensagensNtfy usa o parâmetro since correto na URL");
ok(mensagens.length === 1, "lerMensagensNtfy filtra eventos que não são 'message' (ignora 'open'/keepalive)");
ok(
  mensagens[0].id === "a2" && mensagens[0].texto === "disfuncao" && mensagens[0].timestampSegundos === 1500,
  "lerMensagensNtfy mapeia id/texto/timestamp corretamente"
);

globalThis.fetch = (async () => ({ ok: false, status: 500, text: async () => "" }) as Response) as typeof fetch;
let lancouOn500 = false;
try {
  await lerMensagensNtfy(1000);
} catch {
  lancouOn500 = true;
}
ok(lancouOn500, "resposta HTTP não-ok faz lerMensagensNtfy lançar");

globalThis.fetch = (async () => {
  throw new Error("network down");
}) as unknown as typeof fetch;
let propagouErroRede = false;
try {
  await lerMensagensNtfy(1000);
} catch {
  propagouErroRede = true;
}
ok(propagouErroRede, "erro de rede do fetch propaga, não é engolido");

globalThis.fetch = fetchOriginal;
report();
