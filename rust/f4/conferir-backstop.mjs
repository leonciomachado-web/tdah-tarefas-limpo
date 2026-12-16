// Projeto Rust, F4: confere `tarefas-jobs job backstop` contra o job em TS.
//
// A pasta de transcripts é SINTÉTICA (montada aqui, nunca um transcript real:
// o repositório é público). Cada cenário parte de uma cópia (`VACUUM INTO`) do
// rust/f0/base.db, roda o TS numa cópia e o Rust na outra com o MESMO relógio
// fixo e a MESMA pasta, e compara: banco inteiro (JobRun e WorkLog novos sem
// id e horas do relógio real), o banco de arquivo, a linha impressa, o código
// de saída e o ping (servidor falso local; a variável real nunca chega aos filhos).
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-backstop.mjs [caminho/do/conferir-job.exe]
import { DatabaseSync } from "node:sqlite";
import { spawn, execFileSync } from "node:child_process";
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-backstop-"));

const H = 60 * 60 * 1000;
const SEIS = 6 * H;
const AGORA = Date.parse("2026-12-02T15:00:00Z"); // 12:00 em São Paulo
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
const URL_PING = `http://127.0.0.1:${srv.address().port}/uuid-falso`;

// ---------- utilidades ----------
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/.test(k)) delete env[k];
  delete env.DATABASE_URL;
  delete env.TAREFAS_ARQUIVO_DB;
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

function idsDe(tabela) {
  const db = new DatabaseSync(base, { readOnly: true });
  const ids = new Set(db.prepare(`select id from "${tabela}"`).all().map((r) => r.id));
  db.close();
  return ids;
}
const idsBase = { JobRun: idsDe("JobRun"), WorkLog: idsDe("WorkLog") };

function despejar(arquivo) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all()
    .map((t) => t.name);
  let s = "";
  const jobruns = [];
  const stubs = [];
  for (const t of tabelas) {
    let linhas = db.prepare(`select * from "${t}"`).all();
    if (t === "JobRun") {
      linhas = linhas.map((l) => {
        if (idsBase.JobRun.has(l.id)) return l;
        jobruns.push(l);
        const m = { ...l, id: "<id>", startedAt: "<relogio>", finishedAt: l.finishedAt == null ? null : "<relogio>" };
        if (l.status === "error") m.detail = "<msg do motor (D5)>";
        return m;
      });
    }
    if (t === "WorkLog") {
      linhas = linhas.map((l) => {
        if (idsBase.WorkLog.has(l.id) || l.id.startsWith("wl_semente")) return l;
        stubs.push(l);
        return { ...l, id: "<id>", createdAt: "<relogio>" };
      });
    }
    s += `## ${t} (${linhas.length})\n${linhas.map((l) => JSON.stringify(l)).sort().join("\n")}\n`;
  }
  db.close();
  return { s, jobruns, stubs };
}

// O banco de arquivo inteiro (ou "ausente"), para ver se algum lado o cria ou mexe nele.
function despejarArquivo(p) {
  if (!p || !fs.existsSync(p)) return "ausente";
  const bytes = fs.readFileSync(p);
  if (bytes.length === 0 || !bytes.subarray(0, 15).toString("latin1").startsWith("SQLite format 3")) return `bytes:${bytes.toString("hex").slice(0, 64)}:${bytes.length}`;
  const db = new DatabaseSync(p, { readOnly: true });
  const sql = db.prepare("select type, name, sql from sqlite_master order by type, name").all();
  let s = JSON.stringify(sql);
  if (sql.some((r) => r.name === "WorkLogArquivado")) s += JSON.stringify(db.prepare("select * from WorkLogArquivado order by id").all());
  db.close();
  return s;
}

// ---------- a pasta de transcripts sintética ----------
const linha = (o) => JSON.stringify(o) + "\n";
const filler = (n) => linha({ type: "queue-operation", operation: "enqueue", content: "x".repeat(n) });

function escrever(arq, conteudo, mtimeMs) {
  fs.mkdirSync(path.dirname(arq), { recursive: true });
  fs.writeFileSync(arq, conteudo);
  fs.utimesSync(arq, new Date(mtimeMs), new Date(mtimeMs));
}

