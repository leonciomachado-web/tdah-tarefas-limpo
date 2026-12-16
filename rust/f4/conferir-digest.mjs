// Projeto Rust, F4: confere `tarefas-jobs job digest` contra o job em TS.
//
// Mesmo método do conferir-checkin-noite.mjs. O ntfy é SEMPRE um servidor falso local.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-digest.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-digest-"));

const AGORA = Date.parse("2026-12-02T10:30:00Z"); // quarta, 07:30 em São Paulo
const HOJE = "2026-12-02";
const DIA = 86_400_000;
const ANTES = AGORA - 3_600_000;

// ---------- ntfy falso ----------
let pedidos = [];
let resposta = {};
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    const cab = [];
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      if (req.rawHeaders[i].toLowerCase() !== "connection") cab.push(`${req.rawHeaders[i].toLowerCase()}: ${req.rawHeaders[i + 1]}`);
    pedidos.push({ metodo: req.method, caminho: req.url, cab: cab.sort(), corpo: Buffer.concat(partes).toString("utf8") });
    if (resposta.redireciona && !req.url.startsWith("/novo")) {
      res.writeHead(302, { location: "/novo" });
      return res.end();
    }
    res.writeHead(resposta.status ?? 200, resposta.cab ?? {});
    res.end(resposta.corpo ?? "");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const URL_FALSA = `http://127.0.0.1:${srv.address().port}/pub`;
const N = { NTFY_URL: URL_FALSA };

// ---------- utilidades ----------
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

function copia(nome) {
  const destino = path.join(tmp, `${nome}.db`);
  const db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${destino.replace(/'/g, "''")}'`);
  db.close();
  return destino;
}

const NOVAS = ["JobRun", "TaskOcorrencia"];

function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  for (const t of ["TaskOcorrencia", "Suggestion", "EmailDigestItem", "Task"]) db.exec(`delete from "${t}"`);
  db.exec(`delete from "JobRun" where "jobName" = 'digest'`);
  const task = db.prepare(
    `insert into "Task" ("id", "title", "workspace", "status", "order", "plannedFor", "deadline", "frequency", "everyX", "startDate", "repeatDays", "createdAt", "updatedAt") values (?, ?, 'produtos', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  );
  (c.tasks ?? []).forEach((x, i) =>
    task.run(`t${i}`, `Segredo ${i}`, x.status ?? "todo", i, x.plannedFor ?? null, x.deadline ?? null, x.frequency ?? null,
      x.everyX ?? (x.frequency ? 1 : null), x.startDate ?? (x.frequency ? "2026-01-02" : null), x.repeatDays ?? null,
      x.criada ?? ANTES, x.updatedAt ?? ANTES),
  );
  const ev = db.prepare(`insert into "TaskEvento" ("id", "taskId", "campo", "valorNovo", "origem", "createdAt") values (?, ?, 'status', 'todo', 'ui', ?)`);
  (c.eventos ?? []).forEach(([t, em], i) => ev.run(`e${i}`, t, em));
  const sug = db.prepare(
    `insert into "Suggestion" ("id", "taskId", "kind", "value", "rationale", "status", "createdAt") values (?, ?, 'plannedFor', '2026-12-09', 'Segredo', ?, ?)`,
  );
  (c.sugestoes ?? []).forEach((s, i) => sug.run(`s${i}`, s.task === undefined ? "t0" : s.task, s.status ?? "pending", s.em ?? ANTES));
  const mail = db.prepare(
    `insert into "EmailDigestItem" ("id", "account", "messageId", "remetente", "assunto", "recebidoEm", "classificacao", "resumo", "status", "createdAt") values (?, 'pessoal', ?, 'Segredo', 'Segredo', ?, 'responder', 'Segredo', ?, ?)`,
  );
  (c.emails ?? []).forEach((e, i) => mail.run(`m${i}`, `msg${i}`, ANTES, e.status ?? "pendente", e.em));
  const run = db.prepare(
    `insert into "JobRun" ("id", "jobName", "scheduledFor", "startedAt", "finishedAt", "status", "detail") values (?, ?, ?, ?, ?, ?, 'semente')`,
  );
  (c.runs ?? []).forEach((r, i) => run.run(`semente${i}`, r.job ?? "digest", r.dia, r.em ?? ANTES - DIA, ANTES, r.status ?? "ok"));
  const oc = db.prepare(`insert into "TaskOcorrencia" ("id", "taskId", "date", "isDue", "completed", "pausado", "createdAt") values (?, ?, ?, 0, 1, 1, ?)`);
  (c.ocorrencias ?? []).forEach(([t, d], i) => oc.run(`o${i}`, t, d, ANTES));
  if (c.sql) db.exec(c.sql);
  const antes = Object.fromEntries(NOVAS.map((t) => [t, new Set(db.prepare(`select "id" from "${t}"`).all().map((r) => r.id))]));
  db.close();
  return antes;
}

function despejar(arquivo, antes, c) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all()
    .map((t) => t.name);
  let s = "";
  const novas = Object.fromEntries(NOVAS.map((t) => [t, []]));
  const relogio = (v) => (v == null ? null : `<relogio:${typeof v}>`);
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (NOVAS.includes(t))
      linhas = linhas.map((l) => {
        if (antes[t].has(l.id)) return l;
        novas[t].push(l);
        const o = { ...l, id: "<id>" };
        for (const k of ["startedAt", "finishedAt", "createdAt"]) if (k in o) o[k] = relogio(o[k]);
        if (t === "JobRun" && c.detalheDifere) o.detail = "<difere>";
        return o;
      });
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns: novas.JobRun, ocorrencias: novas.TaskOcorrencia };
}

