// Projeto Rust, F4: confere `tarefas-jobs job verificar-digest` contra o job em TS.
//
// Cada cenário parte de uma cópia (`VACUUM INTO`) do rust/f0/base.db, semeia
// JobRun de digest, roda o TS numa cópia e o Rust na outra com o MESMO relógio
// fixo, e compara: banco inteiro (JobRun novo sem id/startedAt/finishedAt; o
// `detail` entra inteiro, porque aqui é a mensagem do alerta e do erro do ntfy),
// linha impressa, código de saída e cada pedido que chegou ao ntfy (método,
// caminho, Content-Type, Authorization e os bytes do corpo; e, à parte, todos os
// cabeçalhos menos `connection`).
//
// O ntfy é SEMPRE um servidor falso local (decisão 4 da F4): toda variável
// NTFY_* do ambiente real é apagada dos filhos antes de pôr a URL falsa.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-verificar-digest.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-verif-"));

const AGORA = Date.parse("2026-12-02T11:00:00Z"); // 08:00 em São Paulo
const VIRADA = Date.parse("2026-12-02T03:00:00Z") - 1; // 01/12 23:59:59.999 em São Paulo

// ---------- ntfy falso ----------
let pedidos = [];
let cabecalhos = [];
let resposta = 200;
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    // Todos os cabeçalhos, nome em minúsculas, em ordem; `connection: keep-alive` fica de
    // fora (o Node manda, o hyper não; é o padrão do HTTP/1.1).
    const cab = [];
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      if (req.rawHeaders[i].toLowerCase() !== "connection") cab.push(`${req.rawHeaders[i].toLowerCase()}: ${req.rawHeaders[i + 1]}`);
    cabecalhos.push(cab.sort());
    pedidos.push({
      metodo: req.method,
      caminho: req.url,
      tipo: req.headers["content-type"] ?? null,
      auth: req.headers["authorization"] ?? null,
      corpo: Buffer.concat(partes).toString("hex"),
    });
    if (resposta === 302 && req.url !== "/destino") {
      res.statusCode = 302;
      res.setHeader("Location", "/destino");
    } else {
      res.statusCode = resposta === 302 ? 200 : resposta;
    }
    res.end("{}");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const URL_NTFY = `http://127.0.0.1:${srv.address().port}/publicar`;

// ---------- utilidades ----------
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/i.test(k)) delete env[k];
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
        if (idsBase.has(l.id) || l.id.startsWith("jr_semente_")) return l;
        jobruns.push(l);
        return { ...l, id: "<id>", startedAt: "<relogio>", finishedAt: l.finishedAt == null ? null : "<relogio>" };
      });
    }
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns };
}

// sementes: [jobName, scheduledFor, status]
function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  const ins = db.prepare(
    `insert into "JobRun" (id, jobName, scheduledFor, startedAt, finishedAt, status, detail)
     select ?, ?, ?, startedAt, finishedAt, ?, 'semente' from "JobRun" where jobName = 'digest' and status = 'ok' limit 1`,
  );
  (c.sementes ?? []).forEach(([job, dia, status], i) => ins.run(`jr_semente_${i}`, job, dia, status));
  if (c.sql) db.exec(c.sql);
  db.close();
}

const alerta = (dia) => `Alerta: o digest de ${dia} não foi confirmado.`;
const corpoHex = (topico, dia) =>
  Buffer.from(JSON.stringify({ topic: topico, title: "Tarefas — atenção", message: alerta(dia), priority: 4 })).toString("hex");
const pedidoPadrao = (dia, { topico = "tarefas-digest", auth = null, caminho = "/publicar" } = {}) => ({
  metodo: "POST",
  caminho,
  tipo: "application/json",
  auth,
  corpo: corpoHex(topico, dia),
});

