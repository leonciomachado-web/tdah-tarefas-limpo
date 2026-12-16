// Projeto Rust, F4: confere `tarefas-jobs job checkin-noite-envio` e
// `...-fechamento` contra os jobs em TS.
//
// Mesmo método do conferir-checkin-manha.mjs: duas cópias (`VACUUM INTO`) do
// rust/f0/base.db, Settings, JobRun, Task e Suggestion sintéticos, mesmo relógio, e
// comparação do banco inteiro (linhas novas sem id nem relógio), linha impressa,
// código de saída e pedidos ao ntfy. O ntfy é SEMPRE um servidor falso local.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-checkin-noite.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-noite-"));

const AGORA = Date.parse("2026-12-02T21:00:00Z"); // 18:00 em São Paulo
const HOJE = "2026-12-02";
const AMANHA = "2026-12-03";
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

const NOVAS = ["JobRun", "PerfilObservacao", "Suggestion"];

// tarefas: [status, extras]. Todas previstas para HOJE, salvo `plannedFor`.
function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  db.exec(`delete from "JobRun" where "jobName" like 'checkin-noite%'`);
  db.prepare(`update "Task" set "plannedFor" = null where "plannedFor" = ?`).run(HOJE);
  db.exec(`insert into "Settings" ("id") values (1) on conflict do nothing`);
  db.prepare(`update "Settings" set "workEnd" = ? where "id" = 1`).run(c.workEnd ?? "18:00");
  const task = db.prepare(
    `insert into "Task" ("id", "title", "workspace", "status", "order", "plannedFor", "frequency", "createdAt", "updatedAt") values (?, ?, 'produtos', ?, ?, ?, ?, ?, ?)`,
  );
  (c.tasks ?? []).forEach(([status, x = {}], i) =>
    task.run(`t${i}`, `Segredo ${i}`, status, i, x.plannedFor === undefined ? HOJE : x.plannedFor, x.frequency ?? null, ANTES, x.updatedAt ?? ANTES),
  );
  const sug = db.prepare(
    `insert into "Suggestion" ("id", "taskId", "kind", "value", "rationale", "status", "createdAt") values (?, ?, ?, ?, 'semente', ?, ?)`,
  );
  (c.sugestoes ?? []).forEach((s, i) =>
    sug.run(`s${i}`, s.task ?? "t0", s.kind ?? "plannedFor", s.value ?? AMANHA, s.status ?? "pending", s.em ?? ANTES),
  );
  const run = db.prepare(
    `insert into "JobRun" ("id", "jobName", "scheduledFor", "startedAt", "finishedAt", "status", "detail") values (?, ?, ?, ?, ?, ?, 'semente')`,
  );
  (c.runs ?? []).forEach((r, i) => run.run(`semente${i}`, r.job, r.dia ?? HOJE, ANTES, ANTES, r.status ?? "ok"));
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
  return { s, jobruns: novas.JobRun, observacoes: novas.PerfilObservacao, sugestoes: novas.Suggestion };
}

// ---------- cenários ----------
const ENVIO = "checkin-noite-envio";
const FECHA = "checkin-noite-fechamento";

// `status` = o impresso (null = nada); `pedidos` = quantos chegaram ao ntfy;
// `sugestoes` = ids das tasks que ganharam sugestão nova; `obs` = texto novo.
const pula = { status: "skipped_stale", pedidos: 0 };
const falhou = { status: "error", saida: 1 };
const FIM = "Às 23:30 o app sugere passar para amanhã";
const texto = (a, d) => `${a} de ${d} tarefas de hoje em aberto. ${FIM}. Nada a fazer agora.`;
const comEspera = (a, d, w) => `${a} de ${d} tarefas de hoje em aberto, mais ${w} aguardando. ${FIM} só as abertas. Nada a fazer agora.`;
const manda = (detalhe) => ({ status: "ok", pedidos: 1, detalhe });
const nada = { status: "ok", pedidos: 0, detalhe: "nada pendente hoje" };
const DUAS = [["todo"], ["done"]];
const trava = (op, tabela) => `create trigger trava before ${op} on "${tabela}" begin select raise(abort, 'bloqueado'); end;`;

