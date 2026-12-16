import ical from "node-ical";
import { prisma, initPrisma } from "./prisma.ts";
import { assertUrlEhSeguraParaFetch } from "./urlSafety.ts";

const TTL_MIN = 20;
const TIMEOUT_MS = 10_000;
const RESPOSTA_MAX_BYTES = 5 * 1024 * 1024; // a personal ICS shouldn't come anywhere near this

// Reads the body in chunks, cutting off as soon as it passes the limit;
// avoids a huge response (deliberate or not) holding memory unnecessarily.
export async function lerComLimite(resposta: Response, limiteBytes: number): Promise<string> {
  const contentLength = resposta.headers.get("content-length");
  if (contentLength && Number(contentLength) > limiteBytes) {
    throw new Error(`resposta excede o limite de ${limiteBytes} bytes (content-length: ${contentLength})`);
  }
  if (!resposta.body) return await resposta.text();
  const leitor = resposta.body.getReader();
  const pedacos: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await leitor.read();
    if (done) break;
    total += value.byteLength;
    if (total > limiteBytes) {
      await leitor.cancel();
      throw new Error(`resposta excede o limite de ${limiteBytes} bytes`);
    }
    pedacos.push(value);
  }
  return Buffer.concat(pedacos).toString("utf-8");
}

export interface EventoExternoCache {
  inicio: string; // "YYYY-MM-DDTHH:MM", system local time (America/Sao_Paulo on this machine)
  fim: string;
  titulo: string;
}

function paraLocalISO(d: Date): string {
  const ano = d.getFullYear();
  const mes = String(d.getMonth() + 1).padStart(2, "0");
  const dia = String(d.getDate()).padStart(2, "0");
  const h = String(d.getHours()).padStart(2, "0");
  const m = String(d.getMinutes()).padStart(2, "0");
  return `${ano}-${mes}-${dia}T${h}:${m}`;
}

// Pure (given the .ics text); never does I/O. Testable with a literal .ics,
// no network. Events with RRULE are expanded ONLY within the requested
// window (avoids generating infinite recurrence); events without RRULE
// only get included if their start falls inside the window.
export function parseIcsEventos(icsText: string, janelaDe: string, janelaAte: string): EventoExternoCache[] {
  const bruto = ical.sync.parseICS(icsText);
  const de = new Date(`${janelaDe}T00:00:00`);
  const ate = new Date(`${janelaAte}T23:59:59`);
  const resultado: EventoExternoCache[] = [];

  for (const item of Object.values(bruto) as any[]) {
    if (item.type !== "VEVENT") continue;
    const duracaoMs = item.start && item.end ? item.end.getTime() - item.start.getTime() : 30 * 60 * 1000;

    if (item.rrule) {
      const ocorrencias: Date[] = item.rrule.between(de, ate, true);
      for (const inicio of ocorrencias) {
        resultado.push({
          inicio: paraLocalISO(inicio),
          fim: paraLocalISO(new Date(inicio.getTime() + duracaoMs)),
          titulo: item.summary ?? "(sem título)",
        });
      }
    } else if (item.start && item.start >= de && item.start <= ate) {
      resultado.push({
        inicio: paraLocalISO(item.start),
        fim: paraLocalISO(item.end ?? item.start),
        titulo: item.summary ?? "(sem título)",
      });
    }
  }
  return resultado;
}

export async function refetchIcsCache(url: string, janelaDe: string, janelaAte: string): Promise<EventoExternoCache[]> {
  await assertUrlEhSeguraParaFetch(url);
  const resposta = await fetch(url, { signal: AbortSignal.timeout(TIMEOUT_MS) });
  if (!resposta.ok) throw new Error(`GET ${url} respondeu ${resposta.status}`);
  const texto = await lerComLimite(resposta, RESPOSTA_MAX_BYTES);
  return parseIcsEventos(texto, janelaDe, janelaAte);
}

// What goes into `eventosJson`: the events plus the window they were fetched
// for. Rows written before 2026-12 hold a bare array (window unknown); those
// are still accepted until their TTL expires.
interface CacheIcs {
  de: string;
  ate: string;
  eventos: EventoExternoCache[];
}

// FULL replacement on every refetch, never a field-by-field patch (design
// §3.4). With no URL configured, returns empty (not an error; it's the
// normal state before something is configured in Settings/UI, Task 14).
export async function getEventosExternos(janelaDe: string, janelaAte: string): Promise<EventoExternoCache[]> {
  await initPrisma();
  const linha = await prisma.icsCacheExterno.findUnique({ where: { id: 1 } });
  if (!linha || !linha.url) return [];

  const idadeMin = (Date.now() - linha.fetchedAt.getTime()) / 60000;
  if (idadeMin < TTL_MIN) {
    // Fresh is not enough: the cache must also cover the requested window.
    const cache = JSON.parse(linha.eventosJson) as CacheIcs | EventoExternoCache[];
    if (Array.isArray(cache)) return cache;
    if (cache.de <= janelaDe && janelaAte <= cache.ate) return cache.eventos;
  }

  const eventos = await refetchIcsCache(linha.url, janelaDe, janelaAte);
  await prisma.icsCacheExterno.update({
    where: { id: 1 },
    data: { fetchedAt: new Date(), eventosJson: JSON.stringify({ de: janelaDe, ate: janelaAte, eventos }) },
  });
  return eventos;
}

export async function setIcsUrl(url: string): Promise<void> {
  await assertUrlEhSeguraParaFetch(url);
  await initPrisma();
  await prisma.icsCacheExterno.upsert({
    where: { id: 1 },
    update: { url, fetchedAt: new Date(0), eventosJson: "[]" },
    create: { id: 1, url, fetchedAt: new Date(0), eventosJson: "[]" },
  });
}
