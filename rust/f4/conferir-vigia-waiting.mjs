// Projeto Rust, F4: confere `tarefas-jobs job vigia-waiting` contra o job em TS.
//
// Cada cenário parte de uma cópia (`VACUUM INTO`) do rust/f0/base.db, troca as
// tarefas `waiting` por sementes sintéticas, roda o TS numa cópia e o Rust na
// outra com o MESMO relógio fixo, e compara: banco inteiro (JobRun novo sem
// id/startedAt/finishedAt; o `detail` entra inteiro; `updatedAt` mudado vira o
// seu TIPO), linha impressa, código de saída e cada pedido que chegou ao ntfy
// (método, caminho, cabeçalhos menos `connection` e os bytes do corpo).
//
// O ntfy é SEMPRE um servidor falso local (decisão 4 da F4): toda variável
// NTFY_* do ambiente real é apagada dos filhos antes de pôr a URL falsa.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-vigia-waiting.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-waiting-"));

const AGORA = Date.parse("2026-12-02T11:00:00Z"); // 08:00 em São Paulo
const VIRADA = Date.parse("2026-12-02T03:00:00Z") - 1; // 01/12 23:59:59.999 em São Paulo
const HOJE = "2026-12-02";
const AMANHA = "2026-12-03";
const SEMENTE_MS = Date.parse("2026-11-01T12:00:00Z");

// ---------- ntfy falso ----------
let pedidos = [];
let resposta = 200;
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    const cab = [];
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      if (req.rawHeaders[i].toLowerCase() !== "connection") cab.push(`${req.rawHeaders[i].toLowerCase()}: ${req.rawHeaders[i + 1]}`);
    pedidos.push({ metodo: req.method, caminho: req.url, cab: cab.sort(), corpo: Buffer.concat(partes).toString("utf8") });
    res.statusCode = resposta;
    res.end("{}");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const N = { NTFY_URL: `http://127.0.0.1:${srv.address().port}/publicar` };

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

