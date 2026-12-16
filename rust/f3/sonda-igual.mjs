// Projeto Rust, F3: prova byte a byte das rotas de LEITURA portadas.
//
// Por que existe: o `app replay` compara o corpo como texto com coringas `[..]`
// (ids e datas normalizados). O JSON vem numa linha só, e um `[..]` colado a um
// id casa qualquer trecho da linha, inclusive itens inteiros: uma lista com um
// item A MAIS passou no replay (mutação no filtro de status do email-digest, fatia
// 3). Sem coringa, o replay acusa (`body $.alertas`, length). GET não cria id nem
// data, então Node e Rust, cada um numa cópia igual do base.db, têm de responder
// os mesmos bytes, sem normalizador nenhum.
//
// Uso (ambiente da F0 carregado, binário já compilado):
//   node rust/f3/sonda-igual.mjs [caminho ...]
// Sem caminhos: todas as rotas GET sem parâmetro ligadas em rust/app/rust-anything.json.
// Sobe o server.exe duas vezes: uma com as rotas no Rust, outra com o kill switch
// (`RUST_ANYTHING_UNIT_TAREFAS_API=original`, tudo no Node). Antes, grava nas duas
// cópias uma linha de Settings com meta inteira (`5`), para provar o `5` contra `5.0`
// sem mexer no base.db nem na régua da F2.
import { spawn, execFileSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "..", "..");
const exe = path.join(raiz, "rust", "app", "target", "debug", "server.exe");
const base = path.join(raiz, "rust", "f0", "base.db");

function rotasLigadas() {
  const m = JSON.parse(readFileSync(path.join(raiz, "rust", "app", "rust-anything.json"), "utf8"));
  return m.units
    .flatMap((u) => u.routes)
    .filter((r) => r.startsWith("GET ") && !r.includes(":") && !r.includes("{"))
    .map((r) => r.slice(4));
}

// --sessoes-vivas (subfatia 5 de /api/sessoes): o base.db e a fixture nao tem processo vivo, entao
// "confirmada", "aberta_parada", a ressalva de /clear e contagemAbertaParada > 0 nunca aparecem.
// Este modo sobe dois powershell.exe de verdade e grava nas DUAS copias do banco linhas com o PID
// deles, e numa copia da pasta de transcripts (e da de sidecars) os arquivos que levam a cada ramo.
const vivas = process.argv.includes("--sessoes-vivas");
const VIVA = {
  A: "5e550000-0000-4000-8000-0000000000a1", // ps1, transcript de 2 h, orfa recente no mesmo cwd: ressalva
  C: "5e550000-0000-4000-8000-0000000000a3", // ps2, transcript de 3 h, sidecar de aprovacao: aberta_parada
  D: "5e550000-0000-4000-8000-0000000000a4", // ps1 sem transcript: aberta, mtime ausente
  E: "5e550000-0000-4000-8000-0000000000a5", // ps2 com spawnedAt 10 min fora: negada, encerrada agora
  O: "5e550000-0000-4000-8000-0000000000af", // orfa do A
};
let processosVivos = [];
let linhasVivas = [];

