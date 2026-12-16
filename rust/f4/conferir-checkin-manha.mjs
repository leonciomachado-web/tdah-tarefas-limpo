// Projeto Rust, F4: confere `tarefas-jobs job checkin-manha-envio` e
// `...-leitura` contra os jobs em TS.
//
// Cada cenário parte de duas cópias (`VACUUM INTO`) do rust/f0/base.db, semeia
// Settings e JobRun sintéticos, roda TS e Rust com o MESMO relógio fixo e compara:
// banco inteiro (linhas novas de JobRun e PerfilObservacao sem id nem relógio),
// linha impressa, código de saída e cada pedido que chegou ao ntfy (método,
// caminho, cabeçalhos menos `connection` e corpo). `detalheDifere`: o texto do
// erro é do V8 ou do Prisma; só o `detail` fica fora da comparação.
//
// O ntfy é SEMPRE um servidor falso local (decisão 4 da F4): toda variável
// NTFY_* do ambiente real é apagada dos filhos antes de pôr a URL falsa.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-checkin-manha.mjs [caminho/do/conferir-job.exe]
import { DatabaseSync } from "node:sqlite";
import { spawn } from "node:child_process";
import http from "node:http";
import zlib from "node:zlib";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "../..");
const base = path.join(raiz, "rust/f0/base.db");
const exe = process.argv[2] ?? path.join(raiz, "rust/tarefas-jobs/target/debug/conferir-job.exe");
const tsx = path.join(raiz, "node_modules/tsx/dist/cli.mjs");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-checkin-"));

const AGORA = Date.parse("2026-12-02T11:00:00Z"); // 08:00 em São Paulo
const HOJE = "2026-12-02";
const ENVIADO = AGORA - 3_600_000 + 999; // fração de segundo: o since arredonda para baixo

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

function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  db.exec(`delete from "JobRun" where "jobName" like 'checkin-manha%'`);
  db.exec(`insert into "Settings" ("id") values (1) on conflict do nothing`);
  db.prepare(`update "Settings" set "workStart" = ? where "id" = 1`).run(c.workStart ?? "08:00");
  const ins = db.prepare(
    `insert into "JobRun" ("id", "jobName", "scheduledFor", "startedAt", "finishedAt", "status", "detail") values (?, ?, ?, ?, ?, ?, ?)`,
  );
  (c.runs ?? []).forEach((r, i) =>
    ins.run(`semente${i}`, r.job, r.dia ?? HOJE, r.em ?? ENVIADO, r.em ?? ENVIADO, r.status ?? "ok", "semente"),
  );
  if (c.sql) db.exec(c.sql);
  const ids = (t) => new Set(db.prepare(`select "id" from "${t}"`).all().map((r) => r.id));
  const antes = { JobRun: ids("JobRun"), PerfilObservacao: ids("PerfilObservacao") };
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
  const jobruns = [];
  const observacoes = [];
  const relogio = (v) => (v == null ? null : `<relogio:${typeof v}>`);
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (t === "JobRun")
      linhas = linhas.map((l) => {
        if (antes.JobRun.has(l.id)) return l;
        jobruns.push(l);
        const detail = c.detalheDifere ? "<difere>" : l.detail;
        return { ...l, id: "<id>", detail, startedAt: relogio(l.startedAt), finishedAt: relogio(l.finishedAt) };
      });
    if (t === "PerfilObservacao")
      linhas = linhas.map((l) => {
        if (antes.PerfilObservacao.has(l.id)) return l;
        observacoes.push(l);
        return { ...l, id: "<id>", createdAt: relogio(l.createdAt) };
      });
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns, observacoes };
}

// ---------- cenários ----------
const ENVIO = "checkin-manha-envio";
const LEITURA = "checkin-manha-leitura";

