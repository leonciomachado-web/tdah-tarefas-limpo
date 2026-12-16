// Gera rust/f3/abrir-claude-casos.json: as peças puras da rota POST /api/abrir-claude, calculadas
// pelo próprio TS do app. O teste `abrir_claude::testes::igual_ao_ts` lê o arquivo e compara.
//   node rust/f3/abrir-claude-casos.mjs
// lib/ps1Sessao.ts e lib/limpezaOrfaos.ts são importados de verdade (o Node 24 tira os tipos);
// o CLAUDE_EXE_PATH é lido do TAREFAS_CLAUDE_EXE na importação, então o filho roda com um exe
// fixo (aspas, barras e espaço). tituloJanelaSeguro (route.ts), parsearPidDoSidecar e
// calcularBootAtArredondado (lib/sessaoClaude.ts, que importa o Prisma) saem do texto da fonte.
// Casos à mão + sorteados (semente fixa); nada da máquina entra no arquivo.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "..", "..");
const B = String.fromCharCode(92);
const EXE = `C:${B}Pro gram${B}cl"au'de ${B}${B}x${B}`;
const TEMP_FIXO = `C:${B}Te mp${B}it's`;

if (process.argv[2] !== "--filho") {
  const env = { ...process.env, TAREFAS_CLAUDE_EXE: EXE, TEMP: TEMP_FIXO };
  execFileSync(process.execPath, [fileURLToPath(import.meta.url), "--filho"], { stdio: "inherit", env });
  process.exit(0);
}

const ps1 = await import(pathToFileURL(path.join(raiz, "lib", "ps1Sessao.ts")).href);
const orfaos = await import(pathToFileURL(path.join(raiz, "lib", "limpezaOrfaos.ts")).href);