// Devolve { raiz, esperados: [sessionId, cwd][] em ordem } para o relógio dado.
function montarProjects(nome, agora) {
  const r = path.join(tmp, `projects-${nome}`);
  const p1 = path.join(r, "E--work-um");
  const p2 = path.join(r, "E--work-dois");
  const velho = agora - 7 * H;
  escrever(path.join(p1, "s_antigo.jsonl"), filler(6000) + linha({ type: "attachment", hookEvent: "SessionStart" }) + linha({ type: "user", cwd: "E:\\work\\um" }), velho);
  escrever(path.join(p1, "s_recente.jsonl"), linha({ cwd: "E:\\recente" }), agora - H);
  escrever(path.join(p1, "s_6h_exatas.jsonl"), linha({ cwd: "E:\\exatas" }), agora - SEIS);
  escrever(path.join(p1, "s_6h_1ms.jsonl"), linha({ cwd: "E:\\um_ms" }), agora - SEIS - 1);
  escrever(path.join(p1, "s_futuro.jsonl"), linha({ cwd: "E:\\futuro" }), agora + H);
  escrever(path.join(p1, "s_com_worklog.jsonl"), linha({ cwd: "E:\\tem_log" }), velho);
  escrever(path.join(p1, "s_arquivada.jsonl"), linha({ cwd: "E:\\arquivada" }), velho);
  escrever(path.join(p1, "s_sem_cwd.jsonl"), linha({ type: "queue-operation" }) + linha({ message: { cwd: "E:\\aninhado" } }), velho);
  escrever(path.join(p1, "s_cwd_nao_texto.jsonl"), linha({ cwd: 5 }) + linha({ cwd: null }) + linha({ cwd: ["E:\\lista"] }) + linha({ cwd: "E:\\texto" }), velho);
  escrever(path.join(p1, "s_depois_64k.jsonl"), filler(70000) + linha({ cwd: "E:\\longe" }), velho);
  escrever(path.join(p1, "s_corte_no_meio.jsonl"), filler(65536 - 40) + linha({ cwd: "E:\\cortado_no_limite_de_64k" }), velho);
  escrever(path.join(p1, "s_linha_null.jsonl"), "null\n42\n\"texto\"\n[1]\n" + linha({ cwd: "E:\\depois_do_null" }), velho);
  escrever(path.join(p1, "s_chave_dup.jsonl"), '{"cwd":"E:\\\\primeira","cwd":"E:\\\\ultima"}\n', velho);
  escrever(path.join(p1, "s_bom.jsonl"), "\uFEFF" + linha({ cwd: "E:\\com_bom" }) + linha({ cwd: "E:\\segunda" }), velho);
  escrever(path.join(p1, "s_crlf.jsonl"), '{"type":"x"}\r\n{"cwd":"E:\\\\crlf"}\r\n', velho);
  escrever(path.join(p1, "s_espacos.jsonl"), "   \n\t\n" + "  " + linha({ cwd: "E:\\espacos" }), velho);
  escrever(path.join(p1, "s_unicode.jsonl"), '{"cwd":"E:\\\\a\\u00e7\\u00e3o\\\\' + "😀" + '\\ud83d\\ude00"}\n', velho);
  escrever(
    path.join(p1, "s_utf8_invalido.jsonl"),
    Buffer.concat([Buffer.from('{"cwd":"E:\\\\inv'), Buffer.from([0xc3, 0x28, 0xe2, 0x82, 0xff, 0xf0, 0x9f]), Buffer.from('fim"}\n')]),
    velho,
  );
  escrever(path.join(p1, "s_vazio.jsonl"), "", velho);
  escrever(path.join(p1, "s_dup.jsonl"), linha({ cwd: "E:\\dup_um" }), velho);
  escrever(path.join(p1, "S_MAIUSCULA.jsonl"), linha({ cwd: "E:\\maiuscula" }), velho);
  escrever(path.join(p1, "notas.txt"), linha({ cwd: "E:\\txt" }), velho);
  escrever(path.join(p1, "s_ext.JSONL"), linha({ cwd: "E:\\ext_maiuscula" }), velho);
  escrever(path.join(p1, "subagents", "s_sub.jsonl"), linha({ cwd: "E:\\sub" }), velho);
  fs.mkdirSync(path.join(p1, "pasta.jsonl"), { recursive: true });
  escrever(path.join(p2, "s_dup.jsonl"), linha({ cwd: "E:\\dup_dois" }), velho);
  escrever(path.join(p2, "s_dois.jsonl"), linha({ cwd: "E:\\work\\dois" }), velho);
  escrever(path.join(r, "s_solto_na_raiz.jsonl"), linha({ cwd: "E:\\solto" }), velho);
  // Junção (reparse point) para uma pasta fora da raiz: o Dirent do Node diz que não é pasta.
  const fora = path.join(tmp, `fora-${nome}`);
  escrever(path.join(fora, "s_junc.jsonl"), linha({ cwd: "E:\\junc" }), velho);
  execFileSync("cmd", ["/c", "mklink", "/J", path.join(r, "junc"), fora], { stdio: "ignore" });
  return r;
}

