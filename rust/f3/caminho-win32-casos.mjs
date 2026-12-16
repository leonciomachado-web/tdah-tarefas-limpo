// Gera rust/f3/caminho-win32-casos.json: para cada caminho, o path.win32.normalize, o
// path.win32.resolve, o path.win32.toNamespacedPath, o dirname e o join deste Node. O teste
// `caminho_win32::testes::caminho_win32_igual_ao_node` lê o arquivo e compara com o porte.
//   node rust/f3/caminho-win32-casos.mjs
// Casos à mão + caminhos sorteados (semente fixa) num alfabeto de separadores, pontos, dois-pontos,
// letras de unidade, nomes reservados e não-ASCII. Roda a si mesmo sob o cmd.exe para que as
// variáveis ocultas `=C:` e `=E:` existam (o resolve de "C:x" as usa); o Node não as lista em
// process.env, mas a consulta direta funciona, e o arquivo grava as que achou.
import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const B = String.fromCharCode(92);

if (process.argv[2] !== "--filho") {
  const eu = fileURLToPath(import.meta.url);
  const linha = `cd /d C:${B}Windows${B}System32 && cd /d "${path.resolve(aqui, "..", "..")}" && node "${eu}" --filho`;
  execFileSync("cmd.exe", ["/d", "/s", "/c", `"${linha}"`], { stdio: "inherit", windowsVerbatimArguments: true });
  process.exit(0);
}

const b = (s) => s.replaceAll("|", B); // "|" no texto à mão vira barra invertida
const mao = [
  "", ".", "..", "/", "|", "||", "|||", "a", "C:", "c:", "C:|", "C:/", "C:.", "C:..", "C:x", "C:x|..|..|y", "E:",
  "E:x", "Q:x", "Q:", "C:|Windows.", "C:|Windows ", "C:|Windows|.", "C:|Windows|..|Windows", "C:Windows",
  "E:/work/produtos/", "  E:|work", "package.json", "./a", "a/../..", "a/../../b", "../../x", "x/./y/../z/",
  "CON", "con", "CON:", "con:x", "NUL.txt", "CONx", "COM1", "COM1:", "COM¹", "COM¹:", "LPT3:abc", "AUX:|x",
  "|CON", "C:|Windows|NUL", "||?|C:|Windows", "||.|C:|Windows", "||?|C:|Windows.", "||?|COM1:", "||.|COM1:|x",
  "||?|UNC|localhost|C$|Windows", "||localhost|C$", "||localhost|C$|", "||localhost|C$|Windows.", "||localhost",
  "||localhost|", "//localhost/C$/Windows", "//server//share//a//b", "|||server|share", "||.", "||?", "||.|",
  "||?|", "||?|x", "||.|x|y|..", "|?|C:|Windows", "|.|C:|Windows", "|localhost|C$", "C:|Windows|explorer.exe.",
  "C:|WINDOWS|EXPLORER.EXE", "C:|Windows|explorer.exe|", "C:|pagefile.sys", "a:b", "a:b:c", "ab:|c", "1:x",
  ":x", "x:", "x:|", "x:/y", ":", "::", "C::", "C:x:", "é:x", "C:|é ü|😀|a b", "C:|a|...|b", "C:|a|....",
  "C:|a|.|..|.|b|", "C:|..|..|x", "|..|x", "x|..", "x|..|", "..|x|..|..|y", "a||b|||c", "C:||a", "C:a|b",
  "E:..|x", "E:|work|produtos|tarefas-rust|package.json:x", "E:|work|produtos|tarefas-rust", "E:work",
  "\u00e9\u0301", "a\u0000b", "C:|a\tb|c", "C:|a|b. |c", "C:|.hidden", "C:|..hidden", "C:|a..|b",
];

// Caminhos sorteados (semente fixa): pedaços com peso.
let semente = 20261201;
const sorteio = () => ((semente = (semente * 1103515245 + 12345) % 2147483648) / 2147483648);
const pedacos = ["|", "/", "||", ".", "..", "...", ":", "C:", "c:", "E:", "Q:", "a", "b", "xy", "é", "😀", " ", "CON", "com1", "LPT¹", "?", "UNC", "localhost", "C$"];
const sorteados = [];
for (let i = 0; i < 1500; i++) {
  const n = 1 + Math.floor(sorteio() * 8);
  let s = "";
  for (let k = 0; k < n; k++) s += pedacos[Math.floor(sorteio() * pedacos.length)];
  sorteados.push(s);
}

const w = path.win32;
const vistos = new Set();
const casos = [];
for (const bruto of [...mao, ...sorteados]) {
  const p = b(bruto);
  if (vistos.has(p)) continue;
  vistos.add(p);
  casos.push({ p, normalize: w.normalize(p), resolve: w.resolve(p), ns: w.toNamespacedPath(p), dirname: w.dirname(p), join: w.join(p, "n.md"), join0: w.join("", p) });
}
const unidades = {};
for (const l of "ABCDEFGHIJKLMNOPQRSTUVWXYZ") {
  const v = process.env[`=${l}:`];
  if (v !== undefined) unidades[`=${l}:`] = v;
}
const destino = path.join(aqui, "caminho-win32-casos.json");
fs.writeFileSync(destino, JSON.stringify({ node: process.version, cwd: process.cwd(), unidades, casos }, null, 1) + "\n");
console.log(`${casos.length} casos, cwd ${process.cwd()}, unidades ${JSON.stringify(unidades)} -> ${destino}`);
