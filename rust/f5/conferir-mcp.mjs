// Projeto Rust, F5: confere um servidor MCP contra o MCP em TS, lado a lado.
//
// Cada cenário tem um processo por lado e uma cópia própria do banco: o esquema vem do
// rust/f0/base.db, as linhas são apagadas e semeadas aqui (tudo fictício). Compara cada resposta
// (JSON-RPC cru) e o banco inteiro depois que o processo sai. Nenhuma resposta é guardada no repo.
//
// Normalizado, e só isto: id cuid criado na rodada, instante criado na rodada e batchId UUID v4.
// Passos com `livre` comparam a forma do erro (isError ou erro JSON-RPC); o texto vira nota. Só para
// texto gerado pelo zod, pelo SDK ou pelo Prisma (lista no README). Texto do app tem de ser igual.
//
// Uso (raiz do worktree):
//   node rust/f5/conferir-mcp.mjs                          TS contra TS (prova do próprio script)
//   node rust/f5/conferir-mcp.mjs -- <exe> [args...]       TS contra outro servidor
//   --env-b CHAVE=VALOR   ambiente só do lado B (para provar que a diferença aparece)
//   --so texto            só os cenários cujo nome contém o texto
import { DatabaseSync } from "node:sqlite";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "../..");
const base = path.join(raiz, "rust/f0/base.db");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f5-mcp-"));
const TS = [process.execPath, path.join(raiz, "node_modules/tsx/dist/cli.mjs"), "mcp-server/index.ts"];

const args = process.argv.slice(2);
const corte = args.indexOf("--");
const opcoes = corte < 0 ? args : args.slice(0, corte);
const comandoB = corte < 0 ? TS : args.slice(corte + 1);
const envB = {};
let so = "";
for (let i = 0; i < opcoes.length; i += 2) {
  if (opcoes[i] === "--env-b") {
    const [k, ...v] = opcoes[i + 1].split("=");
    envB[k] = v.join("=");
  } else if (opcoes[i] === "--so") so = opcoes[i + 1];
  else throw new Error(`opção desconhecida: ${opcoes[i]}`);
}
if (!comandoB.length) throw new Error("faltou o comando depois de --");

// ---------- banco ----------
const T0 = Date.parse("2026-11-01T12:00:00Z");
const DIA = 24 * 60 * 60 * 1000;

function inserir(db, tabela, linha) {
  const cols = Object.keys(linha);
  db.prepare(`insert into "${tabela}" (${cols.map((c) => `"${c}"`)}) values (${cols.map(() => "?")})`).run(...Object.values(linha));
}
const tabelas = (db) =>
  db.prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name").all().map((t) => t.name);

const tarefa = (db, id, extra = {}) =>
  inserir(db, "Task", { id, title: `tarefa ${id}`, workspace: "produtos", createdAt: T0, updatedAt: T0, ...extra });
const sugestao = (db, id, extra = {}) =>
  inserir(db, "Suggestion", { id, taskId: "t_a", kind: "deadline", value: "2026-12-20", rationale: "porque sim", createdAt: T0, ...extra });

function semearPadrao(db) {
  inserir(db, "Goal", { id: "g_pai", title: "objetivo pai", createdAt: T0, updatedAt: T0, concluidasArquivadas: 2 });
  inserir(db, "Goal", { id: "g_filho", title: "objetivo filho", parentGoalId: "g_pai", createdAt: T0 + 1, updatedAt: T0 });
  tarefa(db, "t_a", { plannedFor: "2026-12-10", deadline: "2026-12-15", goalId: "g_filho", description: "ação com acento 😀" });
  tarefa(db, "t_b", { plannedFor: "2026-12-05", order: 2, createdAt: T0 + 1 });
  tarefa(db, "t_c", { workspace: "pessoal", order: 1, createdAt: T0 + 2 });
  tarefa(db, "t_d", { status: "done", completedAt: T0 + DIA, plannedFor: "2026-11-30", goalId: "g_pai", createdAt: T0 + 3 });
  tarefa(db, "t_e", { status: "waiting", plannedFor: "2026-12-05", order: 1, createdAt: T0 + 4, parentId: "t_a", dependsOnId: "t_b" });
  tarefa(db, "t_f", { status: "doing", deadline: "2026-12-06", createdAt: T0 + 5 });
}