// Tarefa semeada: o que não vier fica no padrão (waiting, sem data, sem frequência).
// A posição na lista é a ordem de INSERÇÃO.
function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  db.exec(`update "Task" set "status" = 'todo' where "status" = 'waiting'`);
  const ins = db.prepare(
    `insert into "Task" ("id", "title", "workspace", "status", "order", "createdAt", "updatedAt", "plannedFor", "deadline", "frequency")
     values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  );
  (c.tarefas ?? []).forEach((t, i) =>
    ins.run(
      t.id, t.titulo ?? `tarefa ${t.id}`, t.ws ?? "produtos", t.status ?? "waiting", t.ordem ?? i,
      t.criada ?? SEMENTE_MS + i, SEMENTE_MS, t.p ?? null, t.d ?? null, t.f ?? null,
    ),
  );
  if (c.sql) db.exec(c.sql);
  const antes = {
    task: new Map(db.prepare(`select "id", "updatedAt" from "Task"`).all().map((r) => [r.id, r.updatedAt])),
    jobrun: new Set(db.prepare(`select "id" from "JobRun"`).all().map((r) => r.id)),
  };
  db.close();
  return antes;
}

function despejar(arquivo, antes) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all()
    .map((t) => t.name);
  let s = "";
  const jobruns = [];
  const tarefas = new Map();
  const mudadas = [];
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (t === "JobRun") {
      linhas = linhas.map((l) => {
        if (antes.jobrun.has(l.id)) return l;
        jobruns.push(l);
        return { ...l, id: "<id>", startedAt: `<relogio:${typeof l.startedAt}>`, finishedAt: l.finishedAt == null ? null : `<relogio:${typeof l.finishedAt}>` };
      });
    }
    if (t === "Task") {
      linhas = linhas.map((l) => {
        tarefas.set(l.id, l);
        if (l.updatedAt === antes.task.get(l.id)) return l;
        mudadas.push(l.id);
        return { ...l, updatedAt: `<relogio:${typeof l.updatedAt}>` };
      });
    }
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns, tarefas, mudadas: mudadas.sort() };
}

const cabeca = (n) =>
  `${n} tarefa(s) em "aguardando" estavam no limbo e voltaram para a agenda. ` +
  `Em cada uma: confira se o que se espera já aconteceu, conclua, ou ponha uma nova data de verificação.\n`;

// ---------- cenários TS x Rust ----------
// esperado: `n` = reagendadas; `mudadas` = ids com plannedFor novo; `plano` = id -> plannedFor.
const tres = [
  // order e createdAt fora da ordem de inserção: a ordem das linhas da mensagem é a do plano.
  { id: "w_c", ordem: 9, criada: SEMENTE_MS + 5, ws: "financas" },
  { id: "w_a", ordem: 3, criada: SEMENTE_MS + 9, p: "2026-12-01" },
  { id: "w_b", ordem: 3, criada: SEMENTE_MS + 1, d: "2026-11-30" },
];
const cenarios = [
  { nome: "nada_em_waiting", tarefas: [], linha: "ok", n: 0, detalhe: "0 em waiting, todas com data em dia" },
  {
    nome: "todas_em_dia",
    tarefas: [
      { id: "w1", p: HOJE }, { id: "w2", p: AMANHA }, { id: "w3", d: HOJE },
      // plannedFor futuro com deadline vencido: a referência é o plannedFor.
      { id: "w4", p: "2027-01-01", d: "2026-01-01" },
    ],
    linha: "ok", n: 0, detalhe: "4 em waiting, todas com data em dia",
  },
  {
    nome: "fora_do_filtro",
    tarefas: [
      { id: "r1", f: "daily" }, { id: "t1", status: "todo", p: "2026-01-01" }, { id: "d1", status: "done" },
      { id: "x1", status: "Waiting" },
    ],
    linha: "ok", n: 0, detalhe: "0 em waiting, todas com data em dia",
  },
  { nome: "frequency_vazia_fica_fora", tarefas: [{ id: "f1", f: "" }], linha: "ok", n: 0, detalhe: "0 em waiting, todas com data em dia" },
  {
    nome: "sem_data", tarefas: [{ id: "w1", titulo: "ligar", ws: "atelier" }], linha: "reagendadas", n: 1, plano: { w1: AMANHA },
    mensagem: `${cabeca(1)}• [atelier] ligar: sem data nenhuma; reagendada para ${AMANHA}`,
  },
  {
    nome: "plannedFor_vencido", tarefas: [{ id: "w1", p: "2026-12-01", d: "2027-01-01" }], linha: "reagendadas", n: 1, plano: { w1: HOJE },
    mensagem: `${cabeca(1)}• [produtos] tarefa w1: data vencida (2026-12-01); reagendada para ${HOJE}`,
  },
  {
    nome: "deadline_vencido", tarefas: [{ id: "w1", d: "2026-11-30" }], linha: "reagendadas", n: 1, plano: { w1: HOJE },
    mensagem: `${cabeca(1)}• [produtos] tarefa w1: data vencida (2026-11-30); reagendada para ${HOJE}`,
  },
  { nome: "tres_em_ordem_do_plano", tarefas: tres, linha: "reagendadas", n: 3, plano: { w_c: AMANHA, w_a: HOJE, w_b: HOJE } },
  { nome: "vazio_e_ausente", tarefas: [{ id: "w1", p: "" }], linha: "reagendadas", n: 1, plano: { w1: AMANHA } },
  {
    nome: "plannedFor_vazio_deadline_vencido", tarefas: [{ id: "w1", p: "", d: "2026-11-30" }], linha: "reagendadas", n: 1, plano: { w1: HOJE },
    mensagem: `${cabeca(1)}• [produtos] tarefa w1: data vencida (); reagendada para ${HOJE}`,
  },
  { nome: "plannedFor_vazio_deadline_futuro", tarefas: [{ id: "w1", p: "", d: "2027-01-01" }], linha: "reagendadas", n: 1, plano: { w1: HOJE } },
  { nome: "deadline_vazio", tarefas: [{ id: "w1", d: "" }], linha: "reagendadas", n: 1, plano: { w1: AMANHA } },
  { nome: "data_que_nao_e_data", tarefas: [{ id: "w1", p: "amanha" }, { id: "w2", p: "0" }], linha: "reagendadas", n: 1, plano: { w2: HOJE } },
  {
    nome: "titulo_com_aspas_quebra_emoji",
    tarefas: [{ id: "w1", titulo: 'a "b" \\ c\nsegunda\tlinha 👍 ção \u0001', ws: "w] x" }],
    linha: "reagendadas", n: 1, plano: { w1: AMANHA },
  },
  { nome: "titulo_vazio", tarefas: [{ id: "w1", titulo: "" }], linha: "reagendadas", n: 1, plano: { w1: AMANHA } },
  { nome: "virada_do_dia", agora: VIRADA, dia: "2026-12-01", tarefas: [{ id: "w1" }, { id: "w2", p: "2026-12-01" }], linha: "reagendadas", n: 1, plano: { w1: HOJE } },
  { nome: "fim_do_ano", agora: Date.parse("2026-12-31T15:00:00Z"), dia: "2026-12-31", tarefas: [{ id: "w1" }], linha: "reagendadas", n: 1, plano: { w1: "2027-01-01" } },
  { nome: "fevereiro_bissexto", agora: Date.parse("2028-02-28T15:00:00Z"), dia: "2028-02-28", tarefas: [{ id: "w1" }], linha: "reagendadas", n: 1, plano: { w1: "2028-02-29" } },
  { nome: "fevereiro_comum", agora: Date.parse("2027-02-28T15:00:00Z"), dia: "2027-02-28", tarefas: [{ id: "w1" }], linha: "reagendadas", n: 1, plano: { w1: "2027-03-01" } },
  {
    nome: "ntfy_500", tarefas: [{ id: "w1" }], resposta: 500, linha: "alerta_falhou", n: 1, saida: 1, plano: { w1: AMANHA },
    status: "error", detalhe: `${cabeca(1)}• [produtos] tarefa w1: sem data nenhuma; reagendada para ${AMANHA}\nntfy falhou: ntfy responded 500`,
  },
  { nome: "sem_NTFY_URL", tarefas: [{ id: "w1" }], env: {}, linha: "alerta_falhou", n: 1, saida: 1, plano: { w1: AMANHA }, status: "error", semPedido: true },
  { nome: "sem_NTFY_URL_sem_achado", tarefas: [], env: {}, linha: "ok", n: 0 },
  { nome: "NTFY_TOKEN_e_TOPIC", tarefas: [{ id: "w1" }], env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" }, linha: "reagendadas", n: 1, plano: { w1: AMANHA } },
  {
    // O 2º update falha: o 1º fica gravado, o JobRun fica "em andamento", nada sai.
    nome: "erro_no_meio_dos_updates", tarefas: [{ id: "w1", ordem: 1 }, { id: "w2", ordem: 2 }, { id: "w3", ordem: 3 }],
    sql: `create trigger trava before update on "Task" when new."id" = 'w2' begin select raise(abort, 'w2 travada'); end;`,
    linha: null, saida: 1, plano: { w1: AMANHA }, status: "error", detalhe: "em andamento", semPedido: true,
  },
  {
    // A linha some entre a consulta e o update (P2025 no Prisma).
    nome: "tarefa_some", tarefas: [{ id: "w1", ordem: 1 }, { id: "w2", ordem: 2 }],
    sql: `create trigger some after update on "Task" when new."id" = 'w1' begin delete from "Task" where "id" = 'w2'; end;`,
    linha: null, saida: 1, plano: { w1: AMANHA }, status: "error", detalhe: "em andamento", semPedido: true,
  },
  {
    nome: "erro_no_jobrun", tarefas: [{ id: "w1" }], linha: null, saida: 1, plano: {}, semJobRun: true, semPedido: true,
    sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'jobrun bloqueado'); end;`,
  },
  {
    nome: "erro_ao_finalizar", tarefas: [{ id: "w1" }], linha: null, saida: 1, plano: { w1: AMANHA }, detalhe: "em andamento",
    sql: `create trigger trava before update on "JobRun" begin select raise(abort, 'fim bloqueado'); end;`,
  },
];

