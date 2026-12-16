// Projeto Rust, F4: confere `tarefas-jobs job arquivar-concluidas` contra o
// `scripts/arquivar-concluidas.ts --executar` (o script REAL, não uma cópia).
//
// O script não aceita relógio injetado: os dois lados usam a hora real, os dados
// são semeados relativos a "agora" e só se normaliza o que vem do relógio
// (`arquivadaEm`, o corte impresso e o carimbo do nome do backup).
// Tudo roda em cópias dentro do tmp. O ping vai para um servidor falso local.
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-arquivar-concluidas.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-arquivar-"));
const DIA = 24 * 60 * 60 * 1000;

let pings = [];
let respostaPing = 200;
const srv = http.createServer((req, res) => {
  pings.push(`${req.method} ${req.url}`);
  res.statusCode = respostaPing;
  res.end("OK");
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const URL_PING = `http://127.0.0.1:${srv.address().port}/uuid-falso`;

function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/_PING$/.test(k) || /^(NTFY_|PUSHOVER_)/.test(k)) delete env[k];
  for (const k of ["DATABASE_URL", "TAREFAS_ARQUIVO_DB", "BACKUP_DIR"]) delete env[k];
  for (const [k, v] of Object.entries(extra)) if (v === undefined) delete env[k]; else env[k] = v;
  return env;
}

function rodar(cmd, args, env) {
  return new Promise((resolve) => {
    const p = spawn(cmd, args, { cwd: raiz, env });
    let out = "", err = "";
    p.stdout.on("data", (d) => (out += d));
    p.stderr.on("data", (d) => (err += d));
    p.on("close", (code) => resolve({ code, out: out.replace(/\r/g, ""), err: err.replace(/\r/g, "") }));
  });
}

