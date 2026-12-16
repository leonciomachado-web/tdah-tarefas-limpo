// Projeto Rust, F4: confere `tarefas-jobs job sessoes-varredura` contra o job em TS.
//
// Cada cenário monta uma pasta SINTÉTICA de sidecars e duas cópias do
// rust/f0/base.db, roda o TS numa e o Rust na outra, e compara: banco inteiro
// (JobRun novo sem id/startedAt/finishedAt; o `detail` entra inteiro), linha,
// código de saída, ping e cada pedido ao ntfy (cabeçalhos menos `connection`).
//
// O ntfy e o monitor são SEMPRE servidores falsos locais. A pasta de sidecars é
// sempre do tmp: sidecar real traz id e cwd de sessões de outros trabalhos.
// A regra das 24 h usa o relógio real, então os cenários de idade usam
// Date.now() com folga de 1 h; o relógio injetado só dá o dia lógico.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-sessoes-varredura.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-sess-"));

const AGORA = Date.parse("2026-12-02T11:00:00Z"); // 08:00 em São Paulo
const VIRADA = Date.parse("2026-12-02T03:00:00Z") - 1; // 01/12 23:59:59.999 em São Paulo
const H = 3600_000;

// ---------- ntfy e monitor falsos ----------
let pedidos = [], pings = [], resposta = 200;
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    if (req.url.startsWith("/ping")) {
      pings.push(`${req.method} ${req.url}`);
      return res.end("ok");
    }
    const cab = [];
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      if (req.rawHeaders[i].toLowerCase() !== "connection") cab.push(`${req.rawHeaders[i].toLowerCase()}: ${req.rawHeaders[i + 1]}`);
    pedidos.push({ metodo: req.method, caminho: req.url, cab: cab.sort(), corpo: Buffer.concat(partes).toString("utf8") });
    res.statusCode = resposta;
    res.end("{}");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const PORTA = srv.address().port;
const URL_NTFY = `http://127.0.0.1:${PORTA}/publicar`;
const URL_PING = `http://127.0.0.1:${PORTA}/ping`;

// ---------- utilidades ----------
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env))
    if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/i.test(k) || /^(DATABASE_URL|CLAUDE_CONFIG_DIR|TAREFAS_SIDECAR_APROVACAO_DIR)$/i.test(k)) delete env[k];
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
  const novos = [];
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (t === "JobRun") {
      linhas = linhas.map((l) => {
        if (idsBase.has(l.id) || l.id.startsWith("jr_semente_")) return l;
        novos.push(l);
        return { ...l, id: "<id>", startedAt: "<relogio>", finishedAt: l.finishedAt == null ? null : "<relogio>" };
      });
    }
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, novos };
}

// sidecar: { id, json | cru, idadeMs, transcript: idade em ms relativa | "sumido", ext, pasta }
let contador = 0;
function montarPasta(destino, sidecars) {
  fs.mkdirSync(destino, { recursive: true });
  const agora = Date.now();
  for (const s of sidecars) {
    const arq = path.join(destino, `${s.id}${s.ext ?? ".json"}`);
    if (s.pasta) {
      fs.mkdirSync(arq);
      continue;
    }
    const mtime = (agora - (s.idadeMs ?? 60_000)) / 1000;
    let corpo = s.cru;
    if (corpo === undefined) {
      const obj = { ...s.json };
      if (s.transcript !== undefined) {
        const t = path.join(tmp, `t${contador++}.jsonl`);
        obj.transcript_path = t;
        if (s.transcript !== "sumido") {
          fs.writeFileSync(t, "");
          fs.utimesSync(t, mtime + s.transcript / 1000, mtime + s.transcript / 1000);
        }
      }
      corpo = JSON.stringify(obj);
    }
    fs.writeFileSync(arq, corpo);
    fs.utimesSync(arq, mtime, mtime);
  }
}

function semear(arquivo, c) {
  const db = new DatabaseSync(arquivo);
  const sessao = db.prepare(`insert into "SessaoClaude" (id, claudeSessionId, tituloJanela, cwd, spawnedAt) values (?, ?, ?, 'C:\\outra', 1796200000000)`);
  (c.titulos ?? []).forEach(([id, titulo], i) => sessao.run(`sc_semente_${i}`, id, titulo));
  const ins = db.prepare(
    `insert into "JobRun" (id, jobName, scheduledFor, startedAt, finishedAt, status, detail)
     select ?, ?, '2026-12-02', startedAt, finishedAt, ?, ? from "JobRun" where jobName = 'digest' and status = 'ok' limit 1`,
  );
  (c.jobruns ?? []).forEach(([job, status, detalhe], i) => ins.run(`jr_semente_${i}`, job, status, detalhe));
  if (c.sql) db.exec(c.sql);
  db.close();
}