function semearListas(db) {
  semearPadrao(db);
  sugestao(db, "s_pendente");
  sugestao(db, "s_obsoleta", { kind: "plannedFor", createdAt: T0 - DIA });
  sugestao(db, "s_recusada", { status: "rejected", decidedAt: T0 + DIA });
  sugestao(db, "s_nova", { taskId: null, kind: "newTask", value: '{"title":"x","workspace":"pessoal"}' });
  for (const [id, account, status, dias] of [["e_1", "trabalho", "pendente", 0], ["e_2", "pessoal", "revisado", 10], ["e_3", "trabalho", "pendente", 20]])
    inserir(db, "EmailDigestItem", { id, account, messageId: `m-${id}`, remetente: "alguem@exemplo.invalid", assunto: "assunto", recebidoEm: T0 + dias * DIA, classificacao: "responder", resumo: "resumo", status, createdAt: T0 + dias * DIA });
  for (const [id, origem, quando] of [["o_1", "manual", T0], ["o_2", "check-in-manha", Date.parse("2026-11-10T02:59:00Z")], ["o_3", "check-in-manha", Date.parse("2026-11-10T03:00:00Z")]])
    inserir(db, "PerfilObservacao", { id, texto: `obs ${id}`, origem, createdAt: quando });
}

function criarBanco(nome, semear, sql) {
  const destino = path.join(tmp, `${nome}.db`);
  if (!path.resolve(destino).startsWith(path.resolve(os.tmpdir()))) throw new Error("banco fora da pasta temporária");
  const origem = new DatabaseSync(base, { readOnly: true });
  origem.exec(`VACUUM INTO '${destino.replace(/'/g, "''")}'`);
  origem.close();
  const db = new DatabaseSync(destino);
  db.exec("PRAGMA foreign_keys = OFF");
  for (const t of tabelas(db)) db.exec(`delete from "${t}"`);
  db.exec("PRAGMA foreign_keys = ON");
  semear(db);
  if (sql) db.exec(sql);
  const ids = new Set();
  for (const t of tabelas(db)) for (const l of db.prepare(`select * from "${t}"`).all()) ids.add(String(l.id));
  db.close();
  return { destino, ids };
}

function despejar(arquivo) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const s = tabelas(db).map((t) => `## ${t}\n${db.prepare(`select * from "${t}" order by rowid`).all().map((l) => JSON.stringify(l)).join("\n")}`).join("\n");
  db.close();
  return s;
}

// ---------- normalização ----------
function normalizador(idsSemeados, inicio) {
  const ids = new Map();
  const lotes = new Map();
  const rotulo = (mapa, chave, nome) => {
    if (!mapa.has(chave)) mapa.set(chave, `<${nome}:${mapa.size + 1}>`);
    return mapa.get(chave);
  };
  const recente = (ms) => ms >= inicio - 60_000 && ms <= Date.now() + 60_000;
  return (s) =>
    s
      .replace(/\bc[a-z0-9]{24}\b/g, (id) => (idsSemeados.has(id) ? id : rotulo(ids, id, "id")))
      .replace(/\b[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}\b/g, (u) => rotulo(lotes, u, "lote"))
      .replace(/\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/g, (d) => (recente(Date.parse(d)) ? "<agora:iso>" : d))
      .replace(/\b1\d{12}\b/g, (n) => (recente(Number(n)) ? "<agora:ms>" : n));
}

// ---------- cliente MCP cru ----------
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (/^(TAREFAS_|NTFY_|PUSHOVER_)/.test(k) || k === "DATABASE_URL") delete env[k];
  return { ...env, ...extra };
}

