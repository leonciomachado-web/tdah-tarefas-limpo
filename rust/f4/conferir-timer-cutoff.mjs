// Projeto Rust, F4: confere `tarefas-jobs job timer-cutoff` contra o job em TS.
//
// Cada cenário parte de uma cópia (`VACUUM INTO`) do rust/f0/base.db, semeia
// TimeEntry, roda o TS numa cópia e o Rust na outra com o MESMO relógio fixo, e
// compara: banco inteiro (JobRun sem id/startedAt/finishedAt, que são do relógio
// real), linha impressa e código de saída. O ping vai sempre para um servidor
// falso local: a variável real do monitor NUNCA chega aos processos filhos.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-timer-cutoff.mjs [caminho/do/conferir-job.exe]
import { DatabaseSync } from "node:sqlite";
import { spawn } from "node:child_process";
import http from "node:http";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "../..");
const base = path.join(raiz, "rust/f0/base.db");
const exe = process.argv[2] ?? path.join(raiz, "rust/tarefas-jobs/target/debug/conferir-job.exe");
const tsx = path.join(raiz, "node_modules/tsx/dist/cli.mjs");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-cutoff-"));

const H = 60 * 60 * 1000;
const SEIS = 6 * H;
const AGORA = Date.parse("2026-12-02T09:00:00Z"); // 06:00 em São Paulo, a hora da rotina
const VIRADA = Date.parse("2026-12-02T03:00:00Z") - 1; // 01/12 23:59:59.999 em São Paulo

