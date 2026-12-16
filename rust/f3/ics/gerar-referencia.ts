// Referencia do porte do node-ical: roda parseIcsEventos (TS) sobre casos/*.ics
// e grava referencia.json. Rodar com TZ=America/Sao_Paulo. Nao toca banco nem rede.
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { parseIcsEventos } from "../../../lib/icsCache.ts";

const pasta = new URL("./casos/", import.meta.url);
const saida: Record<string, unknown> = {};
for (const nome of readdirSync(pasta).filter((n) => n.endsWith(".ics")).sort()) {
  try {
    saida[nome] = { eventos: parseIcsEventos(readFileSync(new URL(nome, pasta), "utf-8"), "2026-08-01", "2026-08-31") };
  } catch (e) {
    saida[nome] = { erro: (e as Error).message };
  }
}
writeFileSync(new URL("./referencia.json", import.meta.url), JSON.stringify(saida, null, 1) + "\n");
console.log(JSON.stringify(saida));