// ---------- cenários TS x Rust ----------
const HOJE = "2026-12-02";
const ok = (dia = HOJE) => [["digest", dia, "ok"]];
const N = { NTFY_URL: URL_NTFY };
const cenarios = [
  { nome: "digest_ok", sementes: ok(), env: N, linha: "ok", saida: 0, pedidos: [], detalhe: "digest do dia confirmado", status: "ok" },
  { nome: "digest_ok_e_error", sementes: [["digest", HOJE, "error"], ...ok()], env: N, linha: "ok", saida: 0, pedidos: [], status: "ok" },
  { nome: "sem_digest_ntfy_200", env: N, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)], detalhe: alerta(HOJE), status: "error" },
  { nome: "digest_so_error", sementes: [["digest", HOJE, "error"]], env: N, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)] },
  { nome: "digest_ok_ontem", sementes: ok("2026-12-01"), env: N, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)] },
  { nome: "outro_job_ok", sementes: [["digestx", HOJE, "ok"], ["verificacao", HOJE, "ok"]], env: N, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)] },
  { nome: "ntfy_204", env: N, resposta: 204, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)] },
  { nome: "ntfy_302_segue", env: N, resposta: 302, linha: "alerta_enviado", saida: 0, pedidos: null },
  {
    nome: "ntfy_500", env: N, resposta: 500, linha: "alerta_falhou", saida: 1, pedidos: [pedidoPadrao(HOJE)],
    detalhe: `${alerta(HOJE)} Reenvio por ntfy também falhou: ntfy responded 500`, status: "error",
  },
  { nome: "ntfy_404", env: N, resposta: 404, linha: "alerta_falhou", saida: 1, pedidos: [pedidoPadrao(HOJE)] },
  {
    nome: "ntfy_fora_do_ar", env: { NTFY_URL: "http://127.0.0.1:1/x" }, linha: "alerta_falhou", saida: 1, pedidos: [],
    detalhe: `${alerta(HOJE)} Reenvio por ntfy também falhou: fetch failed`,
  },
  {
    // Endereço que não responde: os dois desistem em 10 s (undici: connect timeout).
    nome: "ntfy_conexao_pendurada", env: { NTFY_URL: "http://10.255.255.1/x" }, linha: "alerta_falhou", saida: 1, pedidos: [],
    detalhe: `${alerta(HOJE)} Reenvio por ntfy também falhou: fetch failed`, tempoMax: 20000,
  },
  {
    nome: "sem_NTFY_URL", env: {}, linha: "alerta_falhou", saida: 1, pedidos: [],
    detalhe: `${alerta(HOJE)} Reenvio por ntfy também falhou: NTFY_URL not configured; nothing can be sent`,
  },
  { nome: "NTFY_URL_vazio", env: { NTFY_URL: "" }, linha: "alerta_falhou", saida: 1, pedidos: [] },
  {
    nome: "NTFY_URL_invalida", env: { NTFY_URL: "nao-e-url" }, linha: "alerta_falhou", saida: 1, pedidos: [],
    detalhe: `${alerta(HOJE)} Reenvio por ntfy também falhou: Failed to parse URL from nao-e-url`,
  },
  { nome: "NTFY_TOPIC_definido", env: { ...N, NTFY_TOPIC: "outro-topico" }, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE, { topico: "outro-topico" })] },
  { nome: "NTFY_TOPIC_vazio", env: { ...N, NTFY_TOPIC: "" }, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE, { topico: "" })] },
  { nome: "NTFY_TOPIC_aspas", env: { ...N, NTFY_TOPIC: 'a"b\\c\té' }, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE, { topico: 'a"b\\c\té' })] },
  { nome: "NTFY_TOKEN", env: { ...N, NTFY_TOKEN: "tok-falso" }, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE, { auth: "Bearer tok-falso" })] },
  { nome: "NTFY_TOKEN_vazio", env: { ...N, NTFY_TOKEN: "" }, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao(HOJE)] },
  { nome: "virada_do_dia", agora: VIRADA, sementes: ok(HOJE), env: N, linha: "alerta_enviado", saida: 0, pedidos: [pedidoPadrao("2026-12-01")], dia: "2026-12-01" },
  { nome: "virada_do_dia_ok", agora: VIRADA, sementes: ok("2026-12-01"), env: N, linha: "ok", saida: 0, pedidos: [], dia: "2026-12-01" },
  {
    nome: "erro_no_jobrun", env: N, linha: null, saida: 1, pedidos: [],
    sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'jobrun bloqueado'); end;`,
  },
  {
    nome: "erro_ao_finalizar_alerta", env: N, linha: null, saida: 1, pedidos: [pedidoPadrao(HOJE)],
    sql: `create trigger trava before update on "JobRun" begin select raise(abort, 'fim bloqueado'); end;`,
  },
  {
    nome: "erro_ao_finalizar_ok", sementes: ok(), env: N, linha: null, saida: 1, pedidos: [],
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
  const [dbTs, dbRs] = [copia(`${c.nome}-ts`), copia(`${c.nome}-rs`)];
  semear(dbTs, c);
  semear(dbRs, c);
  resposta = c.resposta ?? 200;

  pedidos = [];
  cabecalhos = [];
  let t0 = Date.now();
  const ts = await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", "verificar-digest", String(agora)], ambiente({ ...c.env, DATABASE_URL: `file:${dbTs}` }));
  const tempoTs = Date.now() - t0;
  const pedidosTs = pedidos, cabTs = cabecalhos;
  pedidos = [];
  cabecalhos = [];
  t0 = Date.now();
  const rs = await rodar(exe, ["verificar-digest", String(agora)], ambiente({ ...c.env, DATABASE_URL: `file:${dbRs}` }));
  const tempoRs = Date.now() - t0;
  const pedidosRs = pedidos, cabRs = cabecalhos;
  if (c.tempoMax) {
    console.log(`  tempos: TS ${tempoTs} ms, Rust ${tempoRs} ms`);
    // Abaixo de 9 s o endereço falhou na hora: o cenário não testou o timeout.
    for (const [lado, t] of [["TS", tempoTs], ["Rust", tempoRs]]) if (t < 9000 || t > c.tempoMax) falha(`tempo do ${lado}: ${t} ms`);
  }
  if (JSON.stringify(cabRs) !== JSON.stringify(cabTs)) falha(`cabeçalhos: TS ${JSON.stringify(cabTs)}
         Rust ${JSON.stringify(cabRs)}`);

  if (ts.code !== c.saida) falha(`TS saiu com ${ts.code}, esperado ${c.saida} (stderr: ${ts.err.slice(0, 300)})`);
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code} (stderr: ${rs.err.slice(0, 300)})`);
  const esperada = c.linha === null ? null : `job-verificar-digest: ${c.linha}`;
  const linhaTs = ts.out.trim() || null;
  const linhaRs = rs.out.trim() || null;
  if (linhaTs !== esperada) falha(`linha do TS: ${JSON.stringify(linhaTs)}`);
  if (linhaRs !== linhaTs) falha(`linha: TS ${JSON.stringify(linhaTs)}, Rust ${JSON.stringify(linhaRs)}`);

  if (JSON.stringify(pedidosRs) !== JSON.stringify(pedidosTs)) falha(`pedidos ao ntfy: TS ${JSON.stringify(pedidosTs)}\n         Rust ${JSON.stringify(pedidosRs)}`);
  if (c.pedidos !== null && JSON.stringify(pedidosTs) !== JSON.stringify(c.pedidos)) falha(`pedidos do TS: ${JSON.stringify(pedidosTs)}`);
  if (c.pedidos === null && pedidosTs.length < 2) falha(`redirecionamento não seguido: ${JSON.stringify(pedidosTs)}`);

  const a = despejar(dbTs), b = despejar(dbRs);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  // JobRun `verificacao`: um só, do dia lógico certo, com hora real (não a injetada).
  if (c.nome !== "erro_no_jobrun") {
    for (const [lado, d] of [["TS", a], ["Rust", b]]) {
      const r = d.jobruns;
      const dia = c.dia ?? HOJE;
      const fechado = c.linha !== null;
      if (
        r.length !== 1 || r[0].jobName !== "verificacao" || r[0].scheduledFor !== dia ||
        (r[0].finishedAt != null) !== fechado || r[0].startedAt < Date.now() - 10 * 60 * 1000 ||
        (c.detalhe !== undefined && r[0].detail !== c.detalhe) || (c.status !== undefined && r[0].status !== c.status)
      )
        falha(`JobRun do ${lado}: ${JSON.stringify(r)}`);
    }
  } else if (a.jobruns.length + b.jobruns.length !== 0) falha("erro_no_jobrun gravou JobRun");
}

// ---------- só Rust ----------
async function soRust(nome, env, { saida, args = ["verificar-digest", String(AGORA)] }) {
  console.log(`rust ${nome}`);
  pedidos = [];
  const r = await rodar(exe, args, ambiente(env));
  if (r.code !== saida) falha(`saída ${r.code}, esperado ${saida} (stderr: ${r.err.slice(0, 200)})`);
  if (pedidos.length) falha(`pedidos ao ntfy: ${JSON.stringify(pedidos)}`);
  if (r.out.trim()) falha(`stdout: ${JSON.stringify(r.out)}`);
}
await soRust("sem_DATABASE_URL", N, { saida: 1 });
await soRust("banco_inexistente", { ...N, DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` }, { saida: 1 });

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 2 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