function prepararVivas(dir) {
  const t = Date.now();
  const ps = [0, 1].map(() =>
    spawn("powershell.exe", ["-NoLogo", "-NoProfile", "-Command", "Start-Sleep 900"], { stdio: "ignore", windowsHide: true })
  );
  processosVivos = ps;
  const [p1, p2] = ps.map((p) => p.pid);
  // spawnedAt 90 s antes da criacao (dentro da tolerancia de 2 min) para a orfa ficar depois dele.
  const sp = t - 90_000;
  linhasVivas = [
    [VIVA.A, p1, sp, "E:\\exemplo\\financas\\vivo"],
    [VIVA.C, p2, sp, "E:\\exemplo\\musica"],
    [VIVA.D, p1, sp, "E:\\exemplo\\produtos"],
    [VIVA.E, p2, t - 600_000, "E:\\exemplo\\comercial"],
  ];
  const projetos = path.join(dir, "projetos");
  const aprovacao = path.join(dir, "aprovacao");
  cpSync(process.env.TAREFAS_CLAUDE_PROJECTS_DIR, projetos, { recursive: true, preserveTimestamps: true });
  cpSync(process.env.TAREFAS_SIDECAR_APROVACAO_DIR, aprovacao, { recursive: true, preserveTimestamps: true });
  const pasta = path.join(projetos, "E--exemplo-vivas");
  mkdirSync(pasta, { recursive: true });
  const transcript = (id, cwd, mtime) => {
    const f = path.join(pasta, `${id}.jsonl`);
    const ts = new Date(mtime).toISOString();
    writeFileSync(
      f,
      JSON.stringify({ type: "user", sessionId: id, cwd, timestamp: ts, message: { role: "user", content: "pedido ficticio" } }) +
        "\n" +
        JSON.stringify({ type: "assistant", sessionId: id, timestamp: ts, message: { id: `msg_${id.slice(-2)}`, model: "claude-sonnet-5", usage: { input_tokens: 10, output_tokens: 3 } } }) +
        "\n"
    );
    utimesSync(f, new Date(mtime), new Date(mtime));
  };
  transcript(VIVA.A, "E:\\exemplo\\financas\\vivo", t - 2 * 3600_000);
  transcript(VIVA.C, "E:\\exemplo\\musica", t - 3 * 3600_000);
  transcript(VIVA.O, "e:/exemplo/financas/vivo", t - 30_000);
  const sc = path.join(aprovacao, `${VIVA.C}.json`);
  writeFileSync(sc, JSON.stringify({ at: new Date(t - 60_000).toISOString(), message: "aprovar ficticio" }));
  utimesSync(sc, new Date(t - 60_000), new Date(t - 60_000));
  return { TAREFAS_CLAUDE_PROJECTS_DIR: projetos, TAREFAS_SIDECAR_APROVACAO_DIR: aprovacao };
}