function abrir(comando, env) {
  const p = spawn(comando[0], comando.slice(1), { cwd: raiz, env, stdio: ["pipe", "pipe", "pipe"] });
  const espera = new Map();
  let resto = "", erro = "", morto = null;
  const lixo = [];
  p.stderr.on("data", (d) => (erro += d));
  p.stdout.setEncoding("utf8");
  p.stdout.on("data", (d) => {
    const linhas = (resto + d).split("\n");
    resto = linhas.pop();
    for (const l of linhas.filter((x) => x.trim())) {
      let m;
      try { m = JSON.parse(l); } catch { lixo.push(l); continue; }
      espera.get(m.id)?.(m);
      espera.delete(m.id);
    }
  });
  const fim = new Promise((r) => {
    const acabar = (como) => {
      morto = como;
      for (const f of espera.values()) f({ error: { code: "processo saiu", message: erro.slice(-400) } });
      espera.clear();
      r();
    };
    p.on("close", (code) => acabar(code));
    p.on("error", (e) => { erro += e.message; acabar("não iniciou"); });
  });
  let n = 0;
  const pedir = (method, params) =>
    new Promise((resolve) => {
      const id = ++n;
      if (morto !== null) return resolve({ error: { code: "processo saiu", message: erro.slice(-400) } });
      const prazo = setTimeout(() => { espera.delete(id); resolve({ error: { code: "sem resposta", message: "30 s" } }); }, 30_000);
      espera.set(id, (m) => { clearTimeout(prazo); const { id: _, jsonrpc: __, ...corpo } = m; resolve(corpo); });
      p.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params }) + "\n");
    });
  const notificar = (method) => p.stdin.write(JSON.stringify({ jsonrpc: "2.0", method }) + "\n");
  const fechar = async () => {
    p.stdin.end();
    const prazo = setTimeout(() => p.kill(), 10_000);
    await fim;
    clearTimeout(prazo);
    return lixo;
  };
  return { pedir, notificar, fechar };
}

const texto = (r) => r?.result?.content?.[0]?.text ?? "";
const dados = (r) => JSON.parse(texto(r));
const forma = (r) => (r.error ? `rpc ${r.error.code}` : r.result?.isError ? "isError" : "ok");

// ---------- cenários ----------
// Passo: t(ferramenta, argumentos, {espera, livre}) ou m(método, params, ...). `argumentos` pode ser
// função das respostas anteriores. `espera` (padrão "ok") vale para o lado A: sem ela, dois lados
// errando igual passariam em silêncio.
const t = (nome, argumentos = {}, o = {}) => ({ metodo: "tools/call", params: (ant) => ({ name: nome, arguments: typeof argumentos === "function" ? argumentos(ant) : argumentos }), rotulo: nome, ...o });
const erro = (nome, argumentos, o = {}) => t(nome, argumentos, { espera: "isError", ...o });
const invalido = (nome, argumentos) => erro(nome, argumentos, { livre: true });

const b64 = (v) => Buffer.from(typeof v === "string" ? v : JSON.stringify(v)).toString("base64url");
const CURSOR_BOM = [0, "2026-12-05", null, 1, T0 + 4, "t_e"];
const cursorDe = (ant) => dados(ant.at(-1)).proximoCursor;
const confere = (condicao) => ({ verifica: condicao });

const email = (extra = {}) => ({ account: "trabalho", messageId: "m-novo", remetente: "r@exemplo.invalid", assunto: "a", recebidoEm: "2026-12-01T10:00:00-03:00", classificacao: "ignorar", resumo: "  resumo  ", ...extra });
const turno = (extra = {}) => ({ sessionId: "sess-1", cwd: "E:/work/Produtos/tarefas", summary: "fiz\u0000 coisas\r\ncom acento ç 😀", ...extra });
const logs = (r) => r.banco.split("## WorkLog\n")[1].split("\n## ")[0].split("\n").filter(Boolean).map((l) => JSON.parse(l.replaceAll("<agora:ms>", "0")));
const nLogs = (r) => logs(r).length;