// ---------- servidor falso do monitor ----------
let pings = [];
let respostaPing = 200;
const srv = http.createServer((req, res) => {
  pings.push(`${req.method} ${req.url}`);
  res.statusCode = respostaPing;
  res.end("OK");
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const PORTA = srv.address().port;
const URL_PING = `http://127.0.0.1:${PORTA}/uuid-falso`;

// ---------- utilidades ----------
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/.test(k)) delete env[k];
  delete env.DATABASE_URL;
  for (const [k, v] of Object.entries(extra)) if (v === undefined) delete env[k]; else env[k] = v;
  return env;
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

function copia(nome) {
  const destino = path.join(tmp, `${nome}.db`);
  const db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${destino.replace(/'/g, "''")}'`);
  db.close();
  return destino;
}

const idsBase = new Set(
  (() => {
    const db = new DatabaseSync(base, { readOnly: true });
    const ids = db.prepare(`select id from "JobRun"`).all().map((r) => r.id);
    db.close();
    return ids;
  })(),
);

function despejar(arquivo) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all()
    .map((t) => t.name);
  let s = "";
  const jobruns = [];
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (t === "JobRun") {
      linhas = linhas.map((l) => {
        if (idsBase.has(l.id)) return l;
        jobruns.push(l);
        const m = { ...l, id: "<id>", startedAt: "<relogio>", finishedAt: l.finishedAt == null ? null : "<relogio>" };
        if (l.status === "error") m.detail = "<msg do motor (D5)>";
        return m;
      });
    }
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns };
}

function semear(arquivo, cenario) {
  const db = new DatabaseSync(arquivo);
  const tarefas = db.prepare(`select id from "Task" order by id limit 2`).all().map((t) => t.id);
  db.exec(`delete from "TimeEntry"`);
  const ins = db.prepare(`insert into "TimeEntry" (id, taskId, startedAt, endedAt, endReason) values (?, ?, ?, ?, ?)`);
  for (const [id, i, ini, fim, motivo] of cenario.entradas) ins.run(id, tarefas[i], ini, fim ?? null, motivo ?? null);
  if (cenario.sql) db.exec(cenario.sql);
  db.close();
}

// ---------- cenários TS x Rust ----------
const misto = (agora) => [
  ["te_vencida_1ms", 0, agora - SEIS - 1],
  ["te_6h_exatas", 0, agora - SEIS],
  ["te_1h", 0, agora - H],
  ["te_3dias", 1, agora - 72 * H],
  ["te_6h_1s", 1, agora - SEIS - 1000],
  ["te_fechada", 0, agora - 80 * H, agora - 79 * H, "adiada"],
  ["te_fechada_aberta_antes", 1, agora - 10 * H, agora - 9 * H, "done"],
];
const cenarios = [
  { nome: "misto", agora: AGORA, entradas: misto(AGORA), linha: "job-timer-cutoff: ok (3 entrada(s) cortada(s))", saida: 0 },
  { nome: "vazio", agora: AGORA, entradas: [], linha: "job-timer-cutoff: ok (0 entrada(s) cortada(s))", saida: 0 },
  { nome: "so_nao_vencidas", agora: AGORA, entradas: misto(AGORA).slice(1, 3), linha: "job-timer-cutoff: ok (0 entrada(s) cortada(s))", saida: 0 },
  { nome: "virada_do_dia", agora: VIRADA, entradas: misto(VIRADA), dia: "2026-12-01", linha: "job-timer-cutoff: ok (3 entrada(s) cortada(s))", saida: 0 },
  {
    nome: "erro_no_corte",
    agora: AGORA,
    entradas: misto(AGORA),
    sql: `create trigger trava before update on "TimeEntry" begin select raise(abort, 'corte bloqueado'); end;`,
    linha: "job-timer-cutoff: error (0 entrada(s) cortada(s))",
    saida: 1,
  },
  {
    nome: "erro_ao_gravar_ok",
    agora: AGORA,
    entradas: misto(AGORA),
    sql: `create trigger trava before update on "JobRun" when new.status = 'ok' begin select raise(abort, 'ok bloqueado'); end;`,
    linha: "job-timer-cutoff: error (0 entrada(s) cortada(s))",
    saida: 1,
  },
  {
    nome: "erro_no_jobrun",
    agora: AGORA,
    entradas: misto(AGORA),
    sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'jobrun bloqueado'); end;`,
    linha: null, // o TS cai com rejeição sem tratamento; nenhuma linha no stdout
    saida: 1,
  },
];

let falhas = 0;
const falha = (msg) => {
  falhas++;
  console.log(`  FALHA: ${msg}`);
};

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  const [dbTs, dbRs] = [copia(`${c.nome}-ts`), copia(`${c.nome}-rs`)];
  semear(dbTs, c);
  semear(dbRs, c);
  const ts = await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", "timer-cutoff", String(c.agora)], ambiente({ DATABASE_URL: `file:${dbTs}` }));
  pings = [];
  respostaPing = 200;
  const rs = await rodar(exe, ["timer-cutoff", String(c.agora)], ambiente({ DATABASE_URL: `file:${dbRs}`, TAREFAS_TIMER_CUTOFF_PING: URL_PING }));

  if (ts.code !== c.saida) falha(`TS saiu com ${ts.code}, esperado ${c.saida} (stderr: ${ts.err.slice(0, 300)})`);
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code}`);
  const linhaTs = ts.out.trim() || null;
  const linhaRs = rs.out.trim() || null;
  if (linhaTs !== c.linha) falha(`linha do TS: ${JSON.stringify(linhaTs)}`);
  if (linhaRs !== linhaTs) falha(`linha: TS ${JSON.stringify(linhaTs)}, Rust ${JSON.stringify(linhaRs)}`);
  const esperadoPing = c.saida === 0 ? "POST /uuid-falso" : "POST /uuid-falso/fail";
  if (pings.join("|") !== esperadoPing) falha(`pings do Rust: ${JSON.stringify(pings)}, esperado ${esperadoPing}`);

  const a = despejar(dbTs), b = despejar(dbRs);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  // JobRun: um só, do dia lógico certo, fechado, com hora real (não a injetada).
  if (c.linha !== null) {
    for (const [lado, d] of [["TS", a], ["Rust", b]]) {
      const r = d.jobruns;
      const dia = c.dia ?? "2026-12-02";
      if (r.length !== 1 || r[0].scheduledFor !== dia || r[0].finishedAt == null || r[0].startedAt < Date.now() - 10 * 60 * 1000)
        falha(`JobRun do ${lado}: ${JSON.stringify(r)}`);
    }
  }
  if (c.nome === "misto") {
    const db = new DatabaseSync(dbRs, { readOnly: true });
    const e = db.prepare(`select id, startedAt, endedAt, endReason from "TimeEntry" where id='te_vencida_1ms'`).get();
    db.close();
    if (e.endedAt !== e.startedAt + SEIS || e.endReason !== "corte_automatico") falha(`corte do Rust: ${JSON.stringify(e)}`);
  }
}

// ---------- só Rust: banco, ping e argumentos ----------
async function soRust(nome, env, { saida, pingsEsperados, aviso, resposta = 200, args = ["timer-cutoff", String(AGORA)] }) {
  console.log(`rust ${nome}`);
  pings = [];
  respostaPing = resposta;
  const r = await rodar(exe, args, ambiente(env));
  if (r.code !== saida) falha(`saída ${r.code}, esperado ${saida} (stderr: ${r.err.slice(0, 200)})`);
  if (pings.join("|") !== pingsEsperados.join("|")) falha(`pings ${JSON.stringify(pings)}`);
  if (aviso !== undefined && r.out.includes("AVISO: ") !== aviso) falha(`aviso no stdout: ${JSON.stringify(r.out)}`);
}

const dbOk = copia("so-rust");
semear(dbOk, { entradas: misto(AGORA) });
await soRust("sem_DATABASE_URL", { TAREFAS_TIMER_CUTOFF_PING: URL_PING }, { saida: 1, pingsEsperados: ["POST /uuid-falso/fail"] });
await soRust("banco_inexistente", { DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}`, TAREFAS_TIMER_CUTOFF_PING: URL_PING }, { saida: 1, pingsEsperados: ["POST /uuid-falso/fail"] });
await soRust("monitor_500", { DATABASE_URL: `file:${dbOk}`, TAREFAS_TIMER_CUTOFF_PING: URL_PING }, { saida: 0, pingsEsperados: ["POST /uuid-falso"], aviso: true, resposta: 500 });
await soRust("monitor_fora", { DATABASE_URL: `file:${dbOk}`, TAREFAS_TIMER_CUTOFF_PING: "http://127.0.0.1:1/x" }, { saida: 0, pingsEsperados: [], aviso: true });
await soRust("sem_monitor", { DATABASE_URL: `file:${dbOk}` }, { saida: 0, pingsEsperados: [], aviso: false });
await soRust("monitor_vazio", { DATABASE_URL: `file:${dbOk}`, TAREFAS_TIMER_CUTOFF_PING: "" }, { saida: 0, pingsEsperados: [], aviso: false });
await soRust("job_desconhecido", { DATABASE_URL: `file:${dbOk}`, TAREFAS_TIMER_CUTOFF_PING: URL_PING }, { saida: 2, pingsEsperados: [], args: ["nao-existe", String(AGORA)] });

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 7 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