function copiaDoBanco(dir, nome) {
  const destino = path.join(dir, nome);
  copyFileSync(base, destino);
  const db = new DatabaseSync(destino);
  db.prepare(
    `INSERT OR REPLACE INTO "Settings" ("id","workStart","workEnd","lunchMin","dayStartOffsetH","pausedUntil","metaCusto5hUsd","metaCusto7dUsd","metaTokens5h") VALUES (1,'09:00','18:00',60,0,NULL,12.5,5,2000000)`,
  ).run();
  // Fatia 7: URL do ICS com escapes (aspas, barra invertida, tab, acento, U+2028) e eventos com
  // createdAt empatado, inseridos fora da ordem do id: a ordem do empate é a do SQLite.
  db.prepare(`INSERT OR REPLACE INTO "IcsCacheExterno" ("id","url","fetchedAt","eventosJson") VALUES (1,?,0,'[]')`).run(
    'https://exemplo.test/cal.ics?a="1"&b=\\x\tcé\u2028<fim>',
  );
  const T = "cmx3cbynj0007mkiohrvk2x8l";
  for (const [id, quando, campo] of [
    ["cevz30000000000000000000a", 1764600000000, "status"],
    ["cevz10000000000000000000a", 1764600000000, "titulo"],
    ["cevz20000000000000000000a", 1764600000000, "prazo"],
    ["cevz00000000000000000000a", 1764600000500, "notas"],
  ]) {
    db.prepare(
      `INSERT INTO "TaskEvento" ("id","taskId","campo","valorAntigo","valorNovo","origem","createdAt") VALUES (?,?,?,NULL,'novo "valor"\u00e9','ui',?)`,
    ).run(id, T, campo, quando);
  }
  // Feed ICS: tarefas com prazo e casos de borda (hora sem ":", hora e prazo vazios, done, escapes
  // no título e no workspace, empate de order e createdAt). Clona uma linha real e troca campos.
  const modelo = db.prepare(`SELECT * FROM "Task" LIMIT 1`).get();
  const cols = Object.keys(modelo);
  const ins = db.prepare(`INSERT INTO "Task" (${cols.map((c) => `"${c}"`).join(",")}) VALUES (${cols.map(() => "?").join(",")})`);
  for (const [id, campos] of [
    ["cfeed0000000000000000000a", { title: 'Prazo; com, vírgula \\ barra\nlinha "aspas"', workspace: "ws,;x", deadline: "2026-12-11", deadlineTime: "09:30", status: "todo" }],
    ["cfeed1000000000000000000a", { title: "Hora sem dois pontos", deadline: "2026-12-12", deadlineTime: "0930", status: "doing" }],
    ["cfeed2000000000000000000a", { title: "Prazo vazio", deadline: "", deadlineTime: "10:00", status: "todo" }],
    ["cfeed3000000000000000000a", { title: "Hora vazia", deadline: "2026-12-13", deadlineTime: "", status: "todo" }],
    ["cfeed4000000000000000000a", { title: "Feita com prazo", deadline: "2026-12-14", deadlineTime: null, status: "done" }],
    ["cfeed5000000000000000000a", { title: "Empate B", deadline: "2026-12-15", deadlineTime: null, status: "todo", order: -7, createdAt: 1764600000000 }],
    ["cfeed6000000000000000000a", { title: "Empate A", deadline: "2026-12-16", deadlineTime: "8:5:9", status: "todo", order: -7, createdAt: 1764600000000 }],
    // GET /api/tasks: hoje/ontem/amanhã em São Paulo, plannedFor vazio com doing, done de hoje,
    // concluídas com completedAt nulo e empatado, busca com acento no título e na descrição.
    ...(() => {
      const sp = (d) => new Intl.DateTimeFormat("en-CA", { timeZone: "America/Sao_Paulo" }).format(d);
      const hoje = sp(new Date()), ontem = sp(new Date(Date.now() - 864e5)), amanha = sp(new Date(Date.now() + 864e5));
      return [
        ["choje0000000000000000000a", { title: "Planejada hoje", plannedFor: hoje, status: "todo" }],
        ["choje1000000000000000000a", { title: "Planejada ontem", plannedFor: ontem, status: "waiting" }],
        ["choje2000000000000000000a", { title: "Planejada amanhã", plannedFor: amanha, status: "doing" }],
        ["choje3000000000000000000a", { title: "Fazendo sem data", plannedFor: null, status: "doing" }],
        ["choje4000000000000000000a", { title: "Fazendo data vazia", plannedFor: "", status: "doing" }],
        ["choje5000000000000000000a", { title: "Feita hoje", plannedFor: hoje, status: "done", completedAt: null }],
        ["choje6000000000000000000a", { title: "Feita empate 1", status: "done", completedAt: 1764600000000 }],
        ["choje7000000000000000000a", { title: "Feita empate 2", status: "done", completedAt: 1764600000000 }],
        ["choje8000000000000000000a", { title: "AÇÃO Épica ǅ", description: null, status: "todo" }],
        ["choje9000000000000000000a", { title: "Sem acento", description: "Revisar a ação do réu", status: "todo" }],
      ];
    })(),
  ]) {
    const linha = { ...modelo, id, parentId: null, ...campos };
    if ("googleEventId" in linha) linha.googleEventId = null;
    ins.run(...cols.map((c) => linha[c]));
  }
  // bootAt = agora: nunca fica antes do boot atual menos a tolerancia.
  for (const [id, pid, spawnedAt, cwd] of linhasVivas) {
    db.prepare(
      `INSERT INTO "SessaoClaude" ("id","claudeSessionId","taskId","tituloJanela","cwd","spawnedAt","spawnPid","bootAt","encerradaEm") VALUES (?,?,NULL,?,?,?,?,?,NULL)`,
    ).run(`cviva${id.slice(-2)}00000000000000000`, id, `Janela viva ${id.slice(-2)}`, cwd, spawnedAt, pid, Date.now());
  }
  if (agendaEstado !== undefined) semearAgenda(db);
  db.close();
  return destino;
}

