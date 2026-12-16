// Projeto Rust, F4: confere `tarefas-jobs job verificar-schema` contra o job em TS.
//
// Cada cenário parte de uma cópia (`VACUUM INTO`) do rust/f0/base.db. Os dois lados
// rodam o `prisma migrate status` REAL, um depois do outro, no MESMO caminho de
// banco (o caminho aparece na saída do Prisma, que entra no alerta). Compara banco
// inteiro, linha, código de saída e os bytes de cada pedido ao ntfy falso.
//
// Uso (raiz do worktree):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-verificar-schema.mjs [caminho/do/conferir-job.exe]
import { DatabaseSync } from "node:sqlite";
import { spawn, spawnSync } from "node:child_process";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "../..");
const exe = process.argv[2] ?? path.join(raiz, "rust/tarefas-jobs/target/debug/conferir-job.exe");
const tsx = path.join(raiz, "node_modules/tsx/dist/cli.mjs");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-schema-"));
// Banco novo, criado pelas migrations do repositório (o base.db da F0 não tem _prisma_migrations).
const base = path.join(tmp, "base.db");
function prisma(args) {
  const url = "file:" + base.split(path.sep).join("/");
  const r = spawnSync(process.execPath, [path.join(raiz, "node_modules/prisma/build/index.js"), ...args], { cwd: raiz, env: { ...process.env, DATABASE_URL: url }, encoding: "utf8" });
  // Trava: nunca aplicar migration se o Prisma não estiver apontando para o banco temporário.
  if (!r.stdout.includes(url)) throw new Error("o Prisma não aponta para o banco temporário: " + r.stdout + r.stderr);
  return r;
}
fs.writeFileSync(base, "");
prisma(["migrate", "status"]);
if (prisma(["migrate", "deploy"]).status !== 0) throw new Error("migrate deploy falhou");
const AGORA = Date.parse("2026-12-02T09:30:00Z"); // 06:30 em São Paulo

let pedidos = [];
let resposta = 200;
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    pedidos.push({ metodo: req.method, caminho: req.url, auth: req.headers.authorization ?? null, corpo: Buffer.concat(partes).toString("utf8") });
    res.statusCode = resposta;
    res.end("{}");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const N = { NTFY_URL: `http://127.0.0.1:${srv.address().port}/publicar` };