const cenarios = [
  {
    nome: "create_task",
    passos: [
      t("create_task", { title: "só o mínimo", workspace: "pessoal" }),
      t("create_task", { title: " completa ", workspace: "produtos", description: "d\u0007 ç 😀", plannedFor: "2026-12-10", plannedTime: "09:30", deadline: "2026-12-12", deadlineTime: "18:00", sourcePath: "E:\\work\\produtos\\x", parentId: "t_a", dependsOnId: "t_b", estimateMin: 30, goalId: "g_pai" }),
      t("create_task", { title: "chaves fora do schema", workspace: "pessoal", priority: "alta", status: "done", frequency: "DAILY" }),
      erro("create_task", { title: "pai inexistente", workspace: "pessoal", parentId: "nao-existe" }, { livre: true }),
      erro("create_task", { title: "   ", workspace: "pessoal" }),
    ],
  },
  { nome: "create_task_origem_auto", env: { TAREFAS_ORIGEM_AUTO: "1" }, passos: [t("create_task", { title: "pela rotina", workspace: "pessoal", goalId: "g_pai" })] },
  {
    nome: "create_task_origem_padrao",
    passos: [t("create_task", { title: "normal", workspace: "pessoal", goalId: "g_pai", plannedFor: "2026-12-10" })],
  },
  {
    nome: "update_task",
    passos: [
      t("update_task", { id: "t_a", title: "novo título" }),
      t("update_task", { id: "t_a", description: null, plannedFor: null, deadline: null }),
      t("update_task", { id: "t_a", description: "volta", plannedFor: "2026-12-11", plannedTime: "08:00", deadline: "2026-12-13", deadlineTime: "12:00", priority: "alta", order: 7, sourcePath: "E:\\x" }),
      t("update_task", { id: "t_a", priority: null, plannedTime: null, deadlineTime: null, sourcePath: null }),
      t("update_task", { id: "t_a" }),
      t("update_task", { id: "t_a", goalId: "g_pai", estimateMin: 5, frequency: "DAILY" }),
      t("update_task", { id: "t_c", parentId: "t_a", dependsOnId: "t_b", workspace: "musica" }),
      t("update_task", { id: "t_c", parentId: null, dependsOnId: null }),
      t("update_task", { id: "t_b", status: "doing" }),
      t("update_task", { id: "t_b", status: "done" }),
      t("update_task", { id: "t_b", status: "todo" }),
      erro("update_task", { id: "t_a", parentId: "t_a" }),
      erro("update_task", { id: "t_a", parentId: "t_e" }),
      erro("update_task", { id: "t_c", dependsOnId: "nao-existe" }, { livre: true }),
      erro("update_task", { id: "nao-existe", title: "x" }),
    ],
  },
  {
    nome: "complete_task",
    passos: [t("complete_task", { id: "t_a" }), t("complete_task", { id: "t_a" }, { espera: undefined }), t("complete_task", { id: "t_f" }), erro("complete_task", { id: "nao-existe" })],
  },
  {
    nome: "list_tasks",
    passos: [
      t("list_tasks", {}, confere((r) => dados(r).total === 5)),
      t("list_tasks", { status: "done" }, confere((r) => dados(r).total === 1)),
      t("list_tasks", { workspace: "pessoal" }),
      t("list_tasks", { dueBefore: "2026-12-05" }),
      t("list_tasks", { limite: 2 }, confere((r) => dados(r).truncado === true)),
      t("list_tasks", (ant) => ({ limite: 2, cursor: cursorDe(ant) }), confere((r) => dados(r).retornadas === 2)),
      t("list_tasks", (ant) => ({ limite: 2, cursor: cursorDe(ant) }), confere((r) => dados(r).truncado === false)),
      t("list_tasks", { cursor: b64(CURSOR_BOM) }),
      t("list_tasks", { cursor: `  ${b64(CURSOR_BOM)}==  ` }, { espera: undefined }),
      t("list_tasks", { cursor: Buffer.from(JSON.stringify(CURSOR_BOM)).toString("base64") }, { espera: undefined }),
      erro("list_tasks", { cursor: "lixo!!!" }),
      erro("list_tasks", { cursor: b64(CURSOR_BOM).slice(0, 10) }),
      erro("list_tasks", { cursor: b64({ a: 1 }) }),
      erro("list_tasks", { cursor: b64([2, null, null, 0, 0, "x"]) }),
      erro("list_tasks", { cursor: b64([0, "ontem", null, 0, 0, "x"]) }),
      erro("list_tasks", { cursor: b64([0, null, null, 0, 0, ""]) }),
      invalido("list_tasks", { limite: 0 }),
      invalido("list_tasks", { limite: 201 }),
      invalido("list_tasks", { limite: "2" }),
      invalido("list_tasks", { cursor: "a".repeat(401) }),
    ],
  },
  {
    nome: "list_tasks_teto",
    // 5 × 15.000 unidades UTF-16 (muito mais em bytes): o teto de 60.000 tem de cortar igual.
    semear: (db) => { for (let i = 1; i <= 5; i++) tarefa(db, `t_g${i}`, { description: "á😀".repeat(5000), order: i }); },
    passos: [t("list_tasks", {}, confere((r) => dados(r).retornadas === 3)), t("list_tasks", (ant) => ({ cursor: cursorDe(ant) }), confere((r) => dados(r).retornadas === 2))],
  },
  {
    nome: "list_tasks_gigante",
    semear: (db) => tarefa(db, "t_g", { description: "x".repeat(70_000) }),
    passos: [t("list_tasks", {}, confere((r) => dados(r).retornadas === 0))],
  },
  {
    nome: "leituras",
    semear: semearListas,
    passos: [
      t("list_suggestions", {}, confere((r) => dados(r).length === 4)),
      t("list_suggestions", { status: "pending" }, confere((r) => dados(r).length === 2)),
      t("list_suggestions", { status: "rejected" }),
      t("list_suggestions", { status: "stale" }),
      t("list_suggestions", { taskId: "t_a", status: "pending" }),
      t("list_goals", {}, confere((r) => dados(r).length > 0)),
      t("list_goals", { qualquer: 1 }),
      t("list_perfil_observacoes", {}, confere((r) => dados(r).length === 3)),
      t("list_perfil_observacoes", { origem: "check-in-manha" }),
      t("list_perfil_observacoes", { desde: "2026-11-10" }),
      t("list_perfil_observacoes", { desde: "2026-13-45" }, { espera: "isError", livre: true }),
      t("get_perfil_tdah"),
      t("get_perfil_tdah"),
      t("list_email_digest_items", {}, confere((r) => dados(r).length === 3)),
      t("list_email_digest_items", { status: "pendente" }),
      t("list_email_digest_items", { recebidoDesde: "2026-11-11" }, confere((r) => dados(r).length === 2)),
      t("list_email_digest_items", { somenteIds: true }),
      t("list_email_digest_items", { somenteIds: "true" }),
      t("list_email_digest_items", { somenteIds: false }),
      t("list_email_digest_items", { somenteIds: "false" }),
      erro("list_email_digest_items", { recebidoDesde: "2026-99-99" }),
      invalido("list_email_digest_items", { somenteIds: "sim" }),
      invalido("list_perfil_observacoes", { origem: "outra" }),
      invalido("list_suggestions", { status: "outra" }),
    ],
  },
  {
    nome: "perfil_preenchido",
    semear: (db) => inserir(db, "PerfilTdah", { id: 1, diagnosticos: "d fictício", gatilhos: null, regulacao: "r" }),
    passos: [t("get_perfil_tdah")],
  },
  {
    nome: "propose",
    passos: [
      t("propose_planned_for", { taskId: "t_a", plannedFor: "2026-12-20", rationale: "r\u0000\r\n ç" }),
      t("propose_deadline", { taskId: "t_a", deadline: "2026-12-21", rationale: "r" }),
      t("propose_dependency", { taskId: "t_a", dependsOnId: "t_c", rationale: "r" }),
      t("propose_parent", { taskId: "t_c", parentId: "t_a", rationale: "r" }),
      t("propose_breakdown", { taskId: "t_a", titles: ["um", "dois \"aspas\" 😀\u2028"], rationale: "r" }),
      t("propose_link_goal", { taskId: "t_c", goalId: "g_pai", rationale: "r" }),
      t("propose_new_task", { rationale: "r", deadline: "2026-12-30", title: "nova", workspace: "pessoal", sourcePath: "E:\\nao-pode" }),
      t("propose_new_task", { title: "nova cheia", workspace: "financas", description: "d", plannedFor: "2026-12-29", deadline: "2026-12-30", rationale: "r" }),
      t("propose_new_goal", { rationale: "r", title: "g" }),
      t("propose_new_goal", { title: "g2", description: "d", parentGoalId: "nao-existe", rationale: "r" }),
      erro("propose_deadline", { taskId: "nao-existe", deadline: "2026-12-21", rationale: "r" }, { livre: true }),
      invalido("propose_breakdown", { taskId: "t_a", titles: [], rationale: "r" }),
      invalido("propose_deadline", { taskId: "t_a", deadline: "amanhã", rationale: "r" }),
      invalido("propose_new_task", { title: "x", workspace: "outro", rationale: "r" }),
    ],
  },
  {
    nome: "propose_plan",
    passos: [
      t("propose_plan", { items: [{ taskId: "t_a", kind: "deadline", value: "2026-12-01", rationale: "r", extra: 1 }, { kind: "newGoal", value: "{}", rationale: "r" }] }),
      erro("propose_plan", { items: [{ taskId: "t_a", kind: "parent", value: "t_b", rationale: "fica gravada" }, { taskId: "t_a", kind: "newTask", value: "{}", rationale: "r" }, { taskId: "t_b", kind: "parent", value: "t_a", rationale: "não chega" }] }),
      erro("propose_plan", { items: [{ kind: "deadline", value: "2026-12-01", rationale: "r" }] }),
      invalido("propose_plan", { items: [] }),
      invalido("propose_plan", { items: [{ taskId: "t_a", kind: "outro", value: "v", rationale: "r" }] }),
    ],
  },
  {
    nome: "email_propor",
    passos: [
      t("propose_email_digest_item", email({ rascunhoId: "d-1" })),
      t("propose_email_digest_item", email({ resumo: "não sobrescreve" })),
      t("propose_email_digest_item", email({ messageId: "  m-novo  " })),
      t("propose_email_digest_item", email({ messageId: "m-2", recebidoEm: "2026-12-01" })),
      t("propose_email_digest_item", email({ messageId: "m-3", recebidoEm: "Tue, 1 Dec 2026 10:00:00 GMT" })),
      erro("propose_email_digest_item", email({ messageId: "m-4", resumo: "   " })),
      erro("propose_email_digest_item", email({ messageId: "   " })),
      erro("propose_email_digest_item", email({ messageId: "m-5", recebidoEm: "ontem" }), { livre: true }),
      invalido("propose_email_digest_item", email({ account: "outra" })),
    ],
  },
  {
    nome: "argumentos_invalidos",
    passos: [
      invalido("create_task", { workspace: "pessoal" }),
      invalido("create_task", { title: "", workspace: "pessoal" }),
      invalido("create_task", { title: "x", workspace: "outro" }),
      invalido("create_task", { title: "x", workspace: "pessoal", estimateMin: "5" }),
      invalido("create_task", { title: "x", workspace: "pessoal", estimateMin: 1.5 }),
      invalido("create_task", { title: "x", workspace: "pessoal", plannedFor: "10/12/2026" }),
      invalido("create_task", { title: "x", workspace: "pessoal", plannedFor: null }),
      invalido("update_task", { id: "t_a", title: null }),
      invalido("complete_task", {}),
      invalido("log_work", { sessionId: "s", cwd: "c" }),
      erro("nao_existe", {}, { livre: true }),
    ],
  },
  {
    nome: "log_work_limpa",
    passos: [t("log_work", turno(), confere((r) => texto(r) === "ok"))],
    final: (a) => nLogs(a) === 0,
  },
  {
    nome: "log_work_suja",
    passos: [
      t("mark_session_dirty"),
      t("log_work", turno({ promptId: "p-1", stopHookActive: true })),
      t("log_work", turno({ promptId: "p-1", stopHookActive: "true" })),
      t("log_work", turno({ promptId: "p-1", stopHookActive: "false" })), // grava e limpa a marca
      t("log_work", turno({ promptId: "p-2" })), // limpa: não grava
      t("mark_session_dirty"),
      t("log_work", turno({ promptId: "p-1" })), // repetido: não grava, marca fica
      t("log_work", turno({ promptId: "p-3", stopHookActive: false, cwd: "E:\\work\\produtos-x", summary: "a".repeat(1998) + "😀fim" })), // o corte cai depois do emoji
      t("mark_session_dirty"),
      t("log_work", turno({ cwd: "C:\\fora\u0007\r\n" })), // sem promptId
      t("mark_session_dirty"),
      t("log_work", turno({ promptId: "", cwd: "E:\\work\\financas" })),
    ],
    final: (a) => nLogs(a) === 4,
  },
  {
    // O corte em 2000 unidades UTF-16 parte o emoji. D5 (ok do usuário, 05/12): o TS não grava aquele
    // turno; o outro servidor grava sem a metade solta. `bancoD5` confere o banco de B no lugar da
    // comparação (não vale em TS contra TS).
    nome: "log_work_corte_no_emoji",
    bancoD5: (b) => nLogs(b) === 1 && logs(b)[0].promptId === "p-1" && logs(b)[0].summary === "a".repeat(1999),
    passos: [t("mark_session_dirty"), t("log_work", turno({ promptId: "p-1", summary: "a".repeat(1999) + "😀fim" }), confere((r) => texto(r) === "ok")), t("log_work", turno({ promptId: "p-2" }))], // a marca ficou: só aquele turno se perde
    final: (a) => nLogs(a) === 1,
  },
  {
    // Meio par substituto já na entrada. D5 (ok do usuário, 05/12: "A"): o TS responde "ok" e não grava;
    // o outro servidor tira a metade solta e grava.
    nome: "log_work_meio_emoji_na_entrada",
    bancoD5: (b) => nLogs(b) === 1 && logs(b)[0].promptId === "p-1" && logs(b)[0].summary === "meio  fim 😀",
    passos: [t("mark_session_dirty"), t("log_work", turno({ promptId: "p-1", summary: "meio \ud83d fim 😀" }), confere((r) => texto(r) === "ok")), t("log_work", turno({ promptId: "p-2" })), t("list_goals", { x: "\udc00" })],
    final: (a) => nLogs(a) === 1 && logs(a)[0].promptId === "p-2",
  },
  {
    nome: "log_work_erro",
    sql: `create trigger trava before insert on "WorkLog" when new.sessionId = 'trava' begin select raise(abort, 'bloqueado'); end;`,
    passos: [
      t("mark_session_dirty"),
      t("log_work", turno({ sessionId: "trava", promptId: "p-1" }), confere((r) => texto(r) === "ok")),
      t("log_work", turno({ promptId: "p-2" })), // a marca continuou: grava
    ],
    final: (a) => nLogs(a) === 1,
  },
];