// --agenda=<estado> (fatia 19, GET /api/tasks?view=agenda): troca a linha de ICS da fatia 7 (URL com
// cache vencido) pelo estado pedido e semeia recorrentes, ocorrências,
// bloqueios e prazos. O lado Rust grava o log de repasse; no fim a sonda diz quantos pedidos de
// agenda foram ao Node (esperado 0 em todos os estados).
const agendaArg = process.argv.find((a) => a.startsWith("--agenda="));
const agendaEstado = agendaArg?.slice("--agenda=".length);
const URL_ICS = "https://exemplo.test/agenda.ics";
const EVENTOS_ESTRITOS = [
  { inicio: "2026-12-03T10:00", fim: "2026-12-03T11:30", titulo: 'Reunião "x" é\\b' },
  { inicio: "2026-12-03T10:00", fim: "2026-12-03T10:45", titulo: "Mesmo início", extra: 1 },
  { inicio: "2026-12-04T00:00", fim: "2026-12-05T00:00", titulo: "Feriado" },
  { inicio: "2026-12-06T00:00", fim: "2026-12-08T00:00", titulo: "Viagem" },
  { inicio: "2026-12-07T15:00", fim: "2026-12-07T14:00", titulo: "" },
  { inicio: "2026-12-07T23:59", fim: "2026-12-08T23:58", titulo: "Quase um dia" },
  { inicio: "2027-05-01T10:00", fim: "2027-05-01T11:00", titulo: "Fora da janela" },
  { inicio: "2018-11-03T23:30", fim: "2018-11-04T01:30", titulo: "Entra no horário de verão" },
  { inicio: "2018-02-17T22:00", fim: "2018-02-18T00:30", titulo: "Sai do horário de verão" },
];
const ESTADOS_AGENDA = {
  vazio: null,
  "sem-url": ["", 0, JSON.stringify(EVENTOS_ESTRITOS)],
  fresco: [URL_ICS, 0, JSON.stringify(EVENTOS_ESTRITOS)],
  "repeat-ruim": [URL_ICS, 0, "[]"],
  "repeat-ruim-sem-inicio": [URL_ICS, 0, "[]"],
  "json-ruim": [URL_ICS, 0, "[{"],
  "nao-lista": [URL_ICS, 0, '{"inicio":"2026-12-03T10:00"}'],
  "sem-inicio": [URL_ICS, 0, '[{"fim":"2026-12-03T10:00","titulo":"x"}]'],
  "dst-inexistente": [URL_ICS, 0, '[{"inicio":"2018-11-04T00:30","fim":"2018-11-04T02:00","titulo":"x"}]'],
  vencido: [URL_ICS, 21 * 60_000, JSON.stringify(EVENTOS_ESTRITOS)],
};
const AGENDA_NO_RUST = Object.keys(ESTADOS_AGENDA);
if (agendaEstado !== undefined && !(agendaEstado in ESTADOS_AGENDA)) {
  console.error(`--agenda: estado desconhecido; use um de: ${Object.keys(ESTADOS_AGENDA).join(", ")}`);
  process.exit(2);
}