const envio = [
  { nome: "uma_de_duas", tasks: DUAS, ...manda(texto(1, 2)) },
  { nome: "todo_e_doing", tasks: [["todo"], ["doing"], ["done"]], ...manda(texto(2, 3)) },
  { nome: "com_aguardando", tasks: [["todo"], ["waiting"], ["waiting"], ["done"]], ...manda(comEspera(1, 2, 2)) },
  { nome: "so_aguardando", tasks: [["waiting"], ["done"]], ...nada },
  { nome: "tudo_feito", tasks: [["done"]], ...nada },
  { nome: "sem_tarefa", ...nada },
  { nome: "outro_dia_e_sem_data", tasks: [["todo", { plannedFor: AMANHA }], ["todo", { plannedFor: null }], ["todo", { plannedFor: "" }]], ...nada },
  { nome: "recorrente_conta", tasks: [["todo", { frequency: "daily" }]], ...manda(texto(1, 1)) },
  { nome: "um_ms_antes", tasks: DUAS, agora: AGORA - 1, ...pula, detalhe: "antes do fim do expediente (18:00)" },
  { nome: "expediente_vazio", tasks: DUAS, workEnd: "", ...manda(texto(1, 2)) },
  { nome: "ja_enviado", tasks: DUAS, runs: [{ job: ENVIO }], ...pula, detalhe: "já enviado hoje" },
  { nome: "ok_de_ontem_erro_e_pulado_nao_contam", tasks: DUAS, runs: [{ job: ENVIO, dia: "2026-12-01" }, { job: ENVIO, status: "error" }, { job: ENVIO, status: "skipped_stale" }], ...manda(texto(1, 2)) },
  { nome: "token_e_topico", tasks: DUAS, env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" }, ...manda(texto(1, 2)) },
  { nome: "ntfy_500", tasks: DUAS, resposta: { status: 500 }, ...falhou, pedidos: 1, detalhe: "ntfy responded 500" },
  { nome: "sem_NTFY_URL", tasks: DUAS, env: {}, ...falhou, pedidos: 0, detalhe: "NTFY_URL not configured; nothing can be sent" },
  { nome: "sem_NTFY_URL_sem_pendencia", env: {}, ...nada },
  { nome: "rede_fora", tasks: DUAS, env: { NTFY_URL: "http://127.0.0.1:1/x" }, ...falhou, pedidos: 0, detalhe: "fetch failed" },
  { nome: "erro_no_jobrun", tasks: DUAS, sql: trava("insert", "JobRun"), status: null, saida: 1, pedidos: 0, semJobRun: true },
  { nome: "erro_ao_finalizar", tasks: DUAS, sql: trava("update", "JobRun"), status: null, saida: 1, pedidos: 1, emAndamento: true },
].map((c) => ({ ...c, job: ENVIO }));

const reprio = (n) => `check-in de noite: ${n} tarefa(s) pendente(s) reprioritizada(s) para amanhã`;
const NENHUMA = "check-in de noite: nenhuma tarefa pendente";
const fecha = (nome, tasks, n, sugestoes, extra = {}) => {
  const obs = n ? reprio(n) : NENHUMA;
  return { nome, tasks, status: "ok", pedidos: 0, obs, detalhe: obs, sugestoes, ...extra };
};

const fechamento = [
  fecha("uma_pendente", DUAS, 1, ["t0"]),
  fecha("aguardando_fica_de_fora", [["todo"], ["waiting"], ["doing"]], 2, ["t0", "t2"]),
  fecha("so_aguardando", [["waiting"]], 0, []),
  fecha("sem_tarefa", [], 0, []),
  fecha("vira_o_ano", [["todo", { plannedFor: "2026-12-31" }]], 1, ["t0"], { agora: Date.parse("2026-12-31T21:00:00Z"), amanha: "2027-01-01" }),
  fecha("ja_tem_sugestao", [["todo"], ["todo"]], 2, ["t1"], { sugestoes_: [{ task: "t0" }] }),
  fecha("sugestao_obsoleta_nao_conta", [["todo", { updatedAt: AGORA - 10 }]], 1, ["t0"], { sugestoes_: [{ task: "t0" }] }),
  fecha("sugestao_no_mesmo_ms_conta", [["todo"]], 1, [], { sugestoes_: [{ task: "t0", em: ANTES }] }),
  fecha("sugestao_decidida_nao_conta", [["todo"]], 1, ["t0"], { sugestoes_: [{ status: "rejected" }] }),
  fecha("sugestao_de_outro_tipo_ou_valor", [["todo"]], 1, ["t0"], { sugestoes_: [{ kind: "deadline" }, { value: "2026-12-04" }] }),
  { nome: "um_ms_antes", tasks: DUAS, agora: AGORA - 1, ...pula, detalhe: "antes do fim do expediente (18:00)" },
  { nome: "ja_fechado", tasks: DUAS, runs: [{ job: FECHA }], ...pula, detalhe: "já fechado hoje" },
  { nome: "erro_na_sugestao", tasks: DUAS, sql: trava("insert", "Suggestion"), ...falhou, pedidos: 0, detalheDifere: true },
  { nome: "erro_na_observacao", tasks: DUAS, sql: trava("insert", "PerfilObservacao"), ...falhou, pedidos: 0, detalheDifere: true, sugestoes: ["t0"] },
  { nome: "erro_ao_finalizar", tasks: DUAS, sql: trava("update", "JobRun"), status: null, saida: 1, pedidos: 0, emAndamento: true, obs: reprio(1), sugestoes: ["t0"] },
].map(({ sugestoes_, sugestoes, ...c }) => ({ ...c, esperadas: sugestoes ?? [], sugestoes: sugestoes_, job: FECHA }));

let falhas = 0;
const falha = (m) => {
  falhas++;
  console.log(`  FALHA: ${m}`);
};

for (const c of [...envio, ...fechamento]) {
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

  const a = despejar(dbTs, antesTs, c), b = despejar(dbRs, antesRs, c);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  for (const [lado, d] of [["TS", a], ["Rust", b]]) {
    const obs = d.observacoes.map((o) => `${o.origem}|${o.texto}`);
    const obsEsperada = c.obs === undefined ? [] : [`check-in-noite|${c.obs}`];
    if (JSON.stringify(obs) !== JSON.stringify(obsEsperada)) falha(`observações no ${lado}: ${JSON.stringify(obs)}`);
    const novas = d.sugestoes.map((s) => `${s.taskId}|${s.kind}|${s.value}|${s.status}`).sort();
    const esperadas = (c.esperadas ?? []).map((t) => `${t}|plannedFor|${c.amanha ?? AMANHA}|pending`).sort();
    if (JSON.stringify(novas) !== JSON.stringify(esperadas)) falha(`sugestões no ${lado}: ${JSON.stringify(novas)}`);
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
async function soRust(job, nome, env) {
  console.log(`rust ${job} ${nome}`);
  pedidos = [];
  const r = await rodar(exe, [job, String(AGORA)], ambiente(env));
  if (r.code !== 1) falha(`saída ${r.code}, esperado 1 (stderr: ${r.err.slice(0, 200)})`);
  if (pedidos.length) falha(`pedidos ao ntfy: ${JSON.stringify(pedidos)}`);
  if (r.out.trim()) falha(`stdout: ${JSON.stringify(r.out)}`);
}
for (const job of [ENVIO, FECHA]) {
  await soRust(job, "sem_DATABASE_URL", N);
  await soRust(job, "banco_inexistente", { ...N, DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` });
}

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${envio.length} (envio) + ${fechamento.length} (fechamento) cenários TS x Rust e 4 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