// ---------- cenários TS x Rust ----------
function semearWorkLog(arquivo) {
  const db = new DatabaseSync(arquivo);
  db.prepare(`insert into "WorkLog" (id, sessionId, cwd, source, createdAt) values ('wl_semente_1', 's_com_worklog', 'E:\\x', 'stop-hook', 1700000000000)`).run();
  db.close();
}

function criarArquivo(p, ids) {
  const db = new DatabaseSync(p);
  db.exec(`CREATE TABLE WorkLogArquivado (id TEXT PRIMARY KEY, sessionId TEXT NOT NULL, createdAt INTEGER)`);
  const ins = db.prepare(`insert into WorkLogArquivado (id, sessionId, createdAt) values (?, ?, 0)`);
  ids.forEach((s, i) => ins.run(`wa${i}`, s));
  db.close();
}

// arquivo: "com" (s_arquivada arquivada), "sem_var", "var_vazia", "inexistente", "lixo", "sem_tabela", "vazio_0b"
const cenarios = [
  { nome: "misto", agora: AGORA, arquivo: "com", linha: "job-backstop: ok (17 stub(s))", saida: 0 },
  { nome: "sem_var_do_arquivo", agora: AGORA, arquivo: "sem_var", linha: "job-backstop: ok (18 stub(s))", saida: 0 },
  { nome: "var_do_arquivo_vazia", agora: AGORA, arquivo: "var_vazia", linha: "job-backstop: ok (18 stub(s))", saida: 0 },
  { nome: "arquivo_inexistente", agora: AGORA, arquivo: "inexistente", linha: "job-backstop: ok (18 stub(s))", saida: 0 },
  { nome: "arquivo_lixo", agora: AGORA, arquivo: "lixo" },
  { nome: "arquivo_sem_tabela", agora: AGORA, arquivo: "sem_tabela" },
  { nome: "arquivo_0_bytes", agora: AGORA, arquivo: "vazio_0b" },
  { nome: "virada_do_dia", agora: VIRADA, arquivo: "com", dia: "2026-12-01", linha: "job-backstop: ok (17 stub(s))", saida: 0 },
  { nome: "raiz_inexistente", agora: AGORA, arquivo: "com", raiz: "nao-existe", linha: "job-backstop: ok (0 stub(s))", saida: 0 },
  { nome: "surrogate_solto", agora: AGORA, arquivo: "com", extra: { "E--work-um/s_surrogate.jsonl": '{"cwd":"E:\\\\a\\ud800b"}\n' } },
  {
    nome: "erro_no_create",
    agora: AGORA,
    arquivo: "com",
    sql: `create trigger trava before insert on "WorkLog" begin select raise(abort, 'create bloqueado'); end;`,
    linha: "job-backstop: error (0 stub(s))",
    saida: 1,
  },
  {
    nome: "erro_ao_gravar_ok",
    agora: AGORA,
    arquivo: "com",
    sql: `create trigger trava before update on "JobRun" when new.status = 'ok' begin select raise(abort, 'ok bloqueado'); end;`,
    linha: "job-backstop: error (0 stub(s))",
    saida: 1,
  },
  {
    nome: "erro_no_jobrun",
    agora: AGORA,
    arquivo: "com",
    sql: `create trigger trava before insert on "JobRun" begin select raise(abort, 'jobrun bloqueado'); end;`,
    linha: null, // o TS cai com rejeição sem tratamento; nenhuma linha no stdout
    saida: 1,
  },
];