function semearAgenda(db) {
  db.exec("PRAGMA foreign_keys = OFF");
  db.prepare(`DELETE FROM "IcsCacheExterno"`).run();
  const ics = ESTADOS_AGENDA[agendaEstado];
  if (ics) {
    const [url, idade, eventos] = ics;
    db.prepare(`INSERT INTO "IcsCacheExterno" ("id","url","fetchedAt","eventosJson") VALUES (1,?,?,?)`).run(url, Date.now() - idade, eventos);
  }
  const modelo = db.prepare(`SELECT * FROM "Task" LIMIT 1`).get();
  const cols = Object.keys(modelo);
  const ins = db.prepare(`INSERT INTO "Task" (${cols.map((c) => `"${c}"`).join(",")}) VALUES (${cols.map(() => "?").join(",")})`);
  const base = { parentId: null, dependsOnId: null, plannedFor: null, plannedTime: null, deadline: null, deadlineTime: null, frequency: null, everyX: null, startDate: null, repeatDays: null, estimateMin: null, status: "todo", completedAt: null };
  const linhas = [
    ["cagrec000000000000000000a", { title: "Diária", frequency: "daily", everyX: 1, startDate: "2026-11-28", estimateMin: 15 }],
    ["cagrec100000000000000000a", { title: "A cada 3 dias", frequency: "daily", everyX: 3, startDate: "2026-11-20" }],
    ["cagrec200000000000000000a", { title: "Seg e qua", frequency: "weekly", everyX: 1, startDate: "2026-11-01", repeatDays: '["seg","qua"]', plannedTime: "08:00", estimateMin: 45 }],
    ["cagrec300000000000000000a", { title: "Quinzenal", frequency: "weekly", everyX: 2, startDate: "2026-11-05" }],
    ["cagrec400000000000000000a", { title: "Dia 31", frequency: "monthly", everyX: 1, startDate: "2026-10-31" }],
    ["cagrec500000000000000000a", { title: "Anual", frequency: "yearly", everyX: 1, startDate: "2025-12-05" }],
    ["cagrec600000000000000000a", { title: "everyX zero", frequency: "daily", everyX: 0, startDate: "2026-11-01" }],
    ["cagrec700000000000000000a", { title: "Sem início", frequency: "daily", everyX: 1, startDate: null }],
    ["cagrec800000000000000000a", { title: "Recorrente com plannedFor", frequency: "daily", everyX: 1, startDate: "2026-11-01", plannedFor: "2026-12-03" }],
    ["cagrec900000000000000000a", { title: "Recorrente aguardando", frequency: "daily", everyX: 2, startDate: "2026-11-01", status: "waiting" }],
    ["cagreca00000000000000000a", { title: "Recorrente feita", frequency: "daily", everyX: 1, startDate: "2026-11-01", status: "done", completedAt: 1764600000000 }],
    ["cagdep000000000000000000a", { title: "Dependência aberta", plannedFor: "2026-12-04", plannedTime: "14:00", estimateMin: 600 }],
    ["cagdep100000000000000000a", { title: "Bloqueada", deadline: "2026-12-01", dependsOnId: "cagdep000000000000000000a" }],
    ["cagdep200000000000000000a", { title: "Depende de feita", deadline: "2026-12-05", dependsOnId: "cagreca00000000000000000a" }],
    ["cagdep300000000000000000a", { title: "Depende de inexistente", plannedFor: "2026-12-03", dependsOnId: "cnaoexiste0000000000000a", estimateMin: 0 }],
    ["cagpra000000000000000000a", { title: "Só prazo", deadline: "2026-12-04", deadlineTime: "18:00", estimateMin: 90 }],
    ["cagpra100000000000000000a", { title: "plannedFor vazio", plannedFor: "", deadline: "2026-12-04" }],
    ["cagpra200000000000000000a", { title: "Atrasada", plannedFor: "2026-11-02" }],
    ["cagpra300000000000000000a", { title: "Prazo antigo", deadline: "2018-11-04", estimateMin: 1 }],
    ["cagvaz000000000000000000a", { title: "frequency vazia", frequency: "", everyX: 1, startDate: "2026-11-01", plannedFor: "2026-12-04" }],
    ["cagvaz100000000000000000a", { title: "dependsOnId vazio", dependsOnId: "", deadline: "2026-12-06" }],
    ["cagvaz200000000000000000a", { title: "deadline vazio", deadline: "" }],
  ];
  if (agendaEstado === "repeat-ruim-sem-inicio") {
    linhas.push(["cagrecc00000000000000000a", { title: "repeatDays quebrado sem início", frequency: "weekly", everyX: 1, startDate: null, repeatDays: '["seg"' }]);
  }
  if (agendaEstado === "repeat-ruim") {
    linhas.push(["cagrecb00000000000000000a", { title: "repeatDays quebrado", frequency: "weekly", everyX: 1, startDate: "2026-11-01", repeatDays: '["seg"' }]);
  }
  for (const [id, campos] of linhas) {
    const linha = { ...modelo, ...base, id, ...campos };
    if ("googleEventId" in linha) linha.googleEventId = null;
    if ("goalId" in linha) linha.goalId = null;
    ins.run(...cols.map((c) => linha[c]));
  }
  const oc = db.prepare(`INSERT INTO "TaskOcorrencia" ("id","taskId","date","isDue","completed","pausado","createdAt") VALUES (?,?,?,1,?,0,1764600000000)`);
  oc.run("cagoc0000000000000000000a", "cagrec000000000000000000a", "2026-12-01", 1);
  oc.run("cagoc1000000000000000000a", "cagrec000000000000000000a", "2026-12-02", 0);
  oc.run("cagoc2000000000000000000a", "cagrec200000000000000000a", "2026-11-30", 1);
}

