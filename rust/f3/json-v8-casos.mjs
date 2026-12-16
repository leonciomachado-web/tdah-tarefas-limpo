// Gera rust/f3/json-v8-casos.json: pares (texto, resultado do JSON.parse do V8 deste Node).
// O teste `escrita::testes::json_v8_igual_ao_node` lê o arquivo e compara com `erro_json_v8`.
//   node rust/f3/json-v8-casos.mjs
// Casos à mão + mutações determinísticas (semente fixa) de corpos válidos das rotas de escrita.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const B = String.fromCharCode(92); // barra invertida, sem passar por escape de shell

const mao = [
  "{quebrado", "naïve café au lait", "", "   ", "\t\n\r ", "{", "[", "[1,", "[1 2]", '{"a" 1}',
  '{"a":1 "b"}', '"abc', '"a' + String.fromCharCode(1) + '"', '"' + B + 'x"', '"' + B + "u12g4" + '"',
  '"' + B + 'u12"', '"' + B + '"', "-", "-x", "1e", "1e+", "1.", "1.e3", "1 2", "tru", "nul", "fals",
  "t", "undefined", "NaN", "Infinity", "-Infinity", '{"a":1}x', "\n\n  {x", "[1,\n 2,\n x]", "\r\n{x",
  "\r{x", "01", "[01]", "-01", '"a"b', "{,}", "[,]", '{"a":}', "x", "abcdefghijklmnopqrstuvwxyz0123456789",
  '{"title":"abcdefghijklmnop",x}', '{"t":"ééééééééééééé" x}', "😀x", '["😀",x]', "1}", '{"a":1,}',
  "[1,]", "\t", '{"a":1}}', "[]]", '{"a":[1,2}', '{"a":{"b":1]}', "'a'", '{a:1}', '{"a":1,"b"}',
  '{"a":1,"b":}', "[1,2,3,4,5,6,7,8,9,10,11,12,x]", "123456789012345678901x",
  '{"title":"x","workspace":"pessoal"', '{"title":"x","workspace":"pessoal",}', "\u00a0{}",
  "\ufeff{}", "{}\u00a0", "nulll", "truex", "[true false]", '"\u2028"', '"' + B + 'u0041"x',
  "1.5.2", "--1", "+1", ".5", "0x10", "1e5x", '{"a":-}', '["a" "b"]', "[null,]", "{\"\":1}",
  "\"a\nb\"", "\"a\tb\"", "{\"a\":\"" + "é".repeat(30) + "\" ,, }", "x".repeat(5) + "{",
  "[1", '{"a":1,', '{"a"', '{"a":', 't"', "t1", "tx", "nux", "fa1", '"' + B + "u12", '{"a":1 ', "1e5.",
  "-0", "-0.5e-3", "[1x]", '"' + B + 'u00e9"', "[object Object]", " NaN", "NaN ", "-", "[-]", "[1.]",
  '{"a":1e}', '"' + B + "u", '"' + B + "uZ", '"abc' + B, "\r\n\r\n x", "\n\r x", "a\r\n\r\nb",
  "0123456789x0123456789", "0123456789x01234567890", "012345678x0123456789012", "{\"k\":\"" + "😀".repeat(12) + "\",x}",
  "[" + "1,".repeat(20) + "]", "[\"" + "é".repeat(15) + "\" x]", '{"a":tru}', '{"a":nul,}', "[true,fals]",
];

// Corpos válidos das rotas de escrita, para mutar.
const validos = [
  '{"title":"Nova tarefa","workspace":"pessoal","estimateMin":30}',
  '{"title":"Café ☕","description":"linha1\\nlinha2","parentGoalId":null}',
  '{"status":"revisado"}',
  '[1,2,{"a":[true,false,null]},"x"]',
  '{"title":"😀 emoji","workspace":"financas","sourcePath":"E:\\\\work\\\\x.md"}',
];

let semente = 12345;
const sorte = (n) => {
  semente = (semente * 1103515245 + 12345) % 2147483648;
  return semente % n;
};
const lixo = ['"', "{", "}", "[", "]", ",", ":", "x", "1", "-", ".", "e", " ", "\n", B, "n", "t", "é", "😀", String.fromCharCode(0)];

const mutados = [];
for (const v of validos) {
  const cps = [...v];
  for (let i = 0; i < 60; i++) {
    const c = [...cps];
    const op = sorte(4);
    const p = sorte(c.length + 1);
    if (op === 0) c.splice(p, 1);
    else if (op === 1) c.splice(p, 0, lixo[sorte(lixo.length)]);
    else if (op === 2) c.splice(p, 1, lixo[sorte(lixo.length)]);
    else c.length = p;
    mutados.push(c.join(""));
  }
}

const casos = [];
const vistos = new Set();
for (const texto of [...mao, ...mutados]) {
  if (vistos.has(texto)) continue;
  vistos.add(texto);
  try {
    JSON.parse(texto);
    casos.push({ texto, erro: null });
  } catch (e) {
    // Mensagem com surrogate solto (o caractere ou o recorte do contexto cortou um par): o
    // `String` do Rust não guarda isso e o `JSON.stringify` da resposta sairia com `\ud83d`. D5.
    casos.push({ texto, erro: e.message.isWellFormed() ? e.message : "D5" });
  }
}
fs.writeFileSync(path.join(aqui, "json-v8-casos.json"), JSON.stringify({ node: process.version, casos }, null, 1) + "\n");
console.log(`${casos.length} casos (${casos.filter((c) => c.erro).length} com erro), node ${process.version}`);
