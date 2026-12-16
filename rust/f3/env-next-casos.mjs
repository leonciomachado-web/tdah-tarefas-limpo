// Gera rust/f3/env-next-casos.json: para cada caso (ambiente do processo + conteúdo dos arquivos
// .env*), o process.env que o `loadEnvConfig` do @next/env deste repositório produz. O teste
// `env_next::testes::env_igual_ao_next` lê o arquivo e compara com o porte em Rust.
//   node rust/f3/env-next-casos.mjs
// Nenhum .env real é lido: cada caso roda numa pasta temporária própria. Os casos com o mesmo
// ambiente rodam num só processo filho (1ª chamada normal, as seguintes com forceReload, que só
// pula a checagem de __NEXT_PROCESSED_ENV; os casos com essa variável têm filho próprio).
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "..", "..");
const B = String.fromCharCode(92);
const K = "TAREFAS_CLAUDE_EXE";

if (process.argv[2] === "--filho") {
  const { loadEnvConfig } = createRequire(import.meta.url)(path.join(raiz, "node_modules", "@next", "env", "dist", "index.js"));
  const lote = JSON.parse(fs.readFileSync(process.argv[3], "utf8"));
  const ambiente = { ...process.env };
  const mudo = { info() {}, warn() {}, error() {}, log() {} };
  const saida = lote.map((c, i) => {
    loadEnvConfig(c.dir, false, mudo, i > 0);
    const r = {};
    for (const k of c.chaves) r[k] = process.env[k] ?? null;
    return r;
  });
  process.stdout.write(JSON.stringify({ ambiente, saida }));
  process.exit(0);
}

// Ambientes: o mínimo para o Node rodar, mais as variáveis do caso.
const base = { SystemRoot: process.env.SystemRoot, PATH: process.env.PATH };
const AMB = {
  vazio: {},
  comExe: { [K]: "C:\\do\\processo.exe" },
  exeVazio: { [K]: "" },
  comVars: { HOMEDRIVE: "Z:", VAZIA: "", COM_DOLAR: "p$&q", COM_CRASE: "a$`b", AX: "do-processo" },
  processado: { __NEXT_PROCESSED_ENV: "1" },
  teste: { NODE_ENV: "test" },
  grafia: { tarefas_claude_exe: "do-processo" },
  exeComDolar: { [K]: "a$AX-$K" },
};

const casos = [];
const caso = (amb, arquivos) => casos.push({ amb, arquivos });
const env = (t) => ({ ".env": t });

// À mão.
caso("vazio", env(`${K}=C:${B}Users${B}x${B}claude.exe`));
caso("vazio", env(`${K}="C:${B}new${B}r${B}claude.exe"`));
caso("vazio", env(`${K}='C:${B}new${B}claude.exe'`));
caso("vazio", env(`${K}=\`C:${B}new${B}claude.exe\``));
caso("vazio", env(`export ${K}=a # comentário`));
caso("vazio", env(`${K}: C:${B}x`));
caso("vazio", env(`${K}:C:${B}x`));
caso("comExe", env(`${K}=do-arquivo`));
caso("exeVazio", env(`${K}=do-arquivo`));
caso("vazio", { ".env.local": `${K}=local`, ".env": `${K}=env` });
caso("vazio", { ".env.production.local": `${K}=pl`, ".env.local": `${K}=l`, ".env.production": `${K}=p`, ".env": `${K}=e` });
caso("vazio", { ".env.production": `${K}=p`, ".env": `${K}=e` });
caso("vazio", { ".env.development": `${K}=dev`, ".env": `${K}=e` });
caso("teste", { ".env.local": `${K}=l`, ".env.test": `${K}=t`, ".env": `${K}=e` });
caso("teste", { ".env.local": `${K}=l`, ".env": `${K}=e` });
caso("processado", env(`${K}=x`));
caso("vazio", env(`A=1\n${K}=$A${B}x`));
caso("vazio", env(`A=1\n${K}=\${A}${B}x`));
caso("vazio", env(`${K}=\${B:-padrão}/x`));
caso("vazio", env(`${K}=\${B:-}/x`));
caso("vazio", env(`${K}=${B}$A`));
caso("comVars", env(`${K}=$HOMEDRIVE${B}claude.exe`));
caso("comVars", env(`${K}=\${VAZIA:-pad}`));
caso("comVars", env(`${K}=$COM_DOLAR`));
caso("comVars", env(`${K}=x$COM_CRASE`));
caso("comVars", env(`AX=do-arquivo\n${K}=$AX`));
caso("vazio", env(`${K}=$`));
caso("vazio", env(`${K}=$-x`));
caso("vazio", env(`${K}=a$b$c`));
caso("vazio", env(`${K}=$A-$A\nA=z`));
caso("vazio", env(`X=$X\n${K}=perdido`));
caso("vazio", { ".env.local": `X=$X\n${K}=perdido`, ".env": `${K}=sobrou` });
caso("vazio", { ".env.local": "A=1", ".env": `A=2\n${K}=$A` });
caso("vazio", env(`${K}\n=bar`));
caso("vazio", env(`${K}=\n'bar'`));
caso("vazio", env(`${K}=\nB=1`));
caso("vazio", env(`${K}=`));
caso("vazio", env(`${K}`));
caso("vazio", env(`${K}=1\n${K}=2`));
caso("vazio", env(`\uFEFF${K}=bom`));
caso("vazio", env(`A=1\r\n${K}=crlf\r\n`));
caso("vazio", env(`A=1\r${K}=cr`));
caso("vazio", env(`2=x\n1=$2\n${K}=$1`));
caso("vazio", env(`${K}='a'b'`));
caso("vazio", env(`${K}="abc`));
caso("vazio", env(`${K}="a${B}"b"`));
caso("vazio", env(`${K}="a#b"`));
caso("vazio", env(`${K}=a#b`));
caso("vazio", env(`a.b-c=1\n${K}=$a`));
caso("vazio", env(`\t${K} =\u00A0 tab `));
caso("vazio", env(`${K}="linha1\nlinha2"`));
caso("vazio", env(`${K}='multi\nlinha'`));
caso("vazio", env(`${K}="${B}n${B}r${B}t"`));
caso("vazio", env(`${K}=C:${B}Program Files${B}Claude${B}claude.exe   # nota`));

