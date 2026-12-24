// Oráculo e medição: as mesmas chamadas no conector TS (mcp-remoto/) e no Rust, sobre a MESMA cópia do banco.
// Compara o texto byte a byte, em memória. Imprime só nomes de chamada, tamanhos e tempos, nunca conteúdo.
// Uso: cargo build --release --example oraculo (em rust/tarefas-mcp-remoto), depois
//      npx tsx scripts/oraculo-mcp-remoto.mjs <copia.db> [workspaces,permitidos]
// Rode também com a lista restrita: é ela que prova que nada de fora sai.
import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";

const raiz = path.resolve(import.meta.dirname, "..");
const copia = path.resolve(process.argv[2] ?? "");
const vivo = path.join(raiz, "tarefas.db");
if (!process.argv[2] || !existsSync(copia) || copia.toLowerCase() === vivo.toLowerCase()) {
  console.error("Passe o caminho de uma CÓPIA do banco (nunca o tarefas.db do app).");
  process.exit(1);
}
// ANTES de qualquer import que carregue o Prisma: sem isto lib/prisma.ts abre o banco vivo.
process.env.DATABASE_URL = `file:${copia.replaceAll("\\", "/")}`;

const { prisma } = await import("../lib/prisma.ts");
const [aberto] = await prisma.$queryRawUnsafe("PRAGMA database_list");
if (path.resolve(String(aberto.file)).toLowerCase() !== copia.toLowerCase()) {
  console.error("O Prisma não abriu a cópia. Nada foi comparado.");
  process.exit(1);
}
const { criarDados, desconectar } = await import("../mcp-remoto/dados.ts");
const { criarServidorMcp } = await import("../mcp-remoto/servidor.ts");
const { WORKSPACES, STATUSES } = await import("../lib/validation.ts");

const permitidos = process.argv[3] ? process.argv[3].split(",") : [...WORKSPACES];
const vetados = WORKSPACES.filter((w) => !permitidos.includes(w));
const servidor = criarServidorMcp(criarDados(), { workspacesPermitidos: permitidos });
const cliente = new Client({ name: "oraculo", version: "0" });
const [ladoCliente, ladoServidor] = InMemoryTransport.createLinkedPair();
await Promise.all([servidor.connect(ladoServidor), cliente.connect(ladoCliente)]);

const exe = path.join(raiz, "rust", "tarefas-mcp-remoto", "target", "release", "examples", "oraculo.exe");
const rust = spawn(exe, [copia, permitidos.join(",")], { stdio: ["pipe", "pipe", "inherit"] });
const fila = [];
createInterface({ input: rust.stdout }).on("line", (l) => {
  if (l.startsWith("R\t")) fila.shift()?.(JSON.parse(l.slice(2)));
});
rust.on("exit", (c) => {
  if (fila.length) {
    console.error(`o lado Rust saiu com código ${c}`);
    process.exit(1);
  }
});
const pedirRust = (nome, args) =>
  new Promise((ok) => {
    fila.push(ok);
    rust.stdin.write(`${JSON.stringify({ nome, args })}\n`);
  });

// O log de cada ferramenta do TS sairia no meio do relatório.
const imprimir = console.log;
console.log = () => {};

const grupos = new Map();
const diferencas = [];
async function comparar(grupo, rotulo, nome, args) {
  const inicio = performance.now();
  const ts = await cliente.callTool({ name: nome, arguments: args });
  const msTs = performance.now() - inicio;
  const rs = await pedirRust(nome, args);
  const texto = ts.content[0].text;
  const igual = texto === rs.texto && Boolean(ts.isError) === rs.erro;
  if (!igual) {
    let i = 0;
    while (i < texto.length && texto[i] === rs.texto[i]) i++;
    // Só a posição e o último nome de campo antes dela.
    const campo = [...texto.slice(0, i).matchAll(/"(\w+)":/g)].pop()?.[1] ?? "?";
    diferencas.push(`${rotulo}: posição ${i}, campo ${campo}, tamanho TS ${texto.length} x Rust ${rs.texto.length}`);
  }
  const g = grupos.get(grupo) ?? { chamadas: 0, iguais: 0, maior: 0, msTs: 0, msRs: 0 };
  g.chamadas++;
  g.iguais += igual ? 1 : 0;
  g.maior = Math.max(g.maior, texto.length);
  g.msTs = Math.max(g.msTs, msTs);
  g.msRs = Math.max(g.msRs, rs.ms);
  grupos.set(grupo, g);
  return ts.isError ? null : JSON.parse(texto);
}

const ids = new Set();
let vazadas = 0;
async function paginas(grupo, filtro) {
  let cursor;
  for (let n = 1; ; n++) {
    const args = cursor ? { ...filtro, cursor } : filtro;
    const r = await comparar(grupo, `${grupo} ${JSON.stringify(filtro)} página ${n}`, "listar_tarefas", args);
    for (const t of r?.tarefas ?? []) {
      ids.add(t.id);
      if (!permitidos.includes(t.workspace)) vazadas++;
    }
    if (!r?.truncado || !r.proximoCursor) return;
    cursor = r.proximoCursor;
  }
}

await paginas("sem filtro", {});
for (const status of STATUSES) await paginas("por status", { status });
for (const workspace of WORKSPACES) await paginas("por workspace", { workspace });
await paginas("workspace concluídas", { workspace: "financas", status: "done" });
await paginas("dueBefore", { dueBefore: new Date().toISOString().slice(0, 10) });
await paginas("limite 200", { limite: 200 });
await paginas("limite 200", { status: "done", limite: 200 });
await comparar("limite 1", "limite 1", "listar_tarefas", { limite: 1 });
await comparar("erros", "cursor inválido", "listar_tarefas", { cursor: "xx" });
await comparar("erros", "id inexistente", "ver_tarefa", { id: "nao-existe" });
await comparar("listar_objetivos", "objetivos", "listar_objetivos", {});
let n = 0;
for (const id of ids) await comparar("ver_tarefa", `ver_tarefa nº ${++n}`, "ver_tarefa", { id });

// Lista restrita: pede pelo id cada tarefa vetada. Os dois lados têm de negar.
const deFora = await prisma.task.findMany({ where: { workspace: { in: vetados } }, select: { id: true } });
for (const [i, { id }] of deFora.entries()) {
  if (await comparar("vetadas por id", `vetada nº ${i + 1}`, "ver_tarefa", { id })) vazadas++;
}

console.log = imprimir;
console.log(`permitidos: ${permitidos.join(",")}; tarefas vetadas na cópia: ${deFora.length}; vazadas: ${vazadas}`);
console.log(`tarefas na cópia: ${await prisma.task.count()}; ids vistos pelas listagens: ${ids.size}`);
console.log("grupo | chamadas | iguais | maior resposta (UTF-16) | pior ms TS | pior ms Rust");
for (const [nome, g] of grupos) {
  console.log(`${nome} | ${g.chamadas} | ${g.iguais} | ${g.maior} | ${g.msTs.toFixed(1)} | ${g.msRs.toFixed(1)}`);
}
console.log(`diferenças: ${diferencas.length}`);
for (const d of diferencas.slice(0, 15)) console.log(`  ${d}`);

rust.stdin.end();
await cliente.close();
await servidor.close();
await desconectar();
