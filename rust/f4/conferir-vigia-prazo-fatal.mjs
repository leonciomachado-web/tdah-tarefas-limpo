// Projeto Rust, F4: confere `tarefas-jobs job vigia-prazo-fatal` contra o script TS.
//
// O TS não tem `runJob` e traz fixos o arquivo de estado, o Pushover e o script do
// Twilio, os três REAIS. A conferência roda uma cópia temporária do script em
// scripts/ com as três constantes trocadas (cada troca tem de acontecer uma vez).
// Do lado Rust os três entram por argumento do conferir-job. ntfy, Pushover e
// ligação são sempre falsos: um teste aqui nunca pode tocar o celular.
//
// Compara: saída, stderr, código, arquivo de estado byte a byte, banco intocado,
// ligações e o conjunto dos pedidos HTTP (o TS manda os dois canais em paralelo).
//
// Uso (raiz do worktree, Git Bash):
//   (cd rust/tarefas-jobs && cargo build)
//   node rust/f4/conferir-vigia-prazo-fatal.mjs [caminho/do/conferir-job.exe]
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
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "f4-fatal-"));

// ---------- ntfy e Pushover falsos ----------
let pedidos = [], cfg = {};
const srv = http.createServer((req, res) => {
  const partes = [];
  req.on("data", (d) => partes.push(d));
  req.on("end", () => {
    const corpo = Buffer.concat(partes).toString("utf8");
    const cab = [];
    for (let i = 0; i < req.rawHeaders.length; i += 2)
      if (req.rawHeaders[i].toLowerCase() !== "connection") cab.push(`${req.rawHeaders[i].toLowerCase()}: ${req.rawHeaders[i + 1]}`);
    pedidos.push(JSON.stringify({ metodo: req.method, caminho: req.url, cab: cab.sort(), corpo }));
    if (req.method === "GET") {
      res.statusCode = cfg.leitura ?? 200;
      return res.end(cfg.respostas ?? "");
    }
    if (req.url === "/pushover") res.statusCode = cfg.pushover ?? 200;
    else {
      const j = JSON.parse(corpo);
      res.statusCode = (j.priority === 5 ? cfg.alerta : j.priority === 3 ? cfg.confirmacao : cfg.sinal) ?? 200;
    }
    res.end("{}");
  });
});
await new Promise((r) => srv.listen(0, "127.0.0.1", r));
const HOST = `http://127.0.0.1:${srv.address().port}`;

// ---------- lado TS: cópia com as três constantes trocadas ----------
const ligacoes = path.join(tmp, "ligacoes.log");
const ligarPs1 = path.join(tmp, "ligar.ps1");
fs.writeFileSync(
  ligarPs1,
  `param([string]$Mensagem)\nAdd-Content -LiteralPath '${ligacoes}' -Value $Mensagem -Encoding utf8\nif ($env:LIGAR_FALHA) { [Console]::Error.Write('falhou de proposito'); exit 3 }\n`,
);
const estadoTs = path.join(tmp, "estado-ts", "estado.json");
const estadoRs = path.join(tmp, "estado-rs", "estado.json");
const copiaTs = path.join(raiz, `scripts/.conferencia-vigia-${process.pid}.ts`);
{
  let fonte = fs.readFileSync(path.join(raiz, "scripts/job-vigia-prazo-fatal.ts"), "utf8");
  const trocar = (de, para) => {
    if (fonte.split(de).length !== 2) throw new Error(`troca não aconteceu exatamente uma vez: ${de}`);
    fonte = fonte.replace(de, () => para);
  };
  trocar(`"E:/work/_sistema/rotinas/estado/vigia-prazo-fatal.json"`, JSON.stringify(estadoTs));
  trocar(`"E:\\\\work\\\\_sistema\\\\rotinas\\\\twilio-ligar.ps1"`, JSON.stringify(ligarPs1));
  trocar(`"https://api.pushover.net/1/messages.json"`, JSON.stringify(`${HOST}/pushover`));
  if (/_sistema|api\.pushover/.test(fonte.replace(/^\/\/.*$/gm, "").replaceAll(JSON.stringify(tmp).slice(1, -1), "")))
    throw new Error("sobrou caminho real na cópia do TS");
  fs.writeFileSync(copiaTs, fonte);
}
process.on("exit", () => fs.rmSync(copiaTs, { force: true }));