function prepararArquivo(nome, tipo) {
  const p = path.join(tmp, `${nome}-arquivo.db`);
  if (tipo === "com") criarArquivo(p, ["s_arquivada", "s_que_nao_existe"]);
  else if (tipo === "lixo") fs.writeFileSync(p, "isto não é sqlite ".repeat(20));
  else if (tipo === "sem_tabela") { const db = new DatabaseSync(p); db.exec("create table outra (x)"); db.close(); }
  else if (tipo === "vazio_0b") fs.writeFileSync(p, "");
  const env = tipo === "sem_var" ? undefined : tipo === "var_vazia" ? "" : p;
  return { p, env };
}

let falhas = 0;
const falha = (msg) => {
  falhas++;
  console.log(`  FALHA: ${msg}`);
};

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  const projects = c.raiz === "nao-existe" ? path.join(tmp, "nao-existe") : montarProjects(c.nome, c.agora);
  for (const [rel, conteudo] of Object.entries(c.extra ?? {})) escrever(path.join(projects, rel), conteudo, c.agora - 7 * H);
  const [dbTs, dbRs] = [copia(`${c.nome}-ts`), copia(`${c.nome}-rs`)];
  for (const d of [dbTs, dbRs]) {
    semearWorkLog(d);
    if (c.sql) { const db = new DatabaseSync(d); db.exec(c.sql); db.close(); }
  }
  const arqTs = prepararArquivo(`${c.nome}-ts`, c.arquivo);
  const arqRs = prepararArquivo(`${c.nome}-rs`, c.arquivo);

  const ts = await rodar(process.execPath, [tsx, "rust/f4/ts-job.ts", "backstop", String(c.agora), projects], ambiente({ DATABASE_URL: `file:${dbTs}`, TAREFAS_ARQUIVO_DB: arqTs.env }));
  pings = [];
  respostaPing = 200;
  const rs = await rodar(exe, ["backstop", String(c.agora), projects], ambiente({ DATABASE_URL: `file:${dbRs}`, TAREFAS_ARQUIVO_DB: arqRs.env, TAREFAS_BACKSTOP_PING: URL_PING }));

  const linhaTs = ts.out.trim() || null;
  const linhaRs = rs.out.trim() || null;
  if (c.linha === undefined) console.log(`  (TS: saída ${ts.code}, ${JSON.stringify(linhaTs)}${ts.code ? `, stderr ${JSON.stringify(ts.err.slice(0, 200))}` : ""})`);
  else {
    if (ts.code !== c.saida) falha(`TS saiu com ${ts.code}, esperado ${c.saida} (stderr: ${ts.err.slice(0, 300)})`);
    if (linhaTs !== c.linha) falha(`linha do TS: ${JSON.stringify(linhaTs)}`);
  }
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code} (stderr Rust: ${rs.err.slice(0, 200)})`);
  if (linhaRs !== linhaTs) falha(`linha: TS ${JSON.stringify(linhaTs)}, Rust ${JSON.stringify(linhaRs)}`);
  const esperadoPing = ts.code === 0 ? "POST /uuid-falso" : "POST /uuid-falso/fail";
  if (pings.join("|") !== esperadoPing) falha(`pings do Rust: ${JSON.stringify(pings)}, esperado ${esperadoPing}`);

  const a = despejar(dbTs), b = despejar(dbRs);
  if (a.s !== b.s) {
    falha("banco diferente");
    fs.writeFileSync(path.join(tmp, `${c.nome}-ts.txt`), a.s);
    fs.writeFileSync(path.join(tmp, `${c.nome}-rs.txt`), b.s);
    console.log(`  despejos em ${tmp}`);
  }
  const [xa, xb] = [despejarArquivo(arqTs.env ? arqTs.p : arqTs.p), despejarArquivo(arqRs.p)];
  if (xa !== xb) falha(`banco de arquivo: TS ${xa.slice(0, 200)} | Rust ${xb.slice(0, 200)}`);
  if (c.linha !== null && ts.code !== null) {
    for (const [lado, d] of [["TS", a], ["Rust", b]]) {
      const r = d.jobruns;
      const dia = c.dia ?? "2026-12-02";
      if (r.length !== 1 || r[0].scheduledFor !== dia || r[0].finishedAt == null || r[0].startedAt < Date.now() - 10 * 60 * 1000)
        falha(`JobRun do ${lado}: ${JSON.stringify(r)}`);
    }
  }
  // A ordem de gravação (createdAt) também tem de bater: a sessão duplicada depende dela.
  const ordem = (d) => d.stubs.slice().sort((x, y) => x.createdAt - y.createdAt || (x.id < y.id ? -1 : 1)).map((l) => `${l.sessionId}=${l.cwd}`);
  if (c.nome === "misto") {
    console.log(`  stubs do Rust: ${ordem(b).join(" | ")}`);
    const cwdDe = Object.fromEntries(b.stubs.map((l) => [l.sessionId, l.cwd]));
    const espera = { s_antigo: "E:\\work\\um", s_dup: "E:\\dup_dois", s_bom: "E:\\segunda", s_crlf: "E:\\crlf", s_chave_dup: "E:\\ultima", s_sem_cwd: "", s_depois_64k: "" };
    for (const [s, cwd] of Object.entries(espera)) if (cwdDe[s] !== cwd) console.log(`  (nota: ${s} gravou ${JSON.stringify(cwdDe[s])}, eu supunha ${JSON.stringify(cwd)})`);
    if (b.stubs.some((l) => l.source !== "backstop" || l.summary !== null || l.workspace !== null || l.promptId !== null)) falha("campos do stub");
  }
}

// ---------- só Rust: banco, ping e argumentos ----------
async function soRust(nome, env, { saida, pingsEsperados, aviso, resposta = 200, args }) {
  console.log(`rust ${nome}`);
  pings = [];
  respostaPing = resposta;
  const r = await rodar(exe, args ?? ["backstop", String(AGORA), path.join(tmp, "nao-existe")], ambiente(env));
  if (r.code !== saida) falha(`saída ${r.code}, esperado ${saida} (stderr: ${r.err.slice(0, 200)})`);
  if (pings.join("|") !== pingsEsperados.join("|")) falha(`pings ${JSON.stringify(pings)}`);
  if (aviso !== undefined && r.out.includes("AVISO: ") !== aviso) falha(`aviso no stdout: ${JSON.stringify(r.out)}`);
}

const dbOk = copia("so-rust");
await soRust("sem_DATABASE_URL", { TAREFAS_BACKSTOP_PING: URL_PING }, { saida: 1, pingsEsperados: ["POST /uuid-falso/fail"] });
await soRust("banco_inexistente", { DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}`, TAREFAS_BACKSTOP_PING: URL_PING }, { saida: 1, pingsEsperados: ["POST /uuid-falso/fail"] });
await soRust("monitor_500", { DATABASE_URL: `file:${dbOk}`, TAREFAS_BACKSTOP_PING: URL_PING }, { saida: 0, pingsEsperados: ["POST /uuid-falso"], aviso: true, resposta: 500 });
await soRust("sem_monitor", { DATABASE_URL: `file:${dbOk}` }, { saida: 0, pingsEsperados: [], aviso: false });
await soRust("ping_de_outro_job_nao_vale", { DATABASE_URL: `file:${dbOk}`, TAREFAS_TIMER_CUTOFF_PING: URL_PING }, { saida: 0, pingsEsperados: [], aviso: false });

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e 5 só Rust` : `${falhas} falha(s)`);
process.exit(falhas === 0 ? 0 : 1);