function extrair(arquivo, nome) {
  const fonte = fs.readFileSync(path.join(raiz, arquivo), "utf8");
  const i = fonte.indexOf(`function ${nome}(`);
  if (i < 0) throw new Error(`${nome} não achada em ${arquivo}`);
  let k = fonte.indexOf("{", fonte.indexOf(")", i));
  let prof = 0;
  let fim = k;
  for (; fim < fonte.length; fim++) {
    if (fonte[fim] === "{") prof++;
    if (fonte[fim] === "}" && --prof === 0) break;
  }
  const corpo = fonte.slice(i, fim + 1).replace(/\(([^)]*)\)\s*:\s*[^{]+\{/, (_m, a) => `(${a.replace(/:\s*[^,]+/g, "")}) {`);
  return new Function(`const UM_MINUTO_MS = 60_000; return (${corpo});`)();
}
const tituloJanelaSeguro = extrair("app/api/abrir-claude/route.ts", "tituloJanelaSeguro");
const parsearPid = extrair("lib/sessaoClaude.ts", "parsearPidDoSidecar");
const bootAt = extrair("lib/sessaoClaude.ts", "calcularBootAtArredondado");

// Sorteio com semente (mulberry32).
let s = 20261202;
const rnd = () => {
  s = (s + 0x6d2b79f5) | 0;
  let t = Math.imul(s ^ (s >>> 15), 1 | s);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const escolhe = (xs) => xs[Math.floor(rnd() * xs.length)];
const texto = (alfabeto, max) => {
  const n = Math.floor(rnd() * (max + 1));
  let r = "";
  for (let i = 0; i < n; i++) r += escolhe(alfabeto);
  return r;
};
const ALF_ESC = [B, B, '"', "'", "a", " ", "é", "😀", "$", "`"];
const ALF_TIT = ['"', "%", "^", "&", "|", "<", ">", "\r", "\n", "\t", " ", " ", "a", "b", "é", "😀", " ", " ", "﻿", "\u000b", "\u0085", "x", "y"];

const escapar = [];
for (const v of ["", B, `${B}${B}`, '"', `${B}"`, `a${B}`, `a${B}${B}"b`, `C:${B}pasta"nome"`, "it's", `"${B}`]) escapar.push(v);
for (let i = 0; i < 400; i++) escapar.push(texto(ALF_ESC, 12));
const casosEscapar = escapar.map((v) => ({ v, aspa: ps1.escaparAspaSimples(v), nativo: ps1.escaparParaArgumentoNativo(v) }));

const titulos = ["", " ", "\r\n\t", "Tarefa", "  a  b  ", '"%^&|<>', "a".repeat(59) + "😀", "a".repeat(60) + "😀", "😀".repeat(40), "﻿x﻿"];
for (let i = 0; i < 400; i++) titulos.push(texto(ALF_TIT, 70));
// Surrogate cortado pelo slice(0, 60) vira U+FFFD ao gravar (writeFile, Prisma): toWellFormed.
const casosTitulo = titulos.map((t) => ({ t, r: tituloJanelaSeguro(t).toWellFormed() }));

const casosPs1 = [];
for (let i = 0; i < 120; i++) {
  const p = {
    pastaAlvo: texto(ALF_ESC, 10),
    claudeSessionId: i % 3 === 0 ? texto(ALF_ESC, 6) : "0b1c2d3e-0000-4000-8000-00000000000" + (i % 10),
    promptRetomar: texto(ALF_ESC, 20),
    tituloJanela: texto(ALF_ESC, 10),
  };
  casosPs1.push({ ...p, r: ps1.montarConteudoPs1(p) });
}

const casosFoco = [1, 4, 17336, 2 ** 31, 2 ** 53 - 1].map((pid) => ({ pid, r: ps1.montarConteudoFocoPs1({ pid }) }));

const casosFocoTarefa = [];
for (const [t, d] of [["", null], [" t ", null], ["t", ""], ["t", "  "], ["t", " d "], ["﻿t　", " d"]]) casosFocoTarefa.push({ t, d, r: ps1.focoTarefa(t, d) });
for (let i = 0; i < 100; i++) {
  const t = texto(ALF_TIT, 8);
  const d = rnd() < 0.3 ? null : texto(ALF_TIT, 8);
  casosFocoTarefa.push({ t, d, r: ps1.focoTarefa(t, d) });
}

const pids = ["", "0", "00", "1", "001", " 42\r\n", "﻿42", "-1", "+1", "1.0", "1e3", "0x10", "١٢", "9007199254740991", "9007199254740992", "09007199254740991", "99999999999999999999", "12 34", " 7 "];
for (let i = 0; i < 200; i++) pids.push(texto(["0", "1", "9", " ", "\n", "-", "a", " ", "5"], 18));
const casosPid = pids.map((c) => ({ c, r: parsearPid(c) }));

const casosBoot = [];
for (let i = 0; i < 200; i++) {
  const agora = 1_700_000_000_000 + Math.floor(rnd() * 100_000_000_000);
  const up = i % 4 === 0 ? Math.floor(rnd() * 1e6) + 0.5 : rnd() * 1e7;
  casosBoot.push({ agora, up, r: bootAt(agora, up).getTime() });
}
casosBoot.push({ agora: 90_000, up: 60, r: bootAt(90_000, 60).getTime() });

const nomes = ["tarefas-retomar-1.ps1", "tarefas-retomar-1.cmd", "tarefas-retomar-.ps1", "tarefas-foco-1.ps1", "tarefas-foco-1.cmd", "tarefas-sessao-x.pid", "tarefas-sessao.pid", "TAREFAS-FOCO-1.PS1", "tarefas-foco-1.ps1.bak", "x"];
const casosOrfao = nomes.map((n) => ({ n, r: orfaos.ehNomeDeArquivoOrfao(n) }));

// os.tmpdir() com combinações de TEMP/TMP/SystemRoot/windir (ausente = null).
const VARS = ["TEMP", "TMP", "SystemRoot", "windir"];
const VALS = [null, "", `C:${B}t`, `C:${B}t${B}`, `C:${B}`, `${B}`, `C:${B}t${B}${B}`, "x/"];
const salvo = Object.fromEntries(VARS.map((k) => [k, process.env[k]]));
const casosTmp = [];
for (let i = 0; i < 300; i++) {
  const amb = Object.fromEntries(VARS.map((k) => [k, escolhe(VALS)]));
  for (const k of VARS) {
    if (amb[k] === null) delete process.env[k];
    else process.env[k] = amb[k];
  }
  casosTmp.push({ amb, r: os.tmpdir() });
}
for (const k of VARS) {
  if (salvo[k] === undefined) delete process.env[k];
  else process.env[k] = salvo[k];
}
process.env.TEMP = TEMP_FIXO;

const saida = {
  exe: EXE,
  temp: TEMP_FIXO,
  sidecar: ps1.caminhoSidecarPid("abc"),
  escapar: casosEscapar,
  titulo: casosTitulo,
  ps1: casosPs1,
  foco: casosFoco,
  focoTarefa: casosFocoTarefa,
  pid: casosPid,
  boot: casosBoot,
  orfao: casosOrfao,
  tmp: casosTmp,
};
fs.writeFileSync(path.join(aqui, "abrir-claude-casos.json"), JSON.stringify(saida, null, 1) + "\n");
console.log(Object.entries(saida).map(([k, v]) => `${k}=${Array.isArray(v) ? v.length : 1}`).join(" "));