const AGENDA_CAMINHOS = [
  "/api/tasks?view=agenda&from=2026-11-25&to=2026-12-20",
  "/api/tasks?view=agenda&from=2026-12-03&to=2026-12-03",
  "/api/tasks?view=agenda&from=2018-11-01&to=2018-11-10",
  "/api/tasks?view=agenda&from=2018-02-15&to=2018-02-20",
  "/api/tasks?view=agenda&to=2026-12-03&from=2026-12-01&view=hoje",
  "/api/tasks?view=agenda&from=2026-12-03",
  "/api/tasks?view=agenda&from=2026-12-05&to=2026-12-01",
  "/api/tasks?view=agenda&from=2025-01-01&to=2026-01-02",
  "/api/tasks?view=agenda&from=2026-02-30&to=2026-03-01",
];

let envExtra = {};
function subir(porta, banco, killSwitch) {
  const env = { ...process.env, ...envExtra, PORT: String(porta), DATABASE_URL: `file:${banco.replaceAll("\\", "/")}` };
  delete env.RUST_ANYTHING_UNIT_TAREFAS_API;
  delete env.RUST_ANYTHING_FALLBACK_LOG;
  if (killSwitch) env.RUST_ANYTHING_UNIT_TAREFAS_API = "original";
  else if (agendaEstado !== undefined) env.RUST_ANYTHING_FALLBACK_LOG = logRepasse;
  return spawn(exe, [], { env, stdio: "ignore", windowsHide: true });
}

async function pronto(porta) {
  for (let i = 0; i < 120; i++) {
    try {
      const r = await fetch(`http://127.0.0.1:${porta}/api/jobruns`);
      if (r.status < 500) return;
    } catch {}
    await new Promise((ok) => setTimeout(ok, 1000));
  }
  throw new Error(`porta ${porta} não respondeu em 120 s`);
}

async function pedir(porta, caminho) {
  const r = await fetch(`http://127.0.0.1:${porta}${caminho}`);
  const corpo = Buffer.from(await r.arrayBuffer());
  return { status: r.status, tipo: r.headers.get("content-type"), vary: r.headers.get("vary"), corpo };
}

function encerrar(filho) {
  try {
    execFileSync("taskkill", ["/PID", String(filho.pid), "/T", "/F"], { stdio: "ignore" });
  } catch {}
}

