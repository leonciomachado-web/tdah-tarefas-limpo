// F1 (30/11/2026): conferência à parte do fuso. O `record` do rust-anything grava
// em UTC; a produção roda em America/Sao_Paulo. Este script chama a MESMA função
// em TS e em Rust (caminho JSON da napi) com os argumentos gravados + datas de
// virada de horário de verão, no fuso do processo (rodar com TZ=America/Sao_Paulo).
// Rust pelo index.cjs da ponte (o mesmo wrapper que o diff usa).
// Relógio: as funções que leem "agora" recebem o mesmo valor? Não: TS usa o
// relógio real e Rust o fixado em pinned.rs; por isso todayCivilDate sem
// argumento fica fora da conta.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { isDeepStrictEqual } from "node:util";
import * as lib from "./ts-original.ts";

const require = createRequire(import.meta.url);
const nat = require("./index.cjs");
const plano = (v: unknown) => JSON.parse(JSON.stringify(v ?? null));

// Marcadores da gravação (README do rust-anything): {"$num":"NaN"}, {"$undefined":true}...
function decodificar(v: unknown): unknown {
  if (Array.isArray(v)) return v.map(decodificar);
  if (v === null || typeof v !== "object") return v;
  const o = v as Record<string, unknown>;
  const k = Object.keys(o);
  if (k.length === 1) {
    const x = o[k[0]];
    switch (k[0]) {
      case "$undefined": return undefined;
      case "$num": return Number(x);
      case "$utf16": return String.fromCharCode(...(x as number[]));
      case "$date": return new Date(x === "Invalid" ? NaN : (x as string));
      case "$bigint": return BigInt(x as string);
      case "$map": return new Map((x as unknown[][]).map(([a, b]) => [decodificar(a), decodificar(b)]));
      case "$set": return new Set((x as unknown[]).map(decodificar));
      case "$bytes": return Uint8Array.from(x as number[]);
      case "$buffer": return Buffer.from(x as number[]);
      case "$object": return Object.fromEntries(Object.entries(x as object).map(([a, b]) => [a, decodificar(b)]));
    }
  }
  return Object.fromEntries(Object.entries(o).map(([a, b]) => [a, decodificar(b)]));
}

const casos = readFileSync(new URL("./cases.jsonl", import.meta.url), "utf8")
  .split("\n").filter(Boolean).map((l) => JSON.parse(l) as { fn: string; args: unknown[] })
  .map((c) => ({ fn: c.fn, args: c.args.map(decodificar) }));
const VIRADAS = ["2018-11-03", "2018-11-04", "2019-02-16", "2019-02-17", "2017-10-14", "2017-10-15",
  "2016-02-20", "2016-02-21", "1990-10-20", "1990-10-21", "2026-11-30", "2026-12-31", "2024-02-28"];
for (const d of VIRADAS) {
  casos.push({ fn: "proximoDiaCivil", args: [d] });
  casos.push({ fn: "isOverdue", args: [d, "2018-11-04"] });
  casos.push({ fn: "shouldDo", args: [d, { frequency: "daily", everyX: 1, startDate: "2018-11-01" }] });
  casos.push({ fn: "shouldDo", args: [d, { frequency: "weekly", everyX: 1, startDate: "2016-02-01", repeatDays: [0, 6] }] });
  casos.push({ fn: "proximasOcorrencias", args: [{ frequency: "daily", everyX: 2, startDate: d }, d, 10] });
}

let iguais = 0, difs = 0, pulados = 0;
const porFn = new Map<string, number>();
const exemplos: string[] = [];
for (const c of casos) {
  const f = (lib as Record<string, unknown>)[c.fn];
  if (typeof f !== "function" || typeof nat[c.fn] !== "function" || (c.fn === "todayCivilDate" && c.args.length === 0)) { pulados++; continue; }
  let esperado: unknown, obtido: unknown;
  try { esperado = { ok: plano((f as (...a: unknown[]) => unknown)(...c.args)) }; } catch (e) { esperado = { erro: (e as Error).constructor.name }; }
  try { obtido = { ok: plano(nat[c.fn](...c.args)) }; } catch (e) { obtido = { erro: (e as Error).constructor.name }; }
  if (isDeepStrictEqual(esperado, obtido)) iguais++;
  else { difs++; porFn.set(c.fn, (porFn.get(c.fn) ?? 0) + 1); if (c.fn !== "decodificarCursor" && exemplos.length < 8) exemplos.push(`${c.fn}(${JSON.stringify(c.args).slice(0, 90)})\n    TS:   ${JSON.stringify(esperado).slice(0, 120)}\n    Rust: ${JSON.stringify(obtido).slice(0, 120)}`); }
}
console.log(`fuso=${Intl.DateTimeFormat().resolvedOptions().timeZone} iguais=${iguais} diferentes=${difs} pulados=${pulados}`);
console.log("diferencas por funcao:", Object.fromEntries(porFn));
for (const e of exemplos) console.log(e);