// ---------- fixtures ----------
const ID = "aaaaaaaa-1111-2222-3333-444444444444";
const ID2 = "bbbbbbbb-1111-2222-3333-444444444444";
const AT = "2026-12-02T10:15:30.250Z"; // 07:15 em São Paulo
const sc = (id = ID, extra = {}, resto = {}) => ({ id, json: { at: AT, message: "pede ok", cwd: "C:\\sintetico\\pasta", ...extra }, ...resto });
const chave = (id = ID, at = AT) => `[chave:${id}@${at}]`;

// ---------- cenários TS x Rust ----------
const cenarios = [
  { nome: "pasta_ausente", semPasta: true, linha: "ok (0", pushes: 0 },
  { nome: "pasta_vazia", sidecars: [], linha: "ok (0", pushes: 0 },
  { nome: "banco_inalcancavel_sem_ninguem", sidecars: [], bancoRuim: true, linha: "ok (0", pushes: 0 },
  { nome: "banco_inalcancavel_com_alguem", sidecars: [sc()], bancoRuim: true, linha: null, saida: 1, pushes: 0 },
  { nome: "um_aviso", sidecars: [sc()], linha: "avisou (1", pushes: 1 },
  { nome: "com_titulo", sidecars: [sc()], titulos: [[ID, "Janela sintética “x”"]], linha: "avisou (1", pushes: 1 },
  { nome: "titulo_vazio_fica_vazio", sidecars: [sc()], titulos: [[ID, ""]], linha: "avisou (1", pushes: 1 },
  { nome: "sem_cwd_usa_id", sidecars: [sc(ID, { cwd: "" })], linha: "avisou (1", pushes: 1 },
  { nome: "cwd_nao_texto", sidecars: [sc(ID, { cwd: 5 })], linha: "avisou (1", pushes: 1 },
  { nome: "raiz_nao_objeto", sidecars: [{ id: ID, cru: "[1,2]" }, { id: ID2, cru: "5" }], linha: "avisou (2", pushes: 1 },
  { nome: "raiz_null_e_lixo", sidecars: [{ id: ID, cru: "null" }, { id: ID2, cru: "{lixo" }], linha: null },
  { nome: "bom", sidecars: [{ id: ID, cru: `\uFEFF{"at":"${AT}","cwd":"C:\\\\b"}` }], linha: "avisou (1", pushes: 1 },
  { nome: "sem_at_usa_mtime", sidecars: [sc(ID, { at: undefined })], linha: "avisou (1", pushes: 1 },
  { nome: "at_invalido_usa_mtime", sidecars: [sc(ID, { at: "ontem" })], linha: "avisou (1", pushes: 1 },
  { nome: "meia_noite", sidecars: [sc(ID, { at: "2026-12-02T03:00:00Z" })], linha: "avisou (1", pushes: 1 },
  { nome: "at_com_fuso", sidecars: [sc(ID, { at: "2026-12-02T07:15:30.1234567-03:00" })], linha: "avisou (1", pushes: 1 },
  { nome: "sem_transcript_23h", sidecars: [sc(ID, {}, { idadeMs: 23 * H })], linha: "avisou (1", pushes: 1 },
  { nome: "sem_transcript_25h", sidecars: [sc(ID, {}, { idadeMs: 25 * H })], linha: "ok (0", pushes: 0 },
  { nome: "transcript_sumido_25h", sidecars: [sc(ID, {}, { idadeMs: 25 * H, transcript: "sumido" })], linha: "ok (0", pushes: 0 },
  { nome: "transcript_antigo_25h", sidecars: [sc(ID, {}, { idadeMs: 25 * H, transcript: -5000 })], linha: "avisou (1", pushes: 1 },
  { nome: "transcript_depois", sidecars: [sc(ID, {}, { transcript: 5000 })], linha: "ok (0", pushes: 0 },
  {
    nome: "nomes_ignorados",
    sidecars: [sc("curto"), sc("x".repeat(65)), sc("com_sublinhado_aqui"), sc(ID, {}, { ext: ".txt" }), sc(ID2, {}, { ext: ".JSON" }), { id: "pasta-pasta-pasta", pasta: true }],
    linha: "ok (0", pushes: 0,
  },
  {
    nome: "ordem_de_varios",
    sidecars: [sc("bbbbbbbb-x"), sc("AAAAAAAA-x"), sc("Cccccccc-x"), sc("-aaaaaaa-x"), sc("1aaaaaaa-x")],
    linha: "avisou (5", pushes: 1,
  },
  { nome: "ja_avisada", sidecars: [sc()], jobruns: [["sessoes-varredura", "ok", `x\n${chave()}`]], linha: "ok (0", pushes: 0 },
  { nome: "ja_avisada_outra_caixa", sidecars: [sc()], jobruns: [["sessoes-varredura", "ok", chave().toUpperCase()]], linha: "ok (0", pushes: 0 },
  { nome: "desde_mudou", sidecars: [sc()], jobruns: [["sessoes-varredura", "ok", chave(ID, "2026-12-02T09:00:00.000Z")]], linha: "avisou (1", pushes: 1 },
  { nome: "chave_em_error_nao_vale", sidecars: [sc()], jobruns: [["sessoes-varredura", "error", chave()]], linha: "avisou (1", pushes: 1 },
  { nome: "chave_de_outro_job", sidecars: [sc()], jobruns: [["digest", "ok", chave()]], linha: "avisou (1", pushes: 1 },
  { nome: "so_a_nova", sidecars: [sc(), sc(ID2)], jobruns: [["sessoes-varredura", "ok", chave()]], linha: "avisou (1", pushes: 1 },
  { nome: "ntfy_503", sidecars: [sc()], resposta: 503, linha: "alerta_falhou (0", saida: 1, pushes: 1 },
  { nome: "ntfy_fora_do_ar", sidecars: [sc()], env: { NTFY_URL: "http://127.0.0.1:1/x" }, linha: "alerta_falhou (0", saida: 1, pushes: 0 },
  { nome: "ntfy_url_vazia", sidecars: [sc()], env: { NTFY_URL: "" }, linha: "alerta_falhou (0", saida: 1, pushes: 0 },
  { nome: "ntfy_token", sidecars: [sc()], env: { NTFY_TOKEN: "tok-falso" }, linha: "avisou (1", pushes: 1 },
  { nome: "topico_definido", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "meu_topico-1" }, topico: "meu_topico-1", linha: "avisou (1", pushes: 1 },
  { nome: "topico_com_espacos", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "  abc \t" }, topico: "abc", linha: "avisou (1", pushes: 1 },
  { nome: "topico_com_bom", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "\uFEFFabc" }, topico: "abc", linha: "avisou (1", pushes: 1 },
  { nome: "topico_65", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "a".repeat(65) }, topico: "tarefas-prazo-fatal", linha: "avisou (1", pushes: 1 },
  { nome: "topico_espaco_interno", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "a b" }, topico: "tarefas-prazo-fatal", linha: "avisou (1", pushes: 1 },
  { nome: "topico_vazio", sidecars: [sc()], env: { NTFY_TOPICO_PRAZO: "" }, topico: "tarefas-prazo-fatal", linha: "avisou (1", pushes: 1 },
  { nome: "NTFY_TOPIC_nao_vale", sidecars: [sc()], env: { NTFY_TOPIC: "do-digest" }, topico: "tarefas-prazo-fatal", linha: "avisou (1", pushes: 1 },
  { nome: "virada_do_dia", sidecars: [sc()], agora: VIRADA, dia: "2026-12-01", linha: "avisou (1", pushes: 1 },
  { nome: "cwd_surrogate_solto", sidecars: [{ id: ID, cru: `{"at":"${AT}","cwd":"C:\\\\x\\ud800"}` }], linha: null, saida: 1, pushes: 1 },
  { nome: "erro_no_jobrun", sidecars: [sc()], sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'x'); end;`, linha: null, saida: 1, pushes: 0 },
  { nome: "erro_ao_finalizar", sidecars: [sc()], sql: `create trigger trava before update on "JobRun" begin select raise(abort, 'x'); end;`, linha: null, saida: 1, pushes: 1 },
  { nome: "dir_por_CLAUDE_CONFIG_DIR", sidecars: [sc()], via: "CLAUDE_CONFIG_DIR", linha: "avisou (1", pushes: 1 },
  { nome: "dir_por_USERPROFILE", sidecars: [sc()], via: "USERPROFILE", linha: "avisou (1", pushes: 1 },
];

let falhas = 0;
const falha = (msg) => {
  falhas++;
  console.log(`  FALHA: ${msg}`);
};

function pastaDoCenario(c) {
  const casa = path.join(tmp, `${c.nome}-sidecars`);
  const sub = ["hooks", "estado", "aguardando-aprovacao"];
  if (c.via === "CLAUDE_CONFIG_DIR") return { dir: path.join(casa, ...sub), env: { CLAUDE_CONFIG_DIR: casa } };
  if (c.via === "USERPROFILE") return { dir: path.join(casa, ".claude", ...sub), env: { USERPROFILE: casa } };
  return { dir: casa, env: { TAREFAS_SIDECAR_APROVACAO_DIR: casa } };
}

async function lado(qual, c, db, envDir) {
  pedidos = [];
  pings = [];
  resposta = c.resposta ?? 200;
  const agora = String(c.agora ?? AGORA);
  const url = c.bancoRuim ? `file:${path.join(tmp, "nao", "existe.db")}` : `file:${db}`;
  const env = ambiente({ NTFY_URL: URL_NTFY, SESSOES_VARREDURA_PING: URL_PING, ...envDir, ...c.env, DATABASE_URL: url });
  const r =
    qual === "ts"
      ? await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", "sessoes-varredura", agora], env)
      : await rodar(exe, ["sessoes-varredura", agora], env);
  return { ...r, pedidos, pings };
}

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  const { dir, env: envDir } = pastaDoCenario(c);
  if (!c.semPasta) montarPasta(dir, c.sidecars ?? []);
  const [dbTs, dbRs] = [copia(`${c.nome}-ts`), copia(`${c.nome}-rs`)];
  semear(dbTs, c);
  semear(dbRs, c);

  const ts = await lado("ts", c, dbTs, envDir);
  const rs = await lado("rs", c, dbRs, envDir);
  // O ping é da rotina `.cmd` no TS; no Rust, do binário.
  const saida = c.saida ?? 0;
  if (ts.code !== saida) falha(`TS saiu com ${ts.code}, esperado ${saida} (stderr: ${ts.err.slice(0, 300)})`);
  if (rs.code !== ts.code) falha(`saída: TS ${ts.code}, Rust ${rs.code} (stderr: ${rs.err.slice(0, 300)})`);
  const pingEsperado = [rs.code === 0 ? "POST /ping" : "POST /ping/fail"];
  if (JSON.stringify(rs.pings) !== JSON.stringify(pingEsperado)) falha(`ping do Rust: ${JSON.stringify(rs.pings)}`);
  if (rs.out !== ts.out) falha(`linha: TS ${JSON.stringify(ts.out)}, Rust ${JSON.stringify(rs.out)}`);
  if (c.linha !== null && !ts.out.startsWith(`job-sessoes-varredura: ${c.linha} aviso(s))`)) falha(`linha do TS: ${JSON.stringify(ts.out)}`);
  if (JSON.stringify(rs.pedidos) !== JSON.stringify(ts.pedidos)) falha(`ntfy: TS ${JSON.stringify(ts.pedidos)}\n         Rust ${JSON.stringify(rs.pedidos)}`);
  if (c.pushes !== undefined && ts.pedidos.length !== c.pushes) falha(`pushes do TS: ${ts.pedidos.length}, esperado ${c.pushes}`);
  for (const p of ts.pedidos) {
    const corpo = JSON.parse(p.corpo);
    if (corpo.priority !== 5 || corpo.topic !== (c.topico ?? "tarefas-prazo-fatal")) falha(`push: ${p.corpo}`);
    if (/sintetico|aaaaaaaa|bbbbbbbb/.test(p.corpo)) falha(`push vaza pasta ou id: ${p.corpo}`);
  }

  const a = despejar(dbTs), b = despejar(dbRs);
  if (a.s !== b.s) falha(`banco diferente:\n   TS ${JSON.stringify(a.novos)}\n   Rust ${JSON.stringify(b.novos)}`);
  if (c.dia && a.novos[0]?.scheduledFor !== c.dia) falha(`dia do JobRun: ${a.novos[0]?.scheduledFor}`);
}

// ---------- a hora da troca: o TS avisou, o Rust assume o MESMO banco ----------
for (const [de, para] of [["ts", "rs"], ["rs", "ts"]]) {
  const c = { nome: `troca_${de}_${para}` };
  console.log(`cenário ${c.nome}`);
  const { dir, env } = pastaDoCenario(c);
  // um `at` com fração e um sem `at` (desde = mtime fracionário)
  montarPasta(dir, [sc(), sc(ID2, { at: undefined })]);
  const db = copia(c.nome);
  const primeiro = await lado(de, c, db, env);
  const segundo = await lado(para, c, db, env);
  if (primeiro.pedidos.length !== 1) falha(`primeiro lado mandou ${primeiro.pedidos.length}`);
  if (segundo.pedidos.length !== 0 || !segundo.out.includes("ok (0 aviso(s))")) falha(`segundo lado repetiu o alarme: ${segundo.out}`);
}

// ---------- só Rust ----------
{
  console.log("rust sem_DATABASE_URL");
  const { dir, env } = pastaDoCenario({ nome: "sem-url" });
  montarPasta(dir, []);
  pedidos = [];
  pings = [];
  const r = await rodar(exe, ["sessoes-varredura", String(AGORA)], ambiente({ ...env, SESSOES_VARREDURA_PING: URL_PING }));
  if (r.code !== 1 || r.out.trim() || JSON.stringify(pings) !== '["POST /ping/fail"]') falha(`saída ${r.code}, stdout ${r.out}, ping ${pings}`);
}

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust, 2 de troca e 1 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