// ---------- cenários ----------
// `texto` = mensagem enviada (null = nada a avisar); `oc` = "task|dia" gravados.
const msg = (texto, x = {}) => ({ status: "ok", pedidos: texto ? 1 : 0, detalhe: texto ?? "nada digno de nota hoje", ...x });
const hojeT = [{ plannedFor: HOJE }];
const diaria = { frequency: "daily" };
const trava = (op, tabela) => `create trigger trava before ${op} on "${tabela}" begin select raise(abort, 'bloqueado'); end;`;
const falhou = { status: "error", saida: 1 };
const ontemOk = [{ dia: "2026-12-01" }];
const tresDias = [{ dia: "2026-11-29" }];

const cenarios = [
  { nome: "vazio", ...msg(null) },
  { nome: "atrasada_e_hoje", tasks: [{ plannedFor: "2026-12-01" }, { deadline: HOJE }, { plannedFor: HOJE, deadline: "2026-11-01" }, { plannedFor: "2026-12-03" }, {}, { plannedFor: "2026-11-01", status: "done" }, { plannedFor: HOJE, status: "waiting" }], ...msg("Atrasadas: 1. Hoje: 3.") },
  { nome: "recorrencias", tasks: [diaria, { ...diaria, everyX: 2, startDate: "2026-11-30" }, { ...diaria, everyX: 2, startDate: "2026-12-01" }, { frequency: "weekly", repeatDays: '["qua"]' }, { frequency: "weekly", repeatDays: '["seg"]' }, { frequency: "weekly" }, { frequency: "monthly", startDate: "2026-10-02" }, { frequency: "yearly", startDate: "2025-12-02" }, { frequency: "yearly", startDate: "2025-11-02" }, { ...diaria, startDate: "2026-12-03" }, { ...diaria, status: "done" }], runs: [{ dia: HOJE }], oc: ["t0|2026-12-01", "t2|2026-12-01"], ...msg("Recorrentes hoje: 5.") },
  { nome: "sugestoes", tasks: [{}, { updatedAt: AGORA }], sugestoes: [{}, { task: "t1" }, { task: null }, { status: "rejected" }], ...msg("Sugestões esperando: 2.") },
  { nome: "estagnadas", tasks: [{ criada: AGORA - 30 * DIA }, { criada: AGORA - 30 * DIA + 1 }, { criada: AGORA - 99 * DIA, status: "waiting" }, { criada: AGORA - 99 * DIA, status: "done" }, { criada: AGORA - 99 * DIA }, { criada: AGORA - 99 * DIA }], eventos: [["t4", AGORA - DIA], ["t4", AGORA - 90 * DIA], ["t5", AGORA - 40 * DIA]], ...msg("Estagnadas 30+ dias: 2.") },
  { nome: "email_primeira_vez_24h", emails: [{ em: AGORA - DIA }, { em: AGORA - DIA + 1 }, { em: ANTES, status: "revisado" }], ...msg("E-mails novos no digest: 1.") },
  { nome: "email_desde_o_anterior", runs: [{ dia: "2026-12-01", em: AGORA - 3 * DIA }, { dia: "2026-11-30", em: AGORA - 9 * DIA }, { dia: "2026-12-01", status: "error", em: ANTES }], emails: [{ em: AGORA - 2 * DIA }, { em: AGORA - 4 * DIA }], ...msg("E-mails novos no digest: 1.") },
  { nome: "tudo_junto", tasks: [{ plannedFor: "2026-12-01", criada: AGORA - 40 * DIA }, { plannedFor: HOJE }, diaria], sugestoes: [{}], emails: [{ em: ANTES }], runs: ontemOk, oc: ["t2|2026-12-01"], ...msg("Atrasadas: 1. Hoje: 1. Recorrentes hoje: 1. Sugestões esperando: 1. Estagnadas 30+ dias: 1. E-mails novos no digest: 1.") },
  { nome: "backfill_tres_dias", tasks: [diaria, { ...diaria, startDate: "2026-12-01" }, { ...diaria, status: "done" }], runs: tresDias, oc: ["t0|2026-11-29", "t0|2026-11-30", "t0|2026-12-01", "t1|2026-12-01"], ...msg("Recorrentes hoje: 2.") },
  { nome: "backfill_sem_anterior_so_ontem", tasks: [diaria], oc: ["t0|2026-12-01"], ...msg("Recorrentes hoje: 1.") },
  { nome: "backfill_nao_mexe_no_que_existe", tasks: [diaria], runs: tresDias, ocorrencias: [["t0", "2026-11-30"]], oc: ["t0|2026-11-29", "t0|2026-12-01"], ...msg("Recorrentes hoje: 1.") },
  { nome: "backfill_vira_o_ano", tasks: [diaria], agora: Date.parse("2027-01-01T10:30:00Z"), runs: [{ dia: "2026-12-30" }], oc: ["t0|2026-12-30", "t0|2026-12-31"], ...msg("Recorrentes hoje: 1.") },
  { nome: "ok_de_hoje_nao_impede", tasks: hojeT, runs: [{ dia: HOJE }], ...msg("Hoje: 1.") },
  { nome: "meia_noite", tasks: hojeT, agora: Date.parse("2026-12-02T03:00:00Z"), ...msg("Hoje: 1.") },
  { nome: "onze_e_59", tasks: hojeT, agora: Date.parse("2026-12-02T14:59:59.999Z"), ...msg("Hoje: 1.") },
  { nome: "meio_dia", tasks: [...hojeT, diaria], agora: Date.parse("2026-12-02T15:00:00Z"), status: "skipped_stale", pedidos: 0, detalhe: "corte de horário (12h)" },
  { nome: "vinte_e_tres", agora: Date.parse("2026-12-03T02:59:00Z"), status: "skipped_stale", pedidos: 0, detalhe: "corte de horário (23h)" },
  { nome: "token_e_topico", tasks: hojeT, env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" }, ...msg("Hoje: 1.") },
  { nome: "ntfy_500", tasks: [...hojeT, diaria], oc: ["t1|2026-12-01"], resposta: { status: 500 }, ...falhou, pedidos: 1, detalhe: "ntfy responded 500" },
  { nome: "sem_NTFY_URL", tasks: hojeT, env: {}, ...falhou, pedidos: 0, detalhe: "NTFY_URL not configured; nothing can be sent" },
  { nome: "sem_NTFY_URL_sem_nada", env: {}, ...msg(null) },
  { nome: "rede_fora", tasks: hojeT, env: { NTFY_URL: "http://127.0.0.1:1/x" }, ...falhou, pedidos: 0, detalhe: "fetch failed" },
  { nome: "repeatDays_quebrado", tasks: [{ frequency: "weekly", repeatDays: "[" }], ...falhou, pedidos: 0, detalheDifere: true },
  { nome: "erro_na_ocorrencia", tasks: [diaria], sql: trava("insert", "TaskOcorrencia"), ...falhou, pedidos: 0, detalheDifere: true },
  { nome: "erro_no_jobrun", tasks: hojeT, sql: trava("insert", "JobRun"), status: null, saida: 1, pedidos: 0, semJobRun: true },
  { nome: "erro_ao_finalizar", tasks: hojeT, sql: trava("update", "JobRun"), status: null, saida: 1, pedidos: 1, emAndamento: true },
];

let falhas = 0;
const falha = (m) => {
  falhas++;
  console.log(`  FALHA: ${m}`);
};
for (const c of cenarios.map((x) => ({ ...x, job: "digest" }))) {
  console.log(`cenário ${c.job} ${c.nome}`);
  const agora = c.agora ?? AGORA;
  const env = c.env ?? N;
  const [dbTs, dbRs] = [copia(`${c.job}-${c.nome}-ts`), copia(`${c.job}-${c.nome}-rs`)];
  const antesTs = semear(dbTs, c);
  const antesRs = semear(dbRs, c);
  resposta = c.resposta ?? {};

  pedidos = [];
  const ts = await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", c.job, String(agora)], ambiente({ ...env, DATABASE_URL: `file:${dbTs}` }));
  const pedidosTs = pedidos;
  pedidos = [];
  const rs = await rodar(exe, [c.job, String(agora)], ambiente({ ...env, DATABASE_URL: `file:${dbRs}` }));
  const pedidosRs = pedidos;

  const saida = c.saida ?? 0;
  if (ts.code !== saida) falha(`TS saiu com ${ts.code}, esperado ${saida} (stderr: ${ts.err.slice(0, 300)})`);
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code} (stderr: ${rs.err.slice(0, 300)})`);
  const esperada = c.status === null ? "" : `job-${c.job}: ${c.status}`;
  if (ts.out.trim() !== esperada) falha(`linha do TS: ${JSON.stringify(ts.out)}`);
  if (rs.out.trim() !== ts.out.trim()) falha(`linha: TS ${JSON.stringify(ts.out)}, Rust ${JSON.stringify(rs.out)}`);

  if (JSON.stringify(pedidosRs) !== JSON.stringify(pedidosTs)) falha(`pedidos ao ntfy: TS ${JSON.stringify(pedidosTs)}\n         Rust ${JSON.stringify(pedidosRs)}`);
  if (pedidosTs.length !== c.pedidos) falha(`pedidos do TS: ${pedidosTs.length}, esperado ${c.pedidos}`);

  for (const p of pedidosTs) if (p.corpo.includes("Segredo")) falha("texto privado foi ao ntfy");
  const a = despejar(dbTs, antesTs, c), b = despejar(dbRs, antesRs, c);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  for (const [lado, d] of [["TS", a], ["Rust", b]]) {
    const oc = d.ocorrencias.map((o) => `${o.taskId}|${o.date}`).sort();
    if (JSON.stringify(oc) !== JSON.stringify([...(c.oc ?? [])].sort())) falha(`ocorrências no ${lado}: ${JSON.stringify(oc)}`);
    const r = d.jobruns;
    if (c.semJobRun) {
      if (r.length) falha(`JobRun no ${lado}: ${JSON.stringify(r)}`);
      continue;
    }
    // Em andamento: o status e o detail são os que `iniciar` grava.
    const fechado = !c.emAndamento;
    if (
      r.length !== 1 || r[0].jobName !== c.job || (r[0].finishedAt != null) !== fechado ||
      (fechado && r[0].status !== c.status) || (fechado && !r[0].detail) ||
      (fechado && c.detalhe !== undefined && r[0].detail !== c.detalhe)
    )
      falha(`JobRun do ${lado}: ${JSON.stringify(r)}`);
  }
}

// ---------- só Rust ----------
for (const [nome, env] of [["sem_DATABASE_URL", N], ["banco_inexistente", { ...N, DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` }]]) {
  console.log(`rust digest ${nome}`);
  pedidos = [];
  const r = await rodar(exe, ["digest", String(AGORA)], ambiente(env));
  if (r.code !== 1 || pedidos.length || r.out.trim()) falha(`saída ${r.code}, pedidos ${pedidos.length}, stdout ${JSON.stringify(r.out)}`);
}

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 2 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