caso("grafia", env(`${K}=do-arquivo`));
caso("grafia", { ".env.local": `tarefas_claude_exe=l`, ".env": `${K}=e` });
caso("exeComDolar", env(`${K}=do-arquivo
AX=z`));
caso("exeComDolar", env(`AX=z`));
caso("exeComDolar", { ".env.local": `AX=1`, ".env": `${K}=e
AX=2` });

// Sorteados (semente fixa).
let semente = 20261202;
const sorteio = () => ((semente = (semente * 1103515245 + 12345) % 2147483648) / 2147483648);
const pedacos = ["A", "B", K, "export ", "=", "=", ":", " ", "\t", "\n", "\n", "\r\n", "'", '"', "`", "#", "$", "${", "}", ":-", B, `${B}$`, `${B}n`, "\uFEFF", "\u00A0", "1", ".", "x", "C:", "é", "😀"];
for (let i = 0; i < 1200; i++) {
  const arquivo = () => {
    const n = 1 + Math.floor(sorteio() * 14);
    let s = "";
    for (let k = 0; k < n; k++) s += pedacos[Math.floor(sorteio() * pedacos.length)];
    return s;
  };
  const arquivos = sorteio() < 0.3 ? { ".env.local": arquivo(), ".env": arquivo() } : env(arquivo());
  caso(sorteio() < 0.2 ? "comVars" : "vazio", arquivos);
}

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "env-next-casos-"));
const chavesDe = (arquivos) => {
  const ks = new Set([K, "A", "B", "X", "1", "2", "a.b-c", "AX"]);
  for (const t of Object.values(arquivos)) for (const m of t.matchAll(/[\w.-]+/g)) ks.add(m[0]);
  return [...ks];
};
casos.forEach((c, i) => {
  c.dir = path.join(tmp, String(i));
  fs.mkdirSync(c.dir);
  for (const [n, t] of Object.entries(c.arquivos)) fs.writeFileSync(path.join(c.dir, n), t, "utf8");
  c.chaves = chavesDe(c.arquivos);
});

// Lotes: um por ambiente; "processado" tem um filho por caso.
const lotes = [];
for (const amb of Object.keys(AMB)) {
  const doAmb = casos.filter((c) => c.amb === amb);
  if (amb === "processado") doAmb.forEach((c) => lotes.push([amb, [c]]));
  else if (doAmb.length) lotes.push([amb, doAmb]);
}
// O filho herda também as variáveis que o libuv põe à força no Windows (HOMEDRIVE, USERNAME...).
// No JSON fica só o ambiente do caso; a checagem abaixo garante que nenhum arquivo cita as outras.
const doCaso = (amb, a) => {
  const ks = new Set(Object.keys(AMB[amb]).map((k) => k.toUpperCase()));
  const fora = Object.keys(a).filter((k) => !ks.has(k.toUpperCase())).map((k) => k.toUpperCase());
  return { ambiente: Object.fromEntries(Object.entries(a).filter(([k]) => ks.has(k.toUpperCase()))), fora };
};
const eu = fileURLToPath(import.meta.url);
const saida = [];
for (const [amb, lote] of lotes) {
  const arq = path.join(tmp, `lote-${saida.length}.json`);
  fs.writeFileSync(arq, JSON.stringify(lote.map((c) => ({ dir: c.dir, chaves: c.chaves }))));
  const r = JSON.parse(execFileSync(process.execPath, [eu, "--filho", arq], { env: { ...base, ...AMB[amb] }, maxBuffer: 1 << 28 }).toString("utf8"));
  const { ambiente, fora } = doCaso(amb, r.ambiente);
  for (const c of lote) {
    const citada = c.chaves.find((k) => fora.includes(k.toUpperCase()));
    if (citada) throw new Error(`caso cita variável herdada: ${citada}`);
  }
  lote.forEach((c, i) => saida.push({ ambiente, arquivos: c.arquivos, resultado: r.saida[i] }));
}
fs.rmSync(tmp, { recursive: true, force: true });
const destino = path.join(aqui, "env-next-casos.json");
fs.writeFileSync(destino, JSON.stringify({ next: "@next/env 14.2.35", node: process.version, casos: saida }, null, 1) + "\n");
console.log(`${saida.length} casos -> ${destino}`);