// `status` = o impresso (null = nada); `pedidos` = quantos chegaram ao ntfy.
const pula = { status: "skipped_stale", pedidos: 0 };
const manda = { status: "ok", pedidos: 1, detalhe: "pergunta enviada" };
const falhou = { status: "error", saida: 1 };
const envio = [
  { nome: "no_inicio_do_expediente", ...manda },
  { nome: "um_minuto_antes", workStart: "08:01", ...pula, detalhe: "antes do início do expediente (08:01)" },
  { nome: "um_ms_antes", agora: AGORA - 1, ...pula },
  { nome: "meia_noite_e_meia_sai", agora: Date.parse("2026-12-02T03:30:00Z"), workStart: "00:00", ...manda },
  { nome: "meia_noite_e_meia_antes", agora: Date.parse("2026-12-02T03:30:00Z"), workStart: "00:31", ...pula },
  { nome: "expediente_vazio", workStart: "", ...manda },
  { nome: "sem_linha_de_settings", sql: 'delete from "Settings"', agora: AGORA + 4 * 3_600_000, ...manda },
  { nome: "ja_enviado", runs: [{ job: ENVIO }], ...pula, detalhe: "já enviado hoje" },
  { nome: "ja_enviado_antes_do_expediente", workStart: "23:00", runs: [{ job: ENVIO }], ...pula, detalhe: "já enviado hoje" },
  { nome: "ok_de_ontem_nao_conta", runs: [{ job: ENVIO, dia: "2026-12-01" }], ...manda },
  { nome: "erro_e_pulado_de_hoje_nao_contam", runs: [{ job: ENVIO, status: "error" }, { job: ENVIO, status: "skipped_stale" }], ...manda },
  { nome: "token_e_topico", env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" }, ...manda },
  { nome: "ntfy_500", resposta: { status: 500 }, ...falhou, pedidos: 1, detalhe: "ntfy responded 500" },
  { nome: "sem_NTFY_URL", env: {}, ...falhou, pedidos: 0, detalhe: "NTFY_URL not configured; nothing can be sent" },
  { nome: "url_invalida", env: { NTFY_URL: "nao-e-url" }, ...falhou, pedidos: 0, detalhe: "Failed to parse URL from nao-e-url" },
  { nome: "rede_fora", env: { NTFY_URL: "http://127.0.0.1:1/x" }, ...falhou, pedidos: 0, detalhe: "fetch failed" },
  {
    nome: "erro_no_jobrun", status: null, saida: 1, pedidos: 0, semJobRun: true,
    sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'jobrun bloqueado'); end;`,
  },
  {
    nome: "erro_ao_finalizar", status: null, saida: 1, pedidos: 1, emAndamento: true,
    sql: `create trigger trava before update on "JobRun" begin select raise(abort, 'fim bloqueado'); end;`,
  },
].map((c) => ({ ...c, job: ENVIO }));

const msg = (message, extra = {}) => JSON.stringify({ id: "x", time: 1, event: "message", message, ...extra });
const corpo = (...linhas) => ({ corpo: linhas.join("\n") + "\n" });
const enviada = [{ job: ENVIO }];
const SEM = "check-in de manhã: sem resposta reconhecida hoje";
const NORMAL = "check-in de manhã: modo normal";
const DISF = "check-in de manhã: modo disfuncao";
const le = (nome, resposta, obs, extra = {}) => ({ nome, resposta, obs, detalhe: obs, runs: enviada, status: "ok", pedidos: 1, ...extra });
const quebra = (nome, resposta, extra = {}) => ({ nome, resposta, runs: enviada, ...falhou, pedidos: 1, detalheDifere: true, ...extra });
const gz = (conteudo) => ({ cab: { "content-encoding": "gzip" }, corpo: zlib.gzipSync(conteudo) });
const BOM = Buffer.from([0xef, 0xbb, 0xbf]);
const SINCE = Math.floor(ENVIADO / 1000);

const leitura = [
  le("normal", corpo(msg("normal")), NORMAL, { since: SINCE }),
  le("disfuncao", corpo(msg("disfuncao")), DISF),
  le("acento_e_maiuscula", corpo(msg("  DisFunÇÃO \n")), DISF),
  le("acento_decomposto", corpo(msg("disfunc\u0327a\u0303o")), DISF),
  le("nbsp_e_feff_na_mensagem", corpo(msg("\ufeff\u00a0normal\u2028")), NORMAL),
  le("u0085_nao_e_espaco", corpo(msg("normal\u0085")), SEM),
  le("com_ponto", corpo(msg("normal.")), SEM),
  le("primeira_vence", corpo(msg("disfuncao"), msg("normal")), DISF),
  le("pula_nao_reconhecida", corpo(msg("Modo normal ou disfunção hoje?"), msg("normal"), msg("disfuncao")), NORMAL),
  le("evento_que_nao_e_message", corpo(msg("normal", { event: "open" }), JSON.stringify({ event: "keepalive" }), msg("disfuncao")), DISF),
  le("sem_message_e_message_null", corpo(JSON.stringify({ event: "message" }), msg(null), msg("normal")), NORMAL),
  le("corpo_vazio", { corpo: "" }, SEM),
  le("so_linhas_em_branco", { corpo: "\n  \r\n\u00a0\n\ufeff\n\t\n" }, SEM),
  le("crlf", { corpo: msg("x", { event: "open" }) + "\r\n" + msg("normal") + "\r\n" }, NORMAL),
  le("escalares_e_listas", corpo("5", '"x"', "[]", "true", "{}", msg("normal")), NORMAL),
  le("chave_repetida", corpo('{"event":"open","event":"message","message":"disfuncao","message":"normal"}'), NORMAL),
  le("numero_depois_da_reconhecida", corpo(msg("normal"), msg(7)), NORMAL),
  le("gzip", gz(msg("disfuncao") + "\n"), DISF),
  le("deflate", { cab: { "content-encoding": "deflate" }, corpo: zlib.deflateSync(msg("normal")) }, NORMAL),
  le("bom", { corpo: Buffer.concat([BOM, Buffer.from(msg("normal"))]) }, NORMAL),
  le("gzip_com_bom", gz(Buffer.concat([BOM, Buffer.from(msg("normal"))])), NORMAL),
  le("utf8_invalido", { corpo: Buffer.concat([Buffer.from('{"event":"message","message":"'), Buffer.from([0xff, 0xfe]), Buffer.from('"}\n' + msg("normal"))]) }, NORMAL),
  le("redirecionamento", { redireciona: true, ...corpo(msg("normal")) }, NORMAL, { pedidos: 2 }),
  le("dois_envios_vale_o_mais_antigo", corpo(msg("normal")), NORMAL, { runs: [{ job: ENVIO, em: ENVIADO + 600_000 }, { job: ENVIO, em: ENVIADO }], since: SINCE }),
  le("barras_no_fim_da_url", corpo(msg("normal")), NORMAL, { env: { NTFY_URL: `${URL_FALSA}///` } }),
  le("token_e_topico", corpo(msg("normal")), NORMAL, { env: { ...N, NTFY_TOKEN: "tok-falso", NTFY_TOPIC: "outro" } }),
  le("topico_vazio", corpo(msg("normal")), NORMAL, { env: { ...N, NTFY_TOPIC: "" } }),
  le("topico_com_espaco_e_acento", corpo(msg("normal")), NORMAL, { env: { ...N, NTFY_TOPIC: "a b ç" } }),
  le("topico_com_interrogacao", corpo(msg("normal")), NORMAL, { env: { ...N, NTFY_TOPIC: "a?b" } }),
  le("topico_com_cerquilha", corpo(msg("normal")), NORMAL, { env: { ...N, NTFY_TOPIC: "a#b" } }),
  { nome: "ja_lido", runs: [{ job: ENVIO }, { job: LEITURA }], ...pula, detalhe: "já lido hoje" },
  { nome: "sem_envio", ...pula, detalhe: "pergunta de hoje ainda não foi enviada" },
  { nome: "envio_de_ontem", runs: [{ job: ENVIO, dia: "2026-12-01" }], ...pula, detalhe: "pergunta de hoje ainda não foi enviada" },
  { nome: "envio_com_erro", runs: [{ job: ENVIO, status: "error" }], ...pula },
  { nome: "ntfy_404", runs: enviada, resposta: { status: 404 }, ...falhou, pedidos: 1, detalhe: "ntfy responded 404" },
  { nome: "ntfy_500", runs: enviada, resposta: { status: 500 }, ...falhou, pedidos: 1, detalhe: "ntfy responded 500" },
  { nome: "sem_NTFY_URL", runs: enviada, env: {}, ...falhou, pedidos: 0, detalhe: "NTFY_URL not configured; nothing can be read" },
  { nome: "url_invalida", runs: enviada, env: { NTFY_URL: "nao-e-url/" }, ...falhou, pedidos: 0, detalhe: `Failed to parse URL from nao-e-url/tarefas-digest/json?poll=1&since=${SINCE}` },
  { nome: "rede_fora", runs: enviada, env: { NTFY_URL: "http://127.0.0.1:1" }, ...falhou, pedidos: 0, detalhe: "fetch failed" },
  quebra("linha_malformada_depois_da_resposta", corpo(msg("normal"), "{quebrada")),
  quebra("linha_null", corpo(msg("normal"), "null")),
  quebra("message_numero_antes", corpo(msg(7), msg("normal"))),
  quebra("gzip_corrompido", { cab: { "content-encoding": "gzip" }, corpo: "isto nao e gzip" }),
  quebra("erro_na_observacao", corpo(msg("normal")), {
    sql: `create trigger trava before insert on "PerfilObservacao" begin select raise(abort, 'obs bloqueada'); end;`,
  }),
  {
    nome: "erro_ao_finalizar", runs: enviada, resposta: corpo(msg("normal")), status: null, saida: 1, pedidos: 1, emAndamento: true, obs: NORMAL,
    sql: `create trigger trava before update on "JobRun" begin select raise(abort, 'fim bloqueado'); end;`,
  },
].map((c) => ({ ...c, job: LEITURA }));

let falhas = 0;
const falha = (m) => {
  falhas++;
  console.log(`  FALHA: ${m}`);
};

for (const c of [...envio, ...leitura]) {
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
  if (c.since !== undefined && !pedidosTs[0]?.caminho.endsWith(`since=${c.since}`)) falha(`since: ${pedidosTs[0]?.caminho}`);

  const a = despejar(dbTs, antesTs, c), b = despejar(dbRs, antesRs, c);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.job}-${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  for (const [lado, d] of [["TS", a], ["Rust", b]]) {
    const obs = d.observacoes.map((o) => `${o.origem}|${o.texto}`);
    const obsEsperada = c.obs === undefined ? [] : [`check-in-manha|${c.obs}`];
    if (JSON.stringify(obs) !== JSON.stringify(obsEsperada)) falha(`observações no ${lado}: ${JSON.stringify(obs)}`);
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
for (const job of [ENVIO, LEITURA]) {
  await soRust(job, "sem_DATABASE_URL", N);
  await soRust(job, "banco_inexistente", { ...N, DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` });
}

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${envio.length} (envio) + ${leitura.length} (leitura) cenários TS x Rust e 4 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