let falhas = 0;
const falha = (msg) => {
  falhas++;
  console.log(`  FALHA: ${msg}`);
};

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  const agora = c.agora ?? AGORA;
  const env = c.env ?? N;
  const [dbTs, dbRs] = [copia(`${c.nome}-ts`), copia(`${c.nome}-rs`)];
  const antesTs = semear(dbTs, c);
  const antesRs = semear(dbRs, c);
  resposta = c.resposta ?? 200;

  pedidos = [];
  const ts = await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", "vigia-waiting", String(agora)], ambiente({ ...env, DATABASE_URL: `file:${dbTs}` }));
  const pedidosTs = pedidos;
  pedidos = [];
  const rs = await rodar(exe, ["vigia-waiting", String(agora)], ambiente({ ...env, DATABASE_URL: `file:${dbRs}` }));
  const pedidosRs = pedidos;

  const saida = c.saida ?? 0;
  if (ts.code !== saida) falha(`TS saiu com ${ts.code}, esperado ${saida} (stderr: ${ts.err.slice(0, 300)})`);
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code} (stderr: ${rs.err.slice(0, 300)})`);
  const esperada = c.linha === null ? null : `job-vigia-waiting: ${c.linha} (${c.n} reagendada(s))`;
  const linhaTs = ts.out.trim() || null;
  const linhaRs = rs.out.trim() || null;
  if (linhaTs !== esperada) falha(`linha do TS: ${JSON.stringify(linhaTs)}`);
  if (linhaRs !== linhaTs) falha(`linha: TS ${JSON.stringify(linhaTs)}, Rust ${JSON.stringify(linhaRs)}`);

  if (JSON.stringify(pedidosRs) !== JSON.stringify(pedidosTs)) falha(`pedidos ao ntfy: TS ${JSON.stringify(pedidosTs)}\n         Rust ${JSON.stringify(pedidosRs)}`);
  const quantos = c.semPedido || c.n === 0 ? 0 : 1;
  if (pedidosTs.length !== quantos) falha(`pedidos do TS: ${pedidosTs.length}, esperado ${quantos}`);
  if (c.mensagem !== undefined && JSON.parse(pedidosTs[0]?.corpo ?? "{}").message !== c.mensagem) falha(`mensagem do TS: ${pedidosTs[0]?.corpo}`);

  const a = despejar(dbTs, antesTs), b = despejar(dbRs, antesRs);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  for (const [lado, d] of [["TS", a], ["Rust", b]]) {
    if (c.plano !== undefined || c.n === 0) {
      const plano = c.plano ?? {};
      // `tarefa_some` apaga uma linha: ela não conta como mudada.
      if (JSON.stringify(d.mudadas) !== JSON.stringify(Object.keys(plano).sort())) falha(`mudadas no ${lado}: ${d.mudadas}`);
      for (const [id, dia] of Object.entries(plano)) {
        const l = d.tarefas.get(id);
        if (l?.plannedFor !== dia || typeof l?.updatedAt !== "number" || l.updatedAt < Date.now() - 10 * 60 * 1000)
          falha(`tarefa ${id} no ${lado}: ${JSON.stringify(l)}`);
      }
    }
    const r = d.jobruns;
    if (c.semJobRun) {
      if (r.length) falha(`JobRun no ${lado}: ${JSON.stringify(r)}`);
      continue;
    }
    const fechado = c.linha !== null;
    if (
      r.length !== 1 || r[0].jobName !== "vigia-waiting" || r[0].scheduledFor !== (c.dia ?? HOJE) ||
      (r[0].finishedAt != null) !== fechado || r[0].startedAt < Date.now() - 10 * 60 * 1000 ||
      (c.detalhe !== undefined && r[0].detail !== c.detalhe) || (c.status !== undefined && r[0].status !== c.status) ||
      (c.status === undefined && fechado && r[0].status !== "ok")
    )
      falha(`JobRun do ${lado}: ${JSON.stringify(r)}`);
  }
}

// ---------- só Rust ----------
async function soRust(nome, env) {
  console.log(`rust ${nome}`);
  pedidos = [];
  const r = await rodar(exe, ["vigia-waiting", String(AGORA)], ambiente(env));
  if (r.code !== 1) falha(`saída ${r.code}, esperado 1 (stderr: ${r.err.slice(0, 200)})`);
  if (pedidos.length) falha(`pedidos ao ntfy: ${JSON.stringify(pedidos)}`);
  if (r.out.trim()) falha(`stdout: ${JSON.stringify(r.out)}`);
}
await soRust("sem_DATABASE_URL", N);
await soRust("banco_inexistente", { ...N, DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` });

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 2 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