// ---------- utilidades ----------
const LIMPAR = /^(NTFY_|PUSHOVER_|VIGIA_|TWILIO_)|_PING$|^(DATABASE_URL|LIGAR_FALHA|TZ)$/i;
function ambiente(extra) {
  const env = { ...process.env, NODE_NO_WARNINGS: "1" };
  for (const k of Object.keys(env)) if (LIMPAR.test(k)) delete env[k];
  return Object.assign(env, extra);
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
function banco(nome, tarefas) {
  const destino = path.join(tmp, `${nome}.db`);
  fs.rmSync(destino, { force: true });
  let db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${destino.replace(/'/g, "''")}'`);
  db.close();
  db = new DatabaseSync(destino);
  const molde = db.prepare(`select * from "Task" limit 1`).get();
  db.exec(`update "Task" set "status" = 'done'`);
  const cols = Object.keys(molde);
  const inserir = db.prepare(`insert into "Task" (${cols.map((c) => `"${c}"`).join(",")}) values (${cols.map(() => "?").join(",")})`);
  tarefas.forEach((t, i) => {
    const linha = { ...molde, id: `t${i}`, status: "todo", description: "Relatório #fatal", deadline: "2026-12-10", deadlineTime: null, plannedFor: null, plannedTime: null, ...t };
    inserir.run(...cols.map((c) => linha[c]));
  });
  db.close();
  return destino;
}
function despejar(arquivo) {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const s = ["Task", "JobRun", "Suggestion"].map((t) => JSON.stringify(db.prepare(`select * from "${t}" order by id`).all())).join("\n");
  db.close();
  return s;
}
const ler = (a) => (fs.existsSync(a) ? fs.readFileSync(a, "utf8") : null);

// ---------- cenários ----------
// Prazo padrão: 10/12 23:59 de Brasília. Degraus: 16:59, 20:59, 22:29.
const em = (hhmm, dia = "10") => new Date(`2026-12-${dia}T${hhmm}:00-03:00`).getTime();
const iso = (hhmm) => new Date(em(hhmm)).toISOString();
const CH = "t0|2026-12-10T23:59";
const RESP = "tarefas-resp-TESTE0000000000000000";
const PUSH = { PUSHOVER_TOKEN: "pt", PUSHOVER_USER: "pu" };
const NTFY = { NTFY_URL: `${HOST}/ntfy`, ...PUSH, NTFY_TOPICO_VIVO: "tarefas-vivo-teste" };
const BOTAO = { ...NTFY, NTFY_TOPICO_RESPOSTA: RESP };
const UMA = [{}];
const jaComecou = { degraus: { [CH]: ["comecar"] }, ultimo: { [CH]: iso("17:00") }, inicio: { [CH]: iso("17:00") }, pausadoAte: {}, pausas: {} };
const confirmado = { degraus: { [CH]: ["comecar", "confirmar"] }, ultimo: { [CH]: iso("21:00") }, inicio: { [CH]: iso("17:00") }, pausadoAte: {}, pausas: {} };
const msg = (hhmm, texto = "ja-enviei") => JSON.stringify({ id: "m", event: "message", time: em(hhmm) / 1000, message: texto });
const RESPOSTA = [`{"event":"open","time":1}`, "lixo", "null", msg("17:30"), msg("17:40", "outra")].join("\n") + "\n";

// [nome, { tarefas, agora, estado, env, srv, simular, erroLivre }]
const C = [
  ["sem tarefa", { tarefas: [], agora: em("17:05") }],
  ["fatal concluída e tarefa sem marca", { tarefas: [{ status: "done" }, { description: "fatalidade" }, { description: null }], agora: em("17:05") }],
  ["10h: nada, sinal leva o prazo", { agora: em("10:00") }],
  ["comecar", { agora: em("17:05") }],
  ["comecar não repete", { agora: em("17:20"), estado: jaComecou }],
  ["confirmar", { agora: em("21:00"), estado: jaComecou }],
  ["PC volta às 22h40: só ultima", { agora: em("22:40") }],
  ["reenvio depois de 10 min", { agora: em("21:10"), estado: confirmado }],
  ["5 min: sem reenvio", { agora: em("21:05"), estado: confirmado }],
  ["no prazo: nada", { agora: em("23:59"), estado: confirmado }],
  ["vários prazos e degraus", { tarefas: [{}, {}, { deadlineTime: "20:00" }, { deadlineTime: "18:30" }, { deadline: "2026-12-11" }], agora: em("17:05") }],
  ["prazo ilegível", { tarefas: [{ deadline: "lixo" }, { deadlineTime: "99:99" }], agora: em("17:05") }],
  ["estado antigo plano", { agora: em("21:00"), estado: { [CH]: ["comecar"] } }],
  ["estado sem inicio, nada a disparar", { agora: em("17:20"), estado: { degraus: { [CH]: ["comecar"] }, ultimo: { [CH]: iso("17:00") } } }],
  ["estado quebrado derruba", { agora: em("17:05"), estado: "{quebrado", erroLivre: true }],
  ["estado de outra chave é mantido", { agora: em("17:05"), estado: { ...jaComecou, degraus: { velha: ["ultima"] }, pausas: { velha: 2 }, respostaDesde: 5, lixo: 1 } }],
  ["ntfy 500, Pushover entrega", { agora: em("17:05"), srv: { alerta: 500 } }],
  ["Pushover 500, ntfy entrega", { agora: em("17:05"), srv: { pushover: 500 } }],
  ["os dois falham", { agora: em("17:05"), srv: { alerta: 500, pushover: 500 } }],
  ["sem chaves do Pushover", { agora: em("17:05"), env: { NTFY_URL: `${HOST}/ntfy` } }],
  ["sem chaves e ntfy 500", { agora: em("17:05"), env: { NTFY_URL: `${HOST}/ntfy` }, srv: { alerta: 500 } }],
  ["sem NTFY_URL, com Pushover", { agora: em("17:05"), env: PUSH }],
  ["sem nenhum canal", { agora: em("17:05"), env: {} }],
  ["ntfy fora do ar", { agora: em("17:05"), env: { ...NTFY, NTFY_URL: "http://127.0.0.1:1/x" } }],
  ["NTFY_URL com barra e token", { agora: em("17:05"), env: { ...NTFY, NTFY_URL: `${HOST}/ntfy/`, NTFY_TOKEN: "tk_x" } }],
  ["tópico de prazo próprio", { agora: em("17:05"), env: { ...NTFY, NTFY_TOPICO_PRAZO: " tarefas-outro " } }],
  ["tópico de prazo inválido", { agora: em("17:05"), env: { ...NTFY, NTFY_TOPICO_PRAZO: "a/b" } }],
  ["sem tópico vivo", { agora: em("17:05"), env: { NTFY_URL: `${HOST}/ntfy`, ...PUSH } }],
  ["sinal 500", { agora: em("17:05"), srv: { sinal: 500 } }],
  ["botão no alerta", { agora: em("17:05"), env: BOTAO }],
  ["tópico de resposta curto: sem botão", { agora: em("17:05"), env: { ...NTFY, NTFY_TOPICO_RESPOSTA: "curto" } }],
  ["Já enviei pausa e pula o ntfy", { agora: em("21:00"), estado: jaComecou, env: BOTAO, srv: { respostas: RESPOSTA } }],
  ["pausado e Pushover falha: conta como enviado", { agora: em("21:00"), estado: jaComecou, env: BOTAO, srv: { respostas: RESPOSTA, pushover: 500 } }],
  ["terceira resposta ignorada", { agora: em("21:00"), estado: { ...jaComecou, pausas: { [CH]: 2 } }, env: BOTAO, srv: { respostas: RESPOSTA } }],
  ["confirmação falha: relê depois", { agora: em("21:00"), estado: { ...jaComecou, respostaDesde: 100 }, env: BOTAO, srv: { respostas: RESPOSTA, confirmacao: 500 } }],
  ["leitura 403", { agora: em("21:00"), estado: jaComecou, env: BOTAO, srv: { leitura: 403 } }],
  ["since depois do último lido", { agora: em("17:20"), estado: { ...jaComecou, respostaDesde: 2200 }, env: BOTAO }],
  ["resposta antiga não pausa", { agora: em("21:00"), estado: jaComecou, env: BOTAO, srv: { respostas: msg("16:00") } }],
  ["pausa ativa suprime o reenvio no ntfy", { agora: em("21:10"), estado: { ...confirmado, pausadoAte: { [CH]: iso("22:00") } } }],
  ["pausa vencida: ntfy volta", { agora: em("22:00"), estado: { ...confirmado, pausadoAte: { [CH]: iso("22:00") } } }],
  ["ligação no confirmar", { agora: em("21:00"), estado: jaComecou, env: { ...NTFY, VIGIA_LIGAR: "1" } }],
  ["ligação não sai no comecar", { agora: em("17:05"), env: { ...NTFY, VIGIA_LIGAR: "1" } }],
  ["ligação falha: não marca", { agora: em("21:00"), estado: jaComecou, env: { ...NTFY, VIGIA_LIGAR: "1", LIGAR_FALHA: "1" } }],
  ["simular", { agora: em("21:00"), estado: jaComecou, env: { ...BOTAO, VIGIA_LIGAR: "1" }, srv: { respostas: RESPOSTA }, simular: true }],
  ["simular sem estado", { agora: em("17:05"), simular: true }],
];

async function lado(qual, nome, c) {
  const db = banco(`${qual}`, c.tarefas ?? UMA);
  const antes = despejar(db);
  const estado = qual === "ts" ? estadoTs : estadoRs;
  fs.rmSync(path.dirname(estado), { recursive: true, force: true });
  if (c.estado !== undefined) {
    fs.mkdirSync(path.dirname(estado), { recursive: true });
    fs.writeFileSync(estado, typeof c.estado === "string" ? c.estado : JSON.stringify(c.estado));
  }
  fs.rmSync(ligacoes, { force: true });
  pedidos = [];
  cfg = c.srv ?? {};
  const env = ambiente({ ...(c.env ?? NTFY), DATABASE_URL: `file:${db.replace(/\\/g, "/")}` });
  const r =
    qual === "ts"
      ? await rodar(process.execPath, [tsx, copiaTs, `--agora=${new Date(c.agora).toISOString()}`, ...(c.simular ? ["--simular"] : [])], env)
      : await rodar(exe, ["vigia-prazo-fatal", String(c.agora), estadoRs, `${HOST}/pushover`, ligarPs1, ...(c.simular ? ["--simular"] : [])], env);
  if (despejar(db) !== antes) throw new Error(`${nome} (${qual}): o job escreveu no banco`);
  return {
    out: r.out,
    err: c.erroLivre ? (r.err ? "<erro>" : "") : r.err,
    code: r.code,
    estado: ler(estado),
    ligacoes: ler(ligacoes),
    pedidos: [...pedidos].sort().join("\n"),
  };
}

let falhas = 0, totalPedidos = 0, totalLigacoes = 0;
for (const [nome, c] of C) {
  const ts = await lado("ts", nome, c);
  const rs = await lado("rs", nome, c);
  totalPedidos += ts.pedidos ? ts.pedidos.split("\n").length : 0;
  totalLigacoes += ts.ligacoes ? 1 : 0;
  const diff = Object.keys(ts).filter((k) => ts[k] !== rs[k]);
  if (diff.length) {
    falhas++;
    console.log(`FALHA ${nome}`);
    for (const k of diff) console.log(`  ${k}\n    TS: ${JSON.stringify(ts[k])}\n    RS: ${JSON.stringify(rs[k])}`);
  } else if (process.env.VERBOSO) console.log(`ok ${nome} [${ts.code}] ${ts.out.split("\n").slice(1).join(" | ")}`);
}

// ---------- só Rust: travas ----------
let soRust = 0;
function exigir(cond, rotulo) {
  soRust++;
  if (!cond) { falhas++; console.log(`FALHA só Rust: ${rotulo}`); }
}
{
  const db = banco("trava", UMA);
  pedidos = [];
  cfg = {};
  const env = ambiente({ ...NTFY, DATABASE_URL: `file:${db.replace(/\\/g, "/")}` });
  let r = await rodar(exe, ["vigia-prazo-fatal", String(em("17:05"))], env);
  exigir(r.code === 1 && pedidos.length === 0 && r.err.includes("sem os caminhos"), "conferir-job sem os três caminhos se recusa");
  r = await rodar(exe, ["vigia-prazo-fatal", String(em("17:05")), estadoRs, `${HOST}/pushover`, ligarPs1], ambiente(NTFY));
  exigir(r.code === 1 && pedidos.length === 0 && r.err.includes("DATABASE_URL"), "sem DATABASE_URL: saída 1, nada enviado");
}

srv.close();
if (totalPedidos < 40 || totalLigacoes < 2) { falhas++; console.log(`FALHA: cobertura vazia (pedidos ${totalPedidos}, ligações ${totalLigacoes})`); }
console.log(`${C.length} cenários TS x Rust e ${soRust} só Rust; ${totalPedidos} pedidos do TS; ${falhas} falha(s)`);
process.exit(falhas ? 1 : 0);