// ---------- execução ----------
let falhas = 0, passosRodados = 0, notas = 0, rodados = 0;
const falha = (msg) => { falhas++; console.log(`  FALHA: ${msg}`); };
const trecho = (a, b) => {
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  const de = Math.max(0, i - 80);
  return `\n      A: ${JSON.stringify(a.slice(de, i + 120))}\n      B: ${JSON.stringify(b.slice(de, i + 120))}`;
};

async function lado(c, nome, comando, extra) {
  const { destino, ids } = criarBanco(`${c.nome}-${nome}`, c.semear ?? semearPadrao, c.sql);
  const inicio = Date.now();
  const s = abrir(comando, ambiente({ DATABASE_URL: `file:${destino}`, TAREFAS_WORKSPACE_ROOT: "E:\\work\\", ...c.env, ...extra }));
  const respostas = [await s.pedir("initialize", { protocolVersion: c.protocolo ?? "2025-06-18", capabilities: {}, clientInfo: { name: "conferencia", version: "0" } })];
  s.notificar("notifications/initialized");
  const passos = [];
  for (const p of c.passos) {
    let params;
    try { params = typeof p.params === "function" ? p.params(passos) : p.params; } catch (e) { params = { name: "cursor-indisponivel", arguments: {} }; }
    passos.push(await s.pedir(p.metodo, params));
  }
  const lixo = await s.fechar();
  const limpar = normalizador(ids, inicio);
  return {
    respostas: [...respostas, ...passos].map((r) => ({ cru: r, limpo: limpar(JSON.stringify(r)) })),
    banco: limpar(despejar(destino)),
    lixo,
  };
}