function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/i.test(k)) delete env[k];
  delete env.DATABASE_URL;
  return { ...env, ...extra };
}
function rodar(cmd, args, env) {
  return new Promise((resolve) => {
    const p = spawn(cmd, args, { cwd: raiz, env });
    let out = "", err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    p.on("close", (code) => resolve({ code, out: out.replace(/\r/g, ""), err }));
  });
}
const idsBase = new Set();
{
  const db = new DatabaseSync(base, { readOnly: true });
  for (const r of db.prepare('select id from "JobRun"').all()) idsBase.add(r.id);
  db.close();
}
function despejar(arquivo) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db.prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' order by name").all();
  let s = "";
  const novos = [];
  for (const { name } of tabelas) {
    let linhas = db.prepare(`select * from "${name}"`).all();
    if (name === "JobRun")
      linhas = linhas.map((l) => {
        if (idsBase.has(l.id)) return l;
        novos.push(l);
        return { ...l, id: "<id>", startedAt: "<relogio>", finishedAt: l.finishedAt == null ? null : "<relogio>" };
      });
    s += `## ${name} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, novos };
}

const pendente = 'delete from "_prisma_migrations" where migration_name = (select max(migration_name) from "_prisma_migrations")';
const cenarios = [
  { nome: "em_dia", env: N, linha: "ok", saida: 0, pedidos: 0, status: "ok" },
  { nome: "migration_pendente", sql: pendente, env: N, linha: "alerta_enviado", saida: 0, pedidos: 1, status: "error", contem: "have not yet been applied" },
  { nome: "migration_falhada", sql: 'update "_prisma_migrations" set finished_at = null, applied_steps_count = 0 where migration_name = (select max(migration_name) from "_prisma_migrations")', env: N, linha: "alerta_enviado", saida: 0, pedidos: 1 },
  { nome: "migration_desconhecida", sql: 'insert into "_prisma_migrations" (id, checksum, migration_name, finished_at, applied_steps_count, started_at) values (\'x\', \'x\', \'29990101000000_de_outro_checkout\', 1, 1, 1)', env: N, linha: null, saida: 0, pedidos: null },
  { nome: "ntfy_500", sql: pendente, env: N, resposta: 500, linha: "alerta_falhou", saida: 1, pedidos: 1, contem: "Reenvio por ntfy também falhou: ntfy responded 500" },
  { nome: "ntfy_fora_do_ar", sql: pendente, env: { NTFY_URL: "http://127.0.0.1:1/x" }, linha: "alerta_falhou", saida: 1, pedidos: 0, contem: "fetch failed" },
  { nome: "sem_NTFY_URL", sql: pendente, env: {}, linha: "alerta_falhou", saida: 1, pedidos: 0 },
  { nome: "token_e_topico", sql: pendente, env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" }, linha: "alerta_enviado", saida: 0, pedidos: 1 },
  { nome: "erro_no_jobrun", sql: 'create trigger trava before insert on "JobRun" begin select raise(abort, \'bloqueado\'); end', env: N, linha: "", saida: 1, pedidos: 0 },
  { nome: "erro_ao_finalizar", sql: 'create trigger trava before update on "JobRun" begin select raise(abort, \'bloqueado\'); end', env: N, linha: "", saida: 1, pedidos: 0 },
];

let falhas = 0;
const falha = (m) => {
  falhas++;
  console.log(`  FALHA: ${m}`);
};
const banco = path.join(tmp, "b.db");
function preparar(c) {
  for (const f of [banco, `${banco}-wal`, `${banco}-shm`]) fs.rmSync(f, { force: true });
  const db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${banco.replace(/'/g, "''")}'`);
  db.close();
  if (c.sql) {
    const d = new DatabaseSync(banco);
    d.exec(c.sql);
    d.close();
  }
}

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  resposta = c.resposta ?? 200;
  const env = ambiente({ ...c.env, DATABASE_URL: `file:${banco.replace(/\\/g, "/")}` });
  const lados = [];
  for (const [cmd, args] of [[process.execPath, [tsx, "rust/f4/ts-job.ts", "verificar-schema", String(AGORA)]], [exe, ["verificar-schema", String(AGORA)]]]) {
    preparar(c);
    pedidos = [];
    const r = await rodar(cmd, args, env);
    lados.push({ ...r, pedidos, banco: despejar(banco) });
  }
  const [ts, rs] = lados;
  if (ts.code !== c.saida || rs.code !== ts.code) falha(`saída: TS ${ts.code}, Rust ${rs.code}, esperado ${c.saida} (${ts.err.slice(0, 200)} | ${rs.err.slice(0, 200)})`);
  if (rs.out.trim() !== ts.out.trim()) falha(`linha: TS ${JSON.stringify(ts.out)}, Rust ${JSON.stringify(rs.out)}`);
  const esperada = c.linha === null ? null : c.linha === "" ? "" : `job-verificar-schema: ${c.linha}`;
  if (esperada !== null && ts.out.trim() !== esperada) falha(`linha do TS: ${JSON.stringify(ts.out)}`);
  if (c.linha === null) console.log(`  (${ts.out.trim()})`);
  if (JSON.stringify(rs.pedidos) !== JSON.stringify(ts.pedidos)) falha(`pedidos: TS ${JSON.stringify(ts.pedidos)}\n  Rust ${JSON.stringify(rs.pedidos)}`);
  if (c.pedidos !== null && ts.pedidos.length !== c.pedidos) falha(`${ts.pedidos.length} pedido(s), esperado ${c.pedidos}`);
  if (ts.banco.s !== rs.banco.s) falha(`banco diferente: TS ${JSON.stringify(ts.banco.novos)}\n  Rust ${JSON.stringify(rs.banco.novos)}`);
  const novo = ts.banco.novos[0];
  if (c.status && novo?.status !== c.status) falha(`status ${novo?.status}`);
  if (c.contem && !novo?.detail.includes(c.contem)) falha(`detail sem "${c.contem}": ${novo?.detail}`);
}

// Só Rust: sem DATABASE_URL e fora da raiz do projeto.
console.log("rust sem_DATABASE_URL");
pedidos = [];
let r = await rodar(exe, ["verificar-schema", String(AGORA)], ambiente(N));
if (r.code !== 1 || r.out.trim() || pedidos.length) falha(JSON.stringify({ r, pedidos }));

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 1 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
