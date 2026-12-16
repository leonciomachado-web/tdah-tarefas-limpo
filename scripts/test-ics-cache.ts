import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.ics-cache-test.db");

const { parseIcsEventos, getEventosExternos, setIcsUrl } = await import("../lib/icsCache.ts");

const ICS_SIMPLES = `BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//teste//teste//PT
BEGIN:VEVENT
UID:evento-simples@example.com
SUMMARY:Reunião com cliente
DTSTART:20260803T140000Z
DTEND:20260803T150000Z
END:VEVENT
END:VCALENDAR
`;

const eventos = parseIcsEventos(ICS_SIMPLES, "2026-08-01", "2026-08-31");
ok(eventos.length === 1, "parseIcsEventos extrai 1 VEVENT simples (sem RRULE)");
ok(eventos[0].titulo === "Reunião com cliente", "título extraído");
ok(typeof eventos[0].inicio === "string" && eventos[0].inicio.startsWith("2026-08-03"), "início extraído no dia certo");

const ICS_RECORRENTE = `BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//teste//teste//PT
BEGIN:VEVENT
UID:evento-semanal@example.com
SUMMARY:Reunião semanal
DTSTART:20260803T090000Z
DTEND:20260803T093000Z
RRULE:FREQ=WEEKLY;COUNT=4
END:VEVENT
END:VCALENDAR
`;

const expandidos = parseIcsEventos(ICS_RECORRENTE, "2026-08-01", "2026-08-31");
ok(expandidos.length === 4, "evento com RRULE semanal é expandido em 4 ocorrências dentro da janela");

const foraDaJanela = parseIcsEventos(ICS_SIMPLES, "2026-09-01", "2026-09-30");
ok(foraDaJanela.length === 0, "evento fora da janela pedida não aparece");

// Cache: with no URL configured, returns empty without throwing.
const semUrl = await getEventosExternos("2026-08-01", "2026-08-31");
ok(Array.isArray(semUrl) && semUrl.length === 0, "sem URL configurada, getEventosExternos devolve array vazio");

await setIcsUrl("https://example.com/cal.ics");
const { prisma } = await import("../lib/prisma.ts");
const linha = await prisma.icsCacheExterno.findUnique({ where: { id: 1 } });
ok(linha !== null && linha.url === "https://example.com/cal.ics", "setIcsUrl grava a URL na linha única");
ok(linha!.fetchedAt.getTime() === 0, "setIcsUrl zera fetchedAt (época) pra forçar refetch na próxima leitura");

// Audit 2026-12-04, debt 1: the 20 min cache ignored the requested window.
const vevento = (uid: string, titulo: string, dia: string) =>
  `BEGIN:VEVENT\nUID:${uid}@example.com\nSUMMARY:${titulo}\nDTSTART:${dia}T150000Z\nDTEND:${dia}T160000Z\nEND:VEVENT\n`;
const ICS_DOIS_MESES = `BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:-//teste//teste//PT\n${vevento("ago", "agosto", "20260810")}${vevento("set", "setembro", "20260910")}END:VCALENDAR\n`;
let buscas = 0;
const fetchOriginal = globalThis.fetch;
globalThis.fetch = (async () => {
  buscas++;
  return new Response(ICS_DOIS_MESES);
}) as unknown as typeof fetch;
const titulos = async (de: string, ate: string) => (await getEventosExternos(de, ate)).map((e) => e.titulo).join(",");

ok((await titulos("2026-08-01", "2026-08-31")) === "agosto" && buscas === 1, "primeira janela busca o calendário");
ok((await titulos("2026-09-01", "2026-09-30")) === "setembro", "outra janela dentro do TTL devolve os eventos DELA, não os da anterior");
ok(buscas === 2, "janela não coberta pelo cache força nova busca");
ok((await titulos("2026-09-08", "2026-09-14")) === "setembro" && buscas === 2, "janela contida na do cache usa o cache, sem buscar");

// A row written before this change (bare array, window unknown) is still served until the TTL expires.
await prisma.icsCacheExterno.update({
  where: { id: 1 },
  data: { fetchedAt: new Date(), eventosJson: JSON.stringify([{ inicio: "2026-08-10T12:00", fim: "2026-08-10T13:00", titulo: "antigo" }]) },
});
ok((await titulos("2026-08-01", "2026-08-31")) === "antigo" && buscas === 2, "cache no formato antigo (lista) continua aceito dentro do TTL");
globalThis.fetch = fetchOriginal;

report();