const versoes = ["2025-06-18", "2025-03-26", "2024-11-05", "2024-10-07", "2025-11-25", "2099-01-01", "1.0"];
for (const v of versoes) cenarios.push({ nome: `protocolo_${v}`, protocolo: v, passos: [{ metodo: "tools/list", params: {}, rotulo: "tools/list", contrato: v === "2025-06-18" }] });

for (const c of cenarios.filter((x) => x.nome.includes(so))) {
  rodados++;
  console.log(`cenário ${c.nome}`);
  const a = await lado(c, "a", TS, {});
  const b = await lado(c, "b", comandoB, envB);
  const passos = [{ rotulo: "initialize" }, ...c.passos];
  passos.forEach((p, i) => {
    passosRodados++;
    const ra = a.respostas[i], rb = b.respostas[i];
    const onde = `passo ${i} (${p.rotulo})`;
    const esperado = "espera" in p ? p.espera : "ok";
    if (esperado !== undefined && forma(ra.cru) !== esperado) falha(`${onde}: o TS respondeu ${forma(ra.cru)}, o cenário supõe ${esperado}: ${ra.limpo.slice(0, 300)}`);
    if (p.verifica) {
      let vale = false;
      try { vale = p.verifica(ra.cru); } catch {}
      if (!vale) falha(`${onde}: verificação sobre o TS não bateu: ${ra.limpo.slice(0, 300)}`);
    }
    if (p.contrato) {
      const contrato = JSON.parse(fs.readFileSync(path.join(aqui, "contrato-mcp.json"), "utf8")
        .replaceAll("{{NOME}}", "the user")
        .replaceAll("{{AREAS}}", " (financas/atelier/musica/produtos/comercial)")
        .replaceAll("{{PASTAS}}", "um caso em financas/casos/, um projeto em produtos/, etc."));
      if (JSON.stringify(rb.cru.result?.tools) !== JSON.stringify(contrato.tools)) falha(`${onde}: tools/list de B difere do contrato-mcp.json`);
    }
    if (ra.limpo === rb.limpo) return;
    if (p.livre && forma(ra.cru) === forma(rb.cru) && forma(ra.cru) !== "ok") {
      notas++;
      console.log(`  nota ${onde}: mesmo tipo de erro (${forma(ra.cru)}), texto diferente${trecho(ra.limpo, rb.limpo)}`);
      return;
    }
    falha(`${onde}: resposta diferente${trecho(ra.limpo, rb.limpo)}`);
  });
  if (c.bancoD5 && comandoB !== TS) {
    if (!c.bancoD5(b)) falha(`banco de B fora da D5 declarada${trecho(a.banco, b.banco)}`);
  } else if (a.banco !== b.banco) falha(`banco diferente${trecho(a.banco, b.banco)}`);
  if (c.final && !c.final(a)) falha("verificação final sobre o banco do TS não bateu");
  if (b.lixo.length) falha(`B escreveu fora do protocolo no stdout: ${JSON.stringify(b.lixo[0].slice(0, 200))}`);
}

if (falhas === 0) fs.rmSync(tmp, { recursive: true, force: true });
else console.log(`bancos em ${tmp}`);
console.log(falhas === 0 ? `OK: ${rodados} cenários, ${passosRodados} passos, ${notas} nota(s)` : `${falhas} falha(s) em ${rodados} cenários, ${passosRodados} passos`);
process.exit(falhas === 0 && rodados > 0 ? 0 : 1);