const tempo = process.argv.includes("--tempo");
const args = process.argv.slice(2).filter((a) => a !== "--sessoes-vivas" && a !== "--tempo" && !a.startsWith("--agenda="));
const caminhos = args.length > 0 ? args : agendaEstado !== undefined ? AGENDA_CAMINHOS : rotasLigadas();
const dir = mkdtempSync(path.join(tmpdir(), "sonda-f3-"));
const logRepasse = path.join(dir, "repasse.log");
if (vivas) envExtra = prepararVivas(dir);
const portaRust = 3121;
const portaNode = 3122;
const rust = subir(portaRust, copiaDoBanco(dir, "rust.db"), false);
const node = subir(portaNode, copiaDoBanco(dir, "node.db"), true);
let falhas = 0;
try {
  await Promise.all([pronto(portaRust), pronto(portaNode)]);
  const t0 = Date.now();
  for (const c of caminhos) {
    const [a, b] = await Promise.all([pedir(portaRust, c), pedir(portaNode, c)]);
    const mesmoCabecalho = a.status === b.status && a.tipo === b.tipo && a.vary === b.vary;
    const iguais = mesmoCabecalho && a.corpo.equals(b.corpo);
    // /api/sessoes escreve "agora" (encerradaEm da sessao detectada como encerrada): cada servidor
    // le o proprio relogio. So esse caso troca o instante ISO por <agora>, e o relato diz quantos.
    const t1 = Date.now();
    const trocas = [0, 0];
    const semAgora = (buf, k) =>
      buf.toString("utf8").replace(/"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z)"/g, (m, iso) => {
        const ms = Date.parse(iso);
        if (ms < t0 - 5000 || ms > t1 + 5000) return m;
        trocas[k]++;
        return '"<agora>"';
      });
    if (vivas && c.startsWith("/api/sessoes") && a.status === 200) {
      const j = JSON.parse(a.corpo.toString("utf8"));
      if ("contagemAbertaParada" in j) console.log(`  (rust) contagemAbertaParada: ${j.contagemAbertaParada}`);
      for (const x of j.sessoes ?? []) {
        if (!Object.values(VIVA).includes(x.claudeSessionId)) continue;
        console.log(`  (rust) ${x.claudeSessionId.slice(-2)} ${x.estado} ${x.motivo} ressalva=${x.ressalva} aguardando=${JSON.stringify(x.aguardandoAprovacao)} encerradaEm=${x.encerradaEm}`);
      }
    }
    if (iguais) {
      console.log(`igual     ${c} (${a.status}, ${a.corpo.length} bytes)`);
    } else if (mesmoCabecalho && c.startsWith("/api/sessoes") && semAgora(a.corpo, 0) === semAgora(b.corpo, 1)) {
      console.log(`igual     ${c} (${a.status}, ${a.corpo.length} e ${b.corpo.length} bytes; ${trocas[0]} e ${trocas[1]} instantes de agora trocados por <agora>)`);
    } else {
      falhas++;
      // Mostra a vizinhança do 1º byte diferente (corpos longos, como o de /api/sessoes). Em
      // /api/sessoes compara já sem os instantes de agora, senão o relógio esconde a diferença real.
      const norm = c.startsWith("/api/sessoes");
      const x = norm ? Buffer.from(semAgora(a.corpo, 0)) : a.corpo;
      const y = norm ? Buffer.from(semAgora(b.corpo, 1)) : b.corpo;
      let i = 0;
      while (i < x.length && i < y.length && x[i] === y[i]) i++;
      const ini = Math.max(0, i - 200);
      console.log(`DIFERENTE ${c} (1º byte diferente${norm ? " sem <agora>" : ""}: ${i}; tamanhos ${a.corpo.length} e ${b.corpo.length})`);
      console.log(`  rust: ${a.status} ${a.tipo} | ${x.subarray(ini, i + 200).toString("utf8")}`);
      console.log(`  node: ${b.status} ${b.tipo} | ${y.subarray(ini, i + 200).toString("utf8")}`);
    }
  }
  // --tempo: mede depois da comparacao (caches ja quentes) 5 pedidos em serie e 2 simultaneos do
  // 1o caminho, em cada servidor. So informa; nao reprova.
  if (tempo) {
    const c = caminhos[0];
    for (const [nome, porta] of [["rust", portaRust], ["node", portaNode]]) {
      const serie = [];
      for (let k = 0; k < 5; k++) {
        const t = performance.now();
        await pedir(porta, c);
        serie.push(Math.round(performance.now() - t));
      }
      const t = performance.now();
      await Promise.all([pedir(porta, c), pedir(porta, c)]);
      console.log(`  tempo ${nome} ${c}: serie ${serie.join(" ")} ms; 2 simultaneos ${Math.round(performance.now() - t)} ms`);
    }
  }
} finally {
  encerrar(rust);
  encerrar(node);
  for (const p of processosVivos) encerrar(p);
}
console.log(`${caminhos.length - falhas}/${caminhos.length} rotas iguais byte a byte`);
if (agendaEstado !== undefined) {
  const linhas = existsSync(logRepasse) ? readFileSync(logRepasse, "utf8").split("\n").filter((l) => l.includes("view=agenda")) : [];
  const pedidos = caminhos.filter((c) => c.includes("view=agenda")).length;
  const esperado = AGENDA_NO_RUST.includes(agendaEstado) ? 0 : pedidos;
  console.log(`repasse da agenda (${agendaEstado}): ${linhas.length} de ${pedidos} ao Node; esperado ${esperado}`);
  if (linhas.length !== esperado) {
    for (const l of linhas.slice(0, 3)) console.log(`  ${l}`);
    falhas++;
  }
}
process.exit(falhas ? 1 : 0);