const q = (s) => s.replace(/'/g, "''");
function copia(destino) {
  const db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${q(destino)}'`);
  db.close();
}

function inserir(db, tabela, linha) {
  const cols = Object.keys(linha);
  db.prepare(`insert into "${tabela}" (${cols.map((c) => `"${c}"`).join(",")}) values (${cols.map(() => "?").join(",")})`)
    .run(...cols.map((c) => linha[c]));
}

// ---------- semeadura ----------
function tarefa(db, agora, id, extra = {}) {
  inserir(db, "Task", {
    id, title: `t ${id} "aspas" \\ barra\ttab é 😀`, workspace: "produtos", status: "done", order: 1,
    createdAt: agora - 30 * DIA, updatedAt: agora - 10 * DIA, completedAt: agora - 10 * DIA, ...extra,
  });
}

function limpar(db) {
  for (const t of ["TaskEvento", "TaskOcorrencia", "TimeEntry", "Suggestion", "WorkLog"]) db.exec(`delete from "${t}"`);
  db.exec(`update "SessaoClaude" set taskId = null`);
  db.exec(`update "Task" set status = 'todo', completedAt = null`);
}

function semearMisto(db, agora) {
  const goal = db.prepare(`select id from "Goal" order by id limit 1`).get().id;
  tarefa(db, agora, "arq_simples");
  tarefa(db, agora, "arq_objetivo", { goalId: goal, order: 7, estimateMin: 30, priority: "alta", description: "linha1\nlinha2\u0007" });
  tarefa(db, agora, "arq_historico", { goalId: goal });
  inserir(db, "TaskEvento", { id: "ev1", taskId: "arq_historico", campo: "status", valorAntigo: "todo", valorNovo: "done", origem: "app", createdAt: agora - 10 * DIA });
  inserir(db, "TaskOcorrencia", { id: "oc1", taskId: "arq_historico", date: "2026-01-01", isDue: 1, completed: 0, pausado: 1, createdAt: agora - 10 * DIA });
  inserir(db, "TimeEntry", { id: "te1", taskId: "arq_historico", startedAt: agora - 11 * DIA, endedAt: agora - 11 * DIA + 5000, endReason: "done" });
  inserir(db, "Suggestion", { id: "su1", taskId: "arq_historico", kind: "plannedFor", value: "x", rationale: "r", status: "accepted", createdAt: agora - 12 * DIA, decidedAt: agora - 11 * DIA });
  db.prepare(`update "SessaoClaude" set taskId = 'arq_historico' where id = (select id from "SessaoClaude" order by id limit 1)`).run();
  tarefa(db, agora, "fica_recente", { completedAt: agora - 2 * DIA });
  tarefa(db, agora, "fica_aberta", { status: "todo", completedAt: null });
  tarefa(db, agora, "fica_recorrente", { frequency: "daily" });
  tarefa(db, agora, "fica_sugestao");
  inserir(db, "Suggestion", { id: "su2", taskId: "fica_sugestao", kind: "plannedFor", value: "x", rationale: "r", status: "pending", createdAt: agora - DIA });
  tarefa(db, agora, "fica_timer");
  inserir(db, "TimeEntry", { id: "te2", taskId: "fica_timer", startedAt: agora - DIA });
  tarefa(db, agora, "fica_pai");
  tarefa(db, agora, "filha_aberta", { status: "todo", completedAt: null, parentId: "fica_pai" });
  tarefa(db, agora, "fica_alvo");
  tarefa(db, agora, "dependente_aberta", { status: "todo", completedAt: null, dependsOnId: "fica_alvo" });
  // cadeia inteira dentro do lote: quem aponta sai antes do alvo
  tarefa(db, agora, "cad_avo");
  tarefa(db, agora, "cad_pai", { parentId: "cad_avo" });
  tarefa(db, agora, "cad_neta", { parentId: "cad_pai", dependsOnId: "cad_avo" });
  // cadeia presa: a neta aberta segura o pai, que segura o avô
  tarefa(db, agora, "presa_avo");
  tarefa(db, agora, "presa_pai", { parentId: "presa_avo" });
  tarefa(db, agora, "presa_neta", { status: "todo", completedAt: null, parentId: "presa_pai" });
  worklogs(db, agora, 3, 10, "velho");
  worklogs(db, agora, 2, 1, "novo");
}

function worklogs(db, agora, n, diasAtras, prefixo) {
  for (let i = 0; i < n; i++) {
    inserir(db, "WorkLog", {
      id: `wl_${prefixo}_${String(i).padStart(4, "0")}`, sessionId: `s${i % 7}`, promptId: i % 2 ? `p_${prefixo}_${i}` : null, cwd: "C:\\x", workspace: null,
      summary: i % 3 ? "resumo" : null, source: "hook", createdAt: agora - diasAtras * DIA + i, promotedTaskId: null,
    });
  }
}

// ---------- despejo ----------
function despejar(arquivo, agoraAntes) {
  if (!fs.existsSync(arquivo) || fs.statSync(arquivo).isDirectory()) return "(sem arquivo)";
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name, sql from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all();
  let s = "";
  for (const t of tabelas) {
    const linhas = db.prepare(`select * from "${t.name}"`).all().map((l) => {
      for (const c of ["arquivadaEm", "arquivadoEm"]) {
        if (c in l && l[c] >= agoraAntes) l[c] = "<relogio>";
      }
      return JSON.stringify(l);
    });
    s += `## ${t.name} (${linhas.length})\n${linhas.sort().join("\n")}\n`;
  }
  db.close();
  return s;
}

const normalizar = (out, pasta) =>
  out
    .split(pasta).join("<backups>")
    .replace(/tarefas-\d{8}-\d{4}\.db/g, "tarefas-<carimbo>.db")
    .replace(/corte: \d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z/, "corte: <corte>");

let falhas = 0;
const falha = (msg) => {
  falhas++;
  console.log(`  FALHA: ${msg}`);
};

const carimbo = (d) => {
  const p = (n) => String(n).padStart(2, "0");
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
};

// ---------- cenários TS x Rust ----------
const cenarios = [
  { nome: "misto", semear: semearMisto, contem: "Arquivadas: 6 (contador somado em 2) | mudaram durante a rodada: 0 | WorkLog arquivados: 3" },
  { nome: "nada", semear: () => {}, contem: "Arquivadas: 0 (contador somado em 0)" },
  { nome: "uma_so", semear: (db, a) => tarefa(db, a, "so_uma"), contem: "Arquivadas: 1 " },
  { nome: "lotes_de_worklog", semear: (db, a) => worklogs(db, a, 1203, 20, "lote"), contem: "WorkLog arquivados: 1203" },
  {
    nome: "mais_de_20_puladas",
    semear: (db, a) => {
      for (let i = 0; i < 25; i++) {
        tarefa(db, a, `p${String(i).padStart(2, "0")}`);
        inserir(db, "Suggestion", { id: `sp${i}`, taskId: `p${String(i).padStart(2, "0")}`, kind: "k", value: "v", rationale: "r", status: "pending", createdAt: a });
      }
    },
    contem: "puladas por vínculo: 25",
  },
  {
    nome: "ja_estava_no_arquivo",
    semear: semearMisto,
    arquivoPrevio: (db) => {
      db.exec(`create table TaskArquivada (id TEXT PRIMARY KEY, arquivadaEm INTEGER NOT NULL, completedAt INTEGER NOT NULL, goalId TEXT, workspace TEXT NOT NULL, title TEXT NOT NULL, payload TEXT NOT NULL)`);
      db.exec(`insert into TaskArquivada values ('arq_simples', 1, 1, null, 'w', 'antiga', '{}')`);
    },
    contem: "Arquivadas: 6 ",
  },
  {
    nome: "sem_coluna_contador",
    semear: (db, a) => {
      semearMisto(db, a);
      db.exec(`alter table "Goal" drop column "concluidasArquivadas"`);
    },
    saida: 1,
    contem: "Backup conferido",
  },
  {
    nome: "apagar_tarefa_falha",
    semear: (db, a) => {
      semearMisto(db, a);
      db.exec(`create trigger trava before delete on "Task" when old.id = 'arq_historico' begin select raise(abort, 'bloqueado'); end;`);
    },
    saida: 1,
    contem: "Backup conferido",
  },
  {
    nome: "apagar_worklog_falha",
    semear: (db, a) => {
      semearMisto(db, a);
      db.exec(`create trigger trava before delete on "WorkLog" begin select raise(abort, 'bloqueado'); end;`);
    },
    saida: 1,
    contem: "Backup conferido",
  },
  { nome: "arquivo_e_pasta", semear: semearMisto, arquivoEhPasta: true, saida: 1, contem: "Backup conferido" },
  { nome: "backup_ja_existe", semear: semearMisto, backupPrevio: true, saida: 1, contem: "" },
  { nome: "pasta_de_backup_aninhada", semear: semearMisto, subpasta: path.join("a", "b"), contem: "Arquivadas: 6 " },
];

for (const c of cenarios) {
  console.log(`cenário ${c.nome}`);
  const agora = Date.now();
  const lados = {};
  for (const lado of ["ts", "rs"]) {
    const dir = path.join(tmp, `${c.nome}-${lado}`);
    fs.mkdirSync(dir);
    const banco = path.join(dir, "tarefas.db");
    const arquivo = path.join(dir, "arquivo.db");
    const backups = path.join(dir, "bk", c.subpasta ?? "");
    copia(banco);
    const db = new DatabaseSync(banco);
    limpar(db);
    c.semear(db, agora);
    db.close();
    if (c.arquivoPrevio) {
      const a = new DatabaseSync(arquivo);
      c.arquivoPrevio(a);
      a.close();
    }
    if (c.arquivoEhPasta) fs.mkdirSync(arquivo);
    if (c.backupPrevio) {
      fs.mkdirSync(backups, { recursive: true });
      for (let m = 0; m < 3; m++) fs.writeFileSync(path.join(backups, `tarefas-${carimbo(new Date(Date.now() + m * 60000))}.db`), "x");
    }
    lados[lado] = { dir, banco, arquivo, backups };
  }
  const { ts: t, rs: r } = lados;
  const ts = await rodar(
    process.execPath,
    [tsx, "scripts/arquivar-concluidas.ts", "--arquivo", t.arquivo, "--executar", "--backup-dir", t.backups],
    ambiente({ DATABASE_URL: `file:${t.banco}` }),
  );
  pings = [];
  respostaPing = 200;
  const rs = await rodar(
    exe,
    ["arquivar-concluidas", String(Date.now())],
    ambiente({ DATABASE_URL: `file:${r.banco}`, TAREFAS_ARQUIVO_DB: r.arquivo, BACKUP_DIR: r.backups, TAREFAS_ARQUIVAR_PING: URL_PING }),
  );

  const saida = c.saida ?? 0;
  if (ts.code !== saida) falha(`TS saiu com ${ts.code}, esperado ${saida} (stderr: ${ts.err.slice(0, 400)})`);
  if (rs.code !== ts.code) falha(`código de saída: TS ${ts.code}, Rust ${rs.code} (stderr: ${rs.err.slice(0, 400)})`);
  const linhaTs = normalizar(ts.out, t.backups), linhaRs = normalizar(rs.out, r.backups);
  if (!ts.out.includes(c.contem)) falha(`TS não imprimiu ${JSON.stringify(c.contem)}: ${JSON.stringify(ts.out)}`);
  if (linhaRs !== linhaTs) falha(`linhas:\n--- TS\n${linhaTs}\n--- Rust\n${linhaRs}`);
  const esperadoPing = saida === 0 ? "POST /uuid-falso" : "POST /uuid-falso/fail";
  if (pings.join("|") !== esperadoPing) falha(`pings do Rust: ${JSON.stringify(pings)}, esperado ${esperadoPing}`);
  if (c.backupPrevio && !/já existe; não sobrescrevo/.test(rs.err)) falha(`erro do Rust: ${JSON.stringify(rs.err)}`);

  const comparar = (rotulo, a, b) => {
    if (a === b) return;
    falha(`${rotulo} diferente (despejos em ${tmp})`);
    fs.writeFileSync(path.join(tmp, `${c.nome}-${rotulo}-ts.txt`), a);
    fs.writeFileSync(path.join(tmp, `${c.nome}-${rotulo}-rs.txt`), b);
  };
  comparar("banco", despejar(t.banco, agora), despejar(r.banco, agora));
  comparar("arquivo", despejar(t.arquivo, agora), despejar(r.arquivo, agora));
  if (!c.backupPrevio) {
    const nomes = [t, r].map((l) => (fs.existsSync(l.backups) ? fs.readdirSync(l.backups).filter((f) => f.endsWith(".db")) : []));
    if (nomes[0].length !== 1 || nomes[1].length !== 1 || !/^tarefas-\d{8}-\d{4}\.db$/.test(nomes[1][0])) falha(`backups: ${JSON.stringify(nomes)}`);
    else comparar("backup", despejar(path.join(t.backups, nomes[0][0]), agora), despejar(path.join(r.backups, nomes[1][0]), agora));
  }
}

// ---------- só Rust: variáveis e monitor ----------
async function soRust(nome, env, { saida, pingsEsperados, aviso, resposta = 200, erro }) {
  console.log(`rust ${nome}`);
  pings = [];
  respostaPing = resposta;
  const r = await rodar(exe, ["arquivar-concluidas", String(Date.now())], ambiente(env));
  if (r.code !== saida) falha(`saída ${r.code}, esperado ${saida} (stderr: ${r.err.slice(0, 200)})`);
  if (pings.join("|") !== pingsEsperados.join("|")) falha(`pings ${JSON.stringify(pings)}`);
  if (aviso !== undefined && r.out.includes("AVISO: ") !== aviso) falha(`aviso no stdout: ${JSON.stringify(r.out)}`);
  if (erro && !r.err.includes(erro)) falha(`stderr sem ${erro}: ${JSON.stringify(r.err)}`);
}

let n = 0;
function completo() {
  const dir = path.join(tmp, `so-rust-${n++}`);
  fs.mkdirSync(dir);
  const banco = path.join(dir, "tarefas.db");
  copia(banco);
  return { DATABASE_URL: `file:${banco}`, TAREFAS_ARQUIVO_DB: path.join(dir, "arquivo.db"), BACKUP_DIR: path.join(dir, "bk"), TAREFAS_ARQUIVAR_PING: URL_PING };
}
const FAIL = ["POST /uuid-falso/fail"];
await soRust("sem_DATABASE_URL", { ...completo(), DATABASE_URL: undefined }, { saida: 1, pingsEsperados: FAIL, erro: "DATABASE_URL" });
await soRust("banco_inexistente", { ...completo(), DATABASE_URL: `file:${path.join(tmp, "nao-existe.db")}` }, { saida: 1, pingsEsperados: FAIL });
if (fs.existsSync(path.join(tmp, "nao-existe.db"))) falha("banco inexistente foi criado");
await soRust("sem_TAREFAS_ARQUIVO_DB", { ...completo(), TAREFAS_ARQUIVO_DB: undefined }, { saida: 1, pingsEsperados: FAIL, erro: "TAREFAS_ARQUIVO_DB" });
await soRust("sem_BACKUP_DIR", { ...completo(), BACKUP_DIR: "" }, { saida: 1, pingsEsperados: FAIL, erro: "BACKUP_DIR" });
await soRust("monitor_500", completo(), { saida: 0, pingsEsperados: ["POST /uuid-falso"], aviso: true, resposta: 500 });
await soRust("sem_monitor", { ...completo(), TAREFAS_ARQUIVAR_PING: undefined }, { saida: 0, pingsEsperados: [], aviso: false });

srv.close();
if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
console.log(falhas === 0 ? `OK: ${cenarios.length} cenários TS x Rust e ${n - 0} só Rust` : `${falhas} falha(s) (tmp: ${tmp})`);
process.exit(falhas === 0 ? 0 : 1);
