// Conferência TS x Rust do coletor do vigia-prazos, SEMPRE sobre cópia dos bancos.
// Uso, na raiz do worktree, depois de `cargo build --release` em rust/tarefas-jobs:
//   node rust/f7/conferir-vigia-coletar.mjs
// Os bancos do app são lidos só pelo `tarefas-jobs snapshot` (leitura). As cópias
// têm dado privado: a pasta temporária é apagada no fim.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

const APP = "E:/work/produtos/tarefas";
const BANCO = `${APP}/tarefas.db`;
const ARQUIVO = "E:/work/_sistema/arquivo-tarefas/arquivo-tarefas.db";
const TS = "E:/work/_sistema/rotinas/vigia-coletar-tarefas.mts";
const TSX = `${APP}/node_modules/tsx/dist/cli.mjs`;
const RUST = path.resolve(import.meta.dirname, "../tarefas-jobs/target/release/tarefas-jobs.exe");

const raiz = mkdtempSync(path.join(tmpdir(), "vigia-coletar-")).replaceAll("\\", "/");
const falhas = [];

function rodar(cmd, args, env) {
  const r = spawnSync(cmd, args, { cwd: raiz, env: { ...process.env, ...env }, encoding: "utf8" });
  return { codigo: r.status, saida: r.stdout.trim(), erro: r.stderr.trim() };
}

function snapshot(origem, destino) {
  const r = rodar(RUST, ["snapshot", origem, destino], {});
  assert.equal(r.codigo, 0, r.saida + r.erro);
}

function sql(banco, fn) {
  const db = new DatabaseSync(banco);
  try { return fn(db); } finally { db.close(); }
}

