// Gera rust/f3/capacidade-casos.json: capacidadeMin (lib/capacity.ts) calculada pelo próprio TS.
// O teste `port::texto::testes::capacidade_min_igual_ao_ts` (rust/tarefas-nucleo) lê o arquivo e compara.
//   node rust/f3/capacidade-casos.mjs
// lib/capacity.ts é importado de verdade (o Node 24 tira os tipos). Casos à mão + sorteados (semente fixa).
// Transporte: o JSON não tem undefined, NaN, Infinity nem -0. Eles viajam como
// {"$undefined":true} e {"$num":"NaN"|"Infinity"|"-Infinity"|"-0"}, o mesmo formato de js.rs.
// "r" é o número devolvido (mesma codificação) ou {"erro":true} quando o TS lança.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "..", "..");
const { capacidadeMin } = await import(pathToFileURL(path.join(raiz, "lib", "capacity.ts")).href);

const AUSENTE = Symbol("ausente"); // propriedade que nem existe no objeto
const U = undefined; // propriedade presente com valor undefined

// Sorteio com semente (mulberry32).
let s = 20261202;
const rnd = () => {
  s = (s + 0x6d2b79f5) | 0;
  let t = Math.imul(s ^ (s >>> 15), 1 | s);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const escolhe = (xs) => xs[Math.floor(rnd() * xs.length)];

function enc(v) {
  if (v === undefined) return { $undefined: true };
  if (typeof v === "number") {
    if (Number.isNaN(v)) return { $num: "NaN" };
    if (v === Infinity) return { $num: "Infinity" };
    if (v === -Infinity) return { $num: "-Infinity" };
    if (Object.is(v, -0)) return { $num: "-0" };
    return v;
  }
  if (Array.isArray(v)) return v.map(enc);
  if (v && typeof v === "object") {
    const o = {};
    for (const [k, x] of Object.entries(v)) if (x !== AUSENTE) o[k] = enc(x);
    return o;
  }
  return v;
}
// Versão real do valor (sem AUSENTE) para chamar o TS.
function real(v) {
  if (Array.isArray(v)) return v.map(real);
  if (v && typeof v === "object") {
    const o = {};
    for (const [k, x] of Object.entries(v)) if (x !== AUSENTE) o[k] = real(x);
    return o;
  }
  return v;
}

const casos = [];
function caso(settings, tasks) {
  let r;
  try {
    r = enc(capacidadeMin(real(settings), real(tasks)));
  } catch {
    r = { erro: true };
  }
  casos.push({ settings: enc(settings), tasks: enc(tasks), r });
}
const sett = (workStart, workEnd, lunchMin) => ({ workStart, workEnd, lunchMin });
const T = (plannedTime, estimateMin, status) => ({ plannedTime, estimateMin, status });

// ---- à mão: jornada ----
const NORMAL = sett("09:00", "18:00", 60);
caso(NORMAL, []);
caso(NORMAL, [T("10:00", 30, "todo")]);
caso(NORMAL, [T("10:00", null, "todo")]);
caso(NORMAL, [T("10:00", U, "todo")]);
caso(NORMAL, [T("10:00", 0, "todo")]);
caso(NORMAL, [T("10:00", -45, "todo")]);
caso(NORMAL, [T("10:00", 22.5, "todo"), T("11:00", 0.1, "todo"), T("12:00", 0.2, "todo")]);
caso(NORMAL, [T("10:00", 45, "waiting")]);
caso(NORMAL, [T("10:00", 45, "WAITING")]);
caso(NORMAL, [T(null, 45, "todo"), T(U, 45, "todo"), T("", 45, "todo")]);
caso(NORMAL, [T("", 45, "todo")]);
caso(NORMAL, [T("lixo", 45, "todo")]);
caso(NORMAL, [T(0, 45, "todo"), T(false, 15, "todo")]);
caso(NORMAL, [{ plannedTime: "10:00" }]);
caso(NORMAL, [{ plannedTime: "10:00", estimateMin: AUSENTE, status: AUSENTE }]);
caso(NORMAL, [{}]);
caso(NORMAL, [{ estimateMin: 10, status: "waiting" }]);
caso(NORMAL, [null]);
caso(NORMAL, [U]);
caso(NORMAL, [5]);
caso(NORMAL, ["x"]);
caso(NORMAL, [[]]);
caso(NORMAL, [T("10:00", 10, "todo"), null]);
caso(NORMAL, [T(null, 10, "todo"), null]);
// estimateMin estranho (o tipo diz number | null, mas o JS soma o que vier)
for (const e of ["10", "", "abc", " 7 ", "0x10", true, false, [], [5], [1, 2], {}, NaN, Infinity, -Infinity, -0, 1e21, 1e-7, 2 ** 53, 0.1 + 0.2, "1e3", ["a"], [null]]) {
  caso(NORMAL, [T("10:00", e, "todo")]);
  caso(NORMAL, [T("10:00", 5, "todo"), T("11:00", e, "todo"), T("12:00", 7, "todo")]);
  caso(NORMAL, [T("10:00", e, "todo"), T("11:00", 7, "todo")]);
}
caso(NORMAL, [T("10:00", "5", "todo"), T("11:00", 7, "todo")]);
caso(NORMAL, [T("10:00", 7, "todo"), T("11:00", "5", "todo")]);
caso(NORMAL, [T("10:00", "5", "todo"), T("11:00", "5", "todo")]);
caso(NORMAL, [T("10:00", "5", "waiting"), T("11:00", 3, "todo")]);

// ---- à mão: sobreposição ----
caso(NORMAL, [T("10:00", 60, "todo"), T("10:00", 60, "todo")]);
caso(NORMAL, [T("10:30", 60, "todo"), T("10:00", 60, "todo")]);
caso(NORMAL, [T("10:30", 30, "todo"), T("10:00", 120, "todo"), T("11:00", 90, "todo")]);
caso(NORMAL, [T("10:00", 60, "todo"), T("11:00", 60, "todo")]);
caso(NORMAL, [T("10:00", null, "todo"), T("10:15", 22.5, "todo"), T("10:20", 0.1, "todo")]);
caso(NORMAL, [T("10:00", 60, "todo"), T("10:00", 60, "waiting")]);
caso(NORMAL, [T("10:00", 60, "todo"), T("10:00", "60", "todo"), T("10:00", 60, "todo")]);
caso(NORMAL, [T("23:30", 120, "todo"), T("23:45", 60, "todo")]);
caso(NORMAL, [T("10:00", 60, "todo"), T("10:00\n", 60, "todo"), T("1०:00", 60, "todo")]);

// ---- à mão: settings ----
const HORAS = ["09:00", "18:00", "08:30", "00:00", "23:59", "24:00", "7:5", "9", "", ":", "09:", ":30", "09:00:30", "ab:cd", " 9 : 30 ", "09:00 ", "1e1:00", "0x10:00", "-1:30", "-0:00", "+9:00", "9.5:30", "09-00", "९:००", "12:00:", "::", "99:99", "Infinity:0", "0:Infinity", " 10:00", "10:00\n"];
for (const a of HORAS) {
  caso(sett(a, "18:00", 60), [T("10:00", 30, "todo")]);
  caso(sett("09:00", a, 60), []);
}
for (const l of [0, 60, 45.5, -30, 1e9, NaN, Infinity, -Infinity, -0, null, U, AUSENTE, "60", "", "x", " 15 ", "0x1f", true, false, [], [30], [1, 2], {}, "1e2"]) {
  caso(sett("09:00", "18:00", l), [T("10:00", 30, "todo")]);
  caso(sett("09:00", "18:00", l), []);
}
for (const v of [null, U, 5, "x", true, [], {}]) {
  caso(sett(v, "18:00", 60), []);
  caso(sett("09:00", v, 60), []);
}
caso(sett(AUSENTE, "18:00", 60), []);
caso(sett("09:00", AUSENTE, 60), []);
caso({}, []);
caso({ workStart: "09:00", workEnd: "18:00" }, []);
caso({ workStart: "09:00", workEnd: "18:00", lunchMin: 60, dayStartOffsetH: 3, metaCusto5hUsd: null }, [T("10:00", 15, "todo")]);
caso(null, []);
caso(U, []);
caso(5, []);
caso("x", []);
caso([], []);
caso(sett("18:00", "09:00", 60), [T("10:00", 15, "todo")]);
caso(sett("09:00", "09:00", 0), []);

// ---- sorteados ----
const HORA_POOL = ["09:00", "08:00", "18:00", "17:30", "12:15", "00:00", "23:59", "7:5", "9", "", "x:y", "09:00:30", " 8:30", "1e1:00", "-1:30", "10:", ":30", "0x9:00", 5, null, U, AUSENTE];
const LUNCH_POOL = [60, 60, 60, 30, 0, 45.5, -10, 1e6, NaN, null, U, AUSENTE, "60", "", "abc", true, [], [20], {}];
const PLAN_POOL = [null, U, AUSENTE, "09:00", "10:30", "23:59", "", "x", "0", 0, 1, false, true, [], {}];
const EST_POOL = [30, 15, 60, 45, 0, 1, 90, 22.5, 0.1, 0.2, 1e-9, -5, -0, 1e21, null, null, U, AUSENTE, NaN, Infinity, "10", "", "abc", true, [], [5], {}];
const STATUS_POOL = ["todo", "doing", "done", "waiting", "waiting", "WAITING", " waiting", null, U, AUSENTE, "", 0];
// Os sorteios numéricos "limpos" pesam mais que os estranhos: duas listas.
const EST_LIMPO = [30, 15, 60, 45, 0, 1, 90, 22.5, 0.1, 0.2, -5, null, U, AUSENTE, 120, 7, 13.3, 1 / 3];
const PLAN_LIMPO = [null, U, AUSENTE, "09:00", "10:30", "14:00", ""];
const STATUS_LIMPO = ["todo", "doing", "waiting", null, AUSENTE];

function tarefa(limpo) {
  const t = {};
  const campos = [
    ["plannedTime", limpo ? PLAN_LIMPO : PLAN_POOL],
    ["estimateMin", limpo ? EST_LIMPO : EST_POOL],
    ["status", limpo ? STATUS_LIMPO : STATUS_POOL],
  ];
  for (const [k, pool] of campos) {
    const v = escolhe(pool);
    if (v !== AUSENTE) t[k] = v;
  }
  if (rnd() < 0.1) t.id = Math.floor(rnd() * 1000);
  return t;
}
for (let i = 0; i < 230; i++) {
  const limpo = i % 3 !== 0;
  const settings = limpo
    ? sett(escolhe(["09:00", "08:00", "07:30", "10:15"]), escolhe(["18:00", "17:30", "19:45", "12:00"]), escolhe([60, 30, 0, 45, 90, 45.5]))
    : (() => {
        const o = {};
        for (const [k, pool] of [["workStart", HORA_POOL], ["workEnd", HORA_POOL], ["lunchMin", LUNCH_POOL]]) {
          const v = escolhe(pool);
          if (v !== AUSENTE) o[k] = v;
        }
        return o;
      })();
  const n = Math.floor(rnd() * 8);
  const tasks = Array.from({ length: n }, () => tarefa(limpo));
  caso(settings, tasks);
}

fs.writeFileSync(path.join(aqui, "capacidade-casos.json"), JSON.stringify({ casos }, null, 1) + "\n");
const erros = casos.filter((c) => c.r.erro).length;
const naoNum = casos.filter((c) => c.r.$num).length;
console.log(`casos=${casos.length} erros=${erros} nan/inf/-0=${naoNum}`);