/** Roda os dois lados, cada um com a sua cópia, e compara os bytes. */
function cenario(nome, banco, arquivo, conferir) {
  const lados = {};
  for (const lado of ["ts", "rust"]) {
    const pasta = `${raiz}/${nome}-${lado}`;
    mkdirSync(pasta);
    copyFileSync(banco, `${pasta}/t.db`);
    if (arquivo) copyFileSync(arquivo, `${pasta}/a.db`);
    // Os três alvos sempre explícitos: o default do TS é a produção.
    const env = { DATABASE_URL: `file:${pasta}/t.db`, TAREFAS_ARQUIVO_DB: `${pasta}/a.db` };
    const saida = `${pasta}/out/v.json`;
    const r = lado === "ts"
      ? rodar(process.execPath, [TSX, TS, saida], env)
      : rodar(RUST, ["vigia-coletar", saida], env);
    const ler = (f) => (existsSync(f) ? readFileSync(f, "utf8") : null);
    lados[lado] = { ...r, abertas: ler(saida), feitas: ler(`${pasta}/out/v-concluidas.json`) };
  }
  const { ts, rust } = lados;
  // D5: meio emoji no corte do título. O TS grava o escape solto, o Rust tira.
  let d5 = 0;
  for (const k of ["abertas", "feitas"]) {
    ts[k] = ts[k]?.replace(/\\ud[89ab][0-9a-f]{2}(?=")/g, () => (d5++, "")) ?? null;
  }
  try {
    assert.equal(rust.codigo, ts.codigo, `código: ${rust.erro} | ${ts.erro}`);
    if (ts.codigo === 0) assert.equal(rust.saida, ts.saida, "linha de resultado");
    for (const k of ["abertas", "feitas"]) {
      if (rust[k] === ts[k]) continue;
      // Sem imprimir o conteúdo: só onde difere.
      const [a, b] = [String(ts[k]).split("\n"), String(rust[k]).split("\n")];
      const i = a.findIndex((l, n) => l !== b[n]);
      const mesmas = a.slice().sort().join() === b.slice().sort().join();
      assert.fail(`${k} difere na linha ${i + 1} (${a.length} x ${b.length} linhas; mesmas linhas em outra ordem: ${mesmas})`);
    }
    conferir?.(rust);
    console.log(`OK    ${nome}: código ${ts.codigo}; ${ts.saida || "(sem linha)"}; ` +
      `${Buffer.byteLength(ts.abertas ?? "")} + ${Buffer.byteLength(ts.feitas ?? "")} bytes; D5=${d5}`);
  } catch (e) {
    falhas.push(nome);
    console.log(`FALHA ${nome}: ${e.message}`);
  }
}

try {
  const base = `${raiz}/base.db`;
  const baseArq = `${raiz}/base-arq.db`;
  snapshot(BANCO, base);
  snapshot(ARQUIVO, baseArq);
  for (const b of [base, baseArq]) sql(b, (db) => db.exec("PRAGMA journal_mode = WAL"));

  // 1. Cópia real, com uma marca que prova que os dois lados leram a cópia.
  const marcada = `${raiz}/marcada.db`;
  copyFileSync(base, marcada);
  const marca = "MARCA-DA-COPIA";
  sql(marcada, (db) => {
    const r = db.prepare(`UPDATE Task SET title = ? WHERE id = (SELECT id FROM Task
      WHERE workspace = 'financas' AND status = 'todo' LIMIT 1)`).run(marca);
    assert.equal(r.changes, 1);
  });
  cenario("copia-real", marcada, baseArq, (r) => assert.ok(r.abertas.includes(marca), "não leu a cópia"));

  // 2. Cópia real com os casos de borda.
  const borda = `${raiz}/borda.db`;
  const bordaArq = `${raiz}/borda-arq.db`;
  copyFileSync(base, borda);
  copyFileSync(baseArq, bordaArq);
  const agora = Date.now();
  const dia = 86400000;
  sql(borda, (db) => {
    const ins = db.prepare(`INSERT INTO Task (id, title, workspace, status, createdAt, updatedAt,
      completedAt, deadline, deadlineTime, plannedFor, sourcePath) VALUES (?,?,?,?,?,?,?,?,?,?,?)`);
    const nova = (id, title, { ws = "financas", st = "todo", feita = null, dl = null } = {}) =>
      ins.run(id, title, ws, st, agora, agora, feita, dl, dl && "23:59", dl, dl && `E:\\x "y"\\${id}`);
    nova("zz-emoji-corte", "a".repeat(129) + "\u{1F600}fim");
    nova("aa-emoji-antes", "a".repeat(128) + "\u{1F600}fim", { ws: "atelier" });
    nova("zz-espacos", "\uFEFF  um\u00A0dois\t\n\r\u000B\u000Ctres\u2028\u2029\u3000 quatro\u0085cinco  ", { ws: "comercial" });
    nova("aa-controle", "c\u0001\u001F\u007F\b\"\\ / ção", { ws: "pessoal", st: "waiting" });
    for (const id of ["m-empate", "a-empate", "z-empate"]) nova(id, id, { st: "doing", dl: "2026-12-20" });
    nova("fora-ws", "fora", { ws: "produtos" });
    nova("fora-st", "fora", { st: "cancelled" });
    nova("feita-dentro", "dentro", { st: "done", feita: agora - 30 * dia + 600000 });
    nova("feita-fora", "fora", { st: "done", feita: agora - 30 * dia - 60000 });
    nova("feita-virada", "03h UTC", { st: "done", feita: Math.floor(agora / dia) * dia - 5 * dia + 3 * 3600000 - 1 });
  });
  sql(bordaArq, (db) => {
    const ins = db.prepare(`INSERT INTO TaskArquivada (id, arquivadaEm, completedAt, goalId, workspace, title, payload)
      VALUES (?, ?, ?, NULL, ?, ?, ?)`);
    const t = { sourcePath: "E:\\x", deadline: "2026-12-01" };
    const nova = (id, payload, ws = "financas", feita = agora - dia) =>
      ins.run(id, agora, feita, ws, id, JSON.stringify(payload));
    nova("arq-task", { task: t });
    nova("arq-tarefa", { task: null, tarefa: t });
    nova("arq-plano", t);
    nova("arq-sem-campos", { task: {} });
    nova("arq-fora-ws", { task: t }, "produtos");
    nova("arq-antiga", { task: t }, "financas", agora - 31 * dia);
  });
  cenario("bordas", borda, bordaArq, (r) => {
    for (const id of ["feita-dentro", "arq-task", "arq-tarefa", "arq-plano", "arq-sem-campos", "feita-virada"]) {
      assert.ok(r.feitas.includes(`"${id}"`), `faltou ${id}`);
    }
    for (const id of ["feita-fora", "arq-antiga", "arq-fora-ws", "fora-ws", "fora-st"]) {
      assert.ok(!r.feitas.includes(`"${id}"`) && !r.abertas.includes(`"${id}"`), `sobrou ${id}`);
    }
  });

  // 3. Sem banco de arquivo.
  cenario("sem-arquivo", base, null, (r) => assert.ok(r.abertas.includes('"bancoDeArquivoLido": false')));

  // 4. Listas vazias.
  const vazio = `${raiz}/vazio.db`;
  copyFileSync(base, vazio);
  sql(vazio, (db) => db.exec("DELETE FROM Task"));
  cenario("vazio", vazio, null, (r) => assert.ok(r.abertas.includes('"total": 0')));

  // 5. Banco sem as tabelas: os dois falham sem gravar.
  const ruim = `${raiz}/ruim.db`;
  sql(ruim, (db) => db.exec("CREATE TABLE nada(x)"));
  cenario("sem-tabela", ruim, null, (r) => assert.deepEqual([r.codigo, r.abertas, r.feitas], [1, null, null]));
} finally {
  rmSync(raiz, { recursive: true, force: true });
}

console.log(falhas.length ? `${falhas.length} falha(s): ${falhas.join(", ")}` : "sem falha");
process.exitCode = falhas.length ? 1 : 0;
