// Subfatia 2 de GET /api/sessoes: compara lib/transcripts.ts com rust/tarefas-transcripts.
//
// Dois processos longos recebem as mesmas operacoes pelo stdin (os caches vivem entre elas):
//   TS:   node tsx rust/f3/transcripts-lado-ts.ts
//   Rust: rust/tarefas-transcripts/target/debug/transcripts-stdin.exe (recompilado antes)
// Entre as operacoes este script mexe nos arquivos (cresce, meia linha, encolhe, mtime, apaga).
// Cada resposta e canonicalizada (JSON.parse + JSON.stringify) e comparada por igualdade.
//
// Fixture ficticia em rust/f3/transcripts-gerado/ (refeita a cada execucao, ignorada no git).
// Tambem roda sobre rust/f3/sessoes-gerado/projetos (base da subfatia 1), se existir.
// Privacidade: o relatorio mostra rotulo da operacao e caminho JSON da diferenca, nunca
// conteudo de linha de transcript.
//
// Uso (raiz do repositorio): node rust/f3/conferir-transcripts.mjs [--sem-build] [--verbose]
// Prova igualdade de resultado, nao velocidade.

import { spawn, spawnSync } from "node:child_process";
import { createInterface } from "node:readline";
import fs from "node:fs";
import path from "node:path";

const RAIZ_REPO = process.cwd();
const CRATE = path.join(RAIZ_REPO, "rust", "tarefas-transcripts");
const EXE = path.join(CRATE, "target", "debug", "transcripts-stdin.exe");
const GERADO = path.join(RAIZ_REPO, "rust", "f3", "transcripts-gerado");
const PROJ = path.join(GERADO, "projetos");
const BASE_SUBFATIA1 = path.join(RAIZ_REPO, "rust", "f3", "sessoes-gerado", "projetos");
const args = new Set(process.argv.slice(2));
const verbose = args.has("--verbose");

if (!args.has("--sem-build")) {
  const b = spawnSync("cargo", ["build"], {
    cwd: CRATE,
    stdio: "inherit",
    env: { ...process.env, RUSTUP_TOOLCHAIN: process.env.RUSTUP_TOOLCHAIN ?? "stable-x86_64-pc-windows-msvc" },
  });
  if (b.status !== 0) {
    console.error("cargo build falhou");
    process.exit(1);
  }
}

// ---------------------------------------------------------------- fixture

const HORA = 3_600_000;
const AGORA = Date.now();
const id = (n) => `${n.toString(16).padStart(8, "0")}-0000-4000-8000-00000000000${n % 10}`;
const S = Object.fromEntries([...Array(12)].map((_, i) => [`S${i + 1}`, id(0xabc00 + i + 1)]));

function linhaA(o) {
  const {
    sessao,
    msg,
    req,
    modelo = "modelo-x",
    ts = "2026-11-30T10:20:00.000Z",
    usage = { input_tokens: 10, output_tokens: 5 },
    lado,
    cwd,
  } = o;
  const message = { model: modelo, usage };
  if (msg !== undefined) message.id = msg;
  const l = { type: "assistant", sessionId: sessao, timestamp: ts, message };
  if (req !== undefined) l.requestId = req;
  if (lado !== undefined) l.isSidechain = lado;
  if (cwd !== undefined) l.cwd = cwd;
  return JSON.stringify(l);
}

function escrever(rel, conteudo, mtimeMs) {
  const p = path.join(PROJ, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, conteudo);
  if (mtimeMs !== undefined) fs.utimesSync(p, new Date(mtimeMs), new Date(mtimeMs));
  return p;
}

function montarFixture() {
  fs.rmSync(GERADO, { recursive: true, force: true });
  fs.mkdirSync(PROJ, { recursive: true });

  // Pastas que ordenam diferente conforme a regra (B-x, a-y, _z), cada uma com seu modelo.
  // S1: dedup no arquivo, requestId, sem chave, service tier, lacuna de cache, sidechain inline,
  // isSidechain como texto, subagente com a mesma chave do principal, subagente divergente.
  escrever(
    `B-x/${S.S1}.jsonl`,
    [
      JSON.stringify({ type: "summary", summary: "x" }),
      JSON.stringify({ type: "user", cwd: "E:\\exemplo\\proj-b", sessionId: S.S1 }),
      linhaA({ sessao: S.S1, msg: "m1", modelo: "modelo-b" }),
      linhaA({ sessao: S.S1, msg: "m1", modelo: "modelo-b", usage: { input_tokens: 999 } }),
      linhaA({ sessao: S.S1, req: "r1", modelo: "modelo-b", ts: "2026-11-30T11:59:59.999Z" }),
      linhaA({ sessao: S.S1, modelo: "modelo-b" }),
      linhaA({ sessao: S.S1, modelo: "modelo-b" }),
      linhaA({ sessao: S.S1, msg: "m2", modelo: "modelo-c", usage: { input_tokens: 1, service_tier: "priority" } }),
      // Haiku 5.5: faixa de preco decidida por pedido (100k no limite, acima com cache, sem quebra 5m/1h).
      linhaA({ sessao: S.S1, msg: "hk1", modelo: "claude-haiku-5-5", usage: { input_tokens: 100000, output_tokens: 7 } }),
      linhaA({ sessao: S.S1, msg: "hk2", modelo: "claude-haiku-5-5", usage: { input_tokens: 100001, output_tokens: 7 } }),
      linhaA({ sessao: S.S1, msg: "hk3", modelo: "claude-haiku-5-5-20261001", usage: { input_tokens: 90000, cache_creation_input_tokens: 20000 } }),
      linhaA({
        sessao: S.S1,
        msg: "m3",
        usage: { input_tokens: 2, cache_creation_input_tokens: 70, cache_creation: { ephemeral_5m_input_tokens: 0 } },
      }),
      linhaA({
        sessao: S.S1,
        msg: "m4",
        usage: { cache_creation_input_tokens: 8, cache_creation: { ephemeral_5m_input_tokens: 3, ephemeral_1h_input_tokens: 5 } },
      }),
      linhaA({ sessao: S.S1, msg: "m5", lado: true, usage: { output_tokens: 7 } }),
      linhaA({ sessao: S.S1, msg: "m6", lado: "true", usage: { output_tokens: 9 } }),
      linhaA({ sessao: S.S1, msg: "despacho", modelo: "modelo-b", usage: { input_tokens: 40 } }),
      "",
    ].join("\n")
  );
  escrever(
    `B-x/${S.S1}/subagents/agent-a.jsonl`,
    [
      linhaA({ sessao: S.S1, msg: "despacho", modelo: "modelo-b", lado: true, usage: { input_tokens: 40 }, cwd: "E:\\exemplo\\wt" }),
      linhaA({ sessao: S.S1, msg: "s1", modelo: "modelo-sub", lado: true, usage: { input_tokens: 4 } }),
      "",
    ].join("\n")
  );
  escrever(`B-x/${S.S1}/subagents/agent-b.jsonl`, linhaA({ sessao: S.S2, msg: "zz", lado: true }) + "\n");
  escrever(`B-x/${S.S1}/subagents/notas.txt`, "nao e jsonl\n");
  // A mesma sessao em outra pasta, com o nome em maiusculas (descoberta em minusculas) e a
  // caixa diferente no sessionId da linha do subagente (divergencia por caixa exata).
  escrever(`a-y/${S.S1.toUpperCase()}.jsonl`, linhaA({ sessao: S.S1, msg: "m1", modelo: "modelo-a" }) + "\n");
  escrever(`a-y/${S.S1}/subagents/agent-c.jsonl`, linhaA({ sessao: S.S1.toUpperCase(), msg: "c", lado: true }) + "\n");

  // S2: linhas-limite do parser e da decodificacao.
  const bom = "\ufeff";
  const fundo = "[".repeat(1000) + "]".repeat(1000);
  const partes = [
    bom,
    bom + linhaA({ sessao: S.S2, msg: "bom" }),
    `{"type":"assistant","sessionId":"${S.S2}","message":{"id":"sur","model":"modelo-\\ud800-x","usage":{"input_tokens":1}}}`,
    `{"type":"assistant","sessionId":"${S.S2}","fundo":${fundo},"message":{"id":"fundo","usage":{"input_tokens":2}}}`,
    `{"type":"assistant","message":{"id":"inf","usage":{"input_tokens":1e999,"output_tokens":-0}}}`,
    `{"type":"assistant","message":{"id":"dup","usage":{"input_tokens":1},"usage":{"input_tokens":2}}}`,
    `{"type":"assistant","message":{"id":"dup2","model":"primeiro","model":"segundo","usage":{"output_tokens":3}}}`,
    `[1,2,{"type":"assistant"}]`,
    `{"type":"assistant","message":{"id":"u0","usage":0}}`,
    `{"type":"assistant","message":{"id":"u1","usage":""}}`,
    `{"type":"assistant","message":{"id":"u2","usage":false}}`,
    `{"type":"assistant","message":{"id":"u3","usage":5}}`,
    `{"type":"assistant","message":{"id":"u4","usage":"x"}}`,
    `{"type":"assistant","message":{"id":"u5","usage":[]}}`,
    `{"type":"assistant","message":{"id":"u6","usage":null}}`,
    `{"type":"assistant","message":"texto"}`,
    `{"type":"assistant","message":null}`,
    `{"type":"assistant","requestId":"req-num","message":{"id":42,"usage":{"input_tokens":6}}}`,
    `{"type":"assistant","requestId":7,"message":{"usage":{"input_tokens":1}}}`,
    `{"type":"assistant","message":{"id":"","usage":{"input_tokens":1.5,"output_tokens":-2.25}}}`,
    `{"type":"assistant","message":{"id":"","usage":{"input_tokens":100}}}`,
    `{"type":"assistant","message":{"id":"tier","usage":{"service_tier":"standard","input_tokens":0.1}}}`,
    `{"type":"assistant","message":{"id":"tier2","usage":{"service_tier":5}}}`,
    `{"type":"assistant","message":{"id":"cc","usage":{"cache_creation_input_tokens":"9","cache_creation":"x"}}}`,
    `{"type":"assistant","message":{"id":"cc2","usage":{"cache_creation_input_tokens":0.5,"cache_creation":null}}}`,
    `{"type":"assistant","message":{"id":"ts1","usage":{"input_tokens":1}},"timestamp":5}`,
    `{"type":"Assistant","message":{"id":"tipo","usage":{"input_tokens":1}}}`,
    `{"type":"assistant","isSidechain":1,"message":{"id":"lado1","usage":{"input_tokens":1}}}`,
    "null",
    "42",
    '"texto"',
    "true",
    "{nao json",
    "   ",
    "\u00a0",
    "\u00a0{}",
    `{"type":"assistant","message":{"id":"crlf","usage":{"input_tokens":3}}}\r`,
    "\u2028",
  ];
  const bytes = [Buffer.from(partes.join("\n") + "\n", "utf8")];
  // UTF-8 invalido dentro da string do modelo: sobrelongo, surrogate codificado, continuacao
  // solta, sequencia cortada no meio e byte fora do UTF-8.
  for (const [rot, ruim] of [
    ["inv1", [0xc0, 0xaf]],
    ["inv2", [0xed, 0xa0, 0x80]],
    ["inv3", [0x80, 0xbf]],
    ["inv4", [0xe2, 0x82]],
    ["inv5", [0xf4, 0x90, 0x80, 0x80, 0xff]],
    ["inv6", [0xf0, 0x9f, 0x98]],
  ]) {
    bytes.push(Buffer.from(`{"type":"assistant","message":{"id":"${rot}","model":"m-`, "utf8"));
    bytes.push(Buffer.from(ruim));
    bytes.push(Buffer.from(`-z","usage":{"input_tokens":1}}}\n`, "utf8"));
  }
  bytes.push(Buffer.from(linhaA({ sessao: S.S2, msg: "sem-quebra-no-fim" }), "utf8"));
  escrever(`a-y/${S.S2}.jsonl`, Buffer.concat(bytes));

  // S3: carimbos de tempo (sem offset depende da zona local, igual nos dois lados).
  const carimbos = [
    "2026-11-30T10:20:00.000Z",
    "2026-11-30T10:20:00+03:00",
    "2026-11-30T23:59:59.999-03:00",
    "2026-11-30T10:20:00",
    "2026-11-30",
    "Mon Nov 30 2026 10:20:00 GMT-0300",
    "30 Nov 2026 10:20",
    "lixo",
    "",
    "+275760-09-13T00:00:00.000Z",
    "-000001-06-15T12:30:00Z",
    "0000-01-01T00:59:00Z",
    "2026-02-29T00:00:00Z",
    "2026-11-30T24:00:00Z",
  ];
  escrever(
    `_z/${S.S3}.jsonl`,
    carimbos.map((ts, i) => linhaA({ sessao: S.S3, msg: `t${i}`, modelo: "modelo-z", ts, usage: { input_tokens: i + 1 } })).join("\n") + "\n"
  );

  // S4: alvo dos cenarios de cache (mexido durante a execucao).
  escrever(`_z/${S.S4}.jsonl`, linhaA({ sessao: S.S4, msg: "c1", modelo: "modelo-z" }) + "\n");

  // listarSessoesRecentes: corte de 8 dias por arquivo, empate de mtime (ordem do disco),
  // subagente velho com principal novo e o contrario, .jsonl que nao e sessao, pasta com
  // nome de .jsonl, arquivo solto na raiz.
  const t0 = Math.floor(AGORA / HORA) * HORA;
  escrever(`B-x/${S.S5}.jsonl`, linhaA({ sessao: S.S5, msg: "a" }) + "\n", t0 - 2 * HORA);
  escrever(`a-y/${S.S6}.jsonl`, linhaA({ sessao: S.S6, msg: "a" }) + "\n", t0 - 2 * HORA);
  escrever(`_z/${S.S7}.jsonl`, linhaA({ sessao: S.S7, msg: "a" }) + "\n", t0 - 10 * 24 * HORA);
  escrever(`_z/${S.S7}/subagents/agent-n.jsonl`, linhaA({ sessao: S.S7, msg: "b", lado: true }) + "\n", t0 - HORA);
  escrever(`B-x/${S.S8}.jsonl`, linhaA({ sessao: S.S8, msg: "a" }) + "\n", t0 - 3 * HORA);
  escrever(`B-x/${S.S8}/subagents/agent-v.jsonl`, linhaA({ sessao: S.S8, msg: "b", lado: true }) + "\n", t0 - 9 * 24 * HORA);
  escrever(`B-x/notas.jsonl`, "{}\n");
  escrever(`B-x/${S.S9}-extra.jsonl`, "{}\n");
  fs.mkdirSync(path.join(PROJ, "a-y", "pasta.jsonl"), { recursive: true });
  fs.writeFileSync(path.join(PROJ, "solto.jsonl"), "{}\n");
  // Sessao so com subagentes (sem principal) e pasta de sessao sem subagents/.
  escrever(`a-y/${S.S10}/subagents/agent-s.jsonl`, linhaA({ sessao: S.S10, msg: "a", lado: true }) + "\n");
  fs.mkdirSync(path.join(PROJ, "_z", S.S11), { recursive: true });
}

// ---------------------------------------------------------------- processos

function processo(cmd, argv, env = process.env) {
  const p = spawn(cmd, argv, { cwd: RAIZ_REPO, stdio: ["pipe", "pipe", "inherit"], env });
  const fila = [];
  createInterface({ input: p.stdout }).on("line", (l) => {
    const r = fila.shift();
    if (r) r(l);
  });
  let saiu = null;
  p.on("exit", (c) => {
    saiu = `__saiu ${c}`;
    while (fila.length) fila.shift()(saiu);
  });
  return {
    pedir: (op) =>
      new Promise((res) => {
        if (saiu !== null) return res(saiu); // processo morto: responde ja, sem travar
        fila.push(res);
        p.stdin.write(JSON.stringify(op) + "\n");
      }),
    fim: () => p.stdin.end(),
  };
}

const canon = (t) => {
  try {
    return JSON.stringify(JSON.parse(t));
  } catch {
    return `__invalido ${t.slice(0, 40)}`;
  }
};

function primeiraDiferenca(a, b, cam = "$") {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (typeof a !== "object" || typeof b !== "object" || a === null || b === null) return cam;
  if (Array.isArray(a) !== Array.isArray(b)) return cam;
  if (Array.isArray(a) && a.length !== b.length) return `${cam} (length ${a.length} x ${b.length})`;
  const chaves = Array.isArray(a) ? a.map((_, i) => i) : [...new Set([...Object.keys(a), ...Object.keys(b)])];
  if (!Array.isArray(a) && JSON.stringify(Object.keys(a)) !== JSON.stringify(Object.keys(b))) return `${cam} (chaves)`;
  for (const k of chaves) {
    const d = primeiraDiferenca(a[k], b[k], `${cam}.${k}`);
    if (d) return d;
  }
  return cam;
}

// ---------------------------------------------------------------- execucao

montarFixture();
// Lado TS travado (subfatia 3): Prisma num arquivo que nao existe e pastas da fixture.
const BANCO_FALSO = path.join(GERADO, "nao-existe.db");
// Mesmo ambiente nos dois lados (subfatia 5: a raiz dos workspaces e constante de modulo no TS).
const ENV = {
  ...process.env,
  DATABASE_URL: `file:${BANCO_FALSO}`,
  TAREFAS_CLAUDE_PROJECTS_DIR: PROJ,
  TAREFAS_SIDECAR_APROVACAO_DIR: path.join(GERADO, "aprovacao"),
  TAREFAS_WORKSPACE_ROOT: "E:/Exemplo\\Raiz/",
};
const ts = processo(
  process.execPath,
  [path.join("node_modules", "tsx", "dist", "cli.mjs"), path.join("rust", "f3", "transcripts-lado-ts.ts")],
  ENV
);
const rs = processo(EXE, [], ENV);

let iguais = 0;
const difs = [];
async function op(rotulo, o) {
  const [a, b] = await Promise.all([ts.pedir(o), rs.pedir(o)]);
  const ca = canon(a);
  const cb = canon(b);
  if (ca === cb) {
    iguais++;
    if (verbose) console.log(`igual  ${rotulo}`);
  } else {
    let onde = "?";
    try {
      onde = primeiraDiferenca(JSON.parse(ca), JSON.parse(cb));
    } catch {
      /* resposta invalida */
    }
    difs.push(`${rotulo}: ${onde}`);
    console.log(`DIFERENTE  ${rotulo}: ${onde}`);
  }
  return ca;
}

const R = PROJ;
const ler = (rot, sessao, raiz = R) => op(`lerSessao ${rot}`, { op: "lerSessao", sessionId: sessao, raiz });
const listar = (rot, dias, raiz = R, agoraMs = AGORA) => op(`listar ${rot}`, { op: "listar", dias, raiz, agoraMs });
const limpar = (qual) => op(`limpar ${qual}`, { op: "limpar", qual });
const p4 = path.join(PROJ, "_z", `${S.S4}.jsonl`);

// Tabela de datas (bucketHoraUTC direto).
const tabelaDatas = [
  "2026-11-30T10:20:00.000Z", "2026-11-30T10:20:00Z", "2026-11-30T10:20Z", "2026-11-30T10:20:00+03:00",
  "2026-11-30T10:20:00-0300", "2026-11-30T10:20:00.123456789Z", "2026-11-30T10:20:00", "2026-11-30T10:20",
  "2026-11-30", "2026-11", "2026", "+002026-11-30T10:20:00Z", "-000001-01-01T00:00:00Z", "-000000-01-01T00:00:00Z",
  "+275760-09-13T00:00:00.000Z", "+275760-09-13T00:00:00.001Z", "-271821-04-20T00:00:00.000Z", "-271821-04-19T23:59:59.999Z",
  "0000-01-01T00:00:00Z", "9999-12-31T23:59:59.999Z", "10000-01-01T00:00:00Z", "2026-02-29T00:00:00Z",
  "2026-11-31T00:00:00Z", "2026-11-30T24:00:00Z", "2026-11-30T24:00:01Z", "2026-11-30T25:00:00Z",
  "Mon Nov 30 2026 10:20:00 GMT-0300 (Horario Padrao de Brasilia)", "Nov 30 2026", "30 Nov 2026 10:20 PM",
  "11/30/2026", "11/30/2026 10:20:00 UTC", "2026/11/30 10:20", "Mon, 30 Nov 2026 13:20:00 GMT", "30 November 2026",
  "2026-10-18T00:30:00", "2026-02-21T23:30:00", "2026-03-08T02:30:00", "1970-01-01T00:00:00Z", "1969-12-31T23:59:59.999Z",
  "lixo", "", " ", " 2026-11-30T10:20:00Z", "2026-11-30T10:20:00Z ", "2026-11-30t10:20:00z", "2026-11-30 10:20:00Z",
  "12", "99", "0", "-1", "T10:20", "2026-11-30T10:20:00.Z", "\ufeff2026-11-30T10:20:00Z", "2026-11-30T10:20:00\u00a0",
];

for (const t of tabelaDatas) await op(`bucket ${JSON.stringify(t)}`, { op: "bucket", ts: t });

// Leituras da fixture (1a passada lê tudo; 2a sai do cache).
for (const [n, s] of Object.entries(S)) await ler(n, s);
await ler("S1 maiusculas", S.S1.toUpperCase());
await ler("id invalido", "../../etc/passwd");
await ler("id curto", "abc");
for (const [n, s] of Object.entries(S)) await ler(`${n} (cache)`, s);

// Cenarios de cache em S4.
const mtime = (p) => fs.statSync(p).mtimeMs;
fs.appendFileSync(p4, linhaA({ sessao: S.S4, msg: "c2", modelo: "modelo-w" }) + "\n");
await ler("S4 cresceu", S.S4);
const meia = Buffer.from(linhaA({ sessao: S.S4, msg: "c3", modelo: "modelo-ção" }) + "\n", "utf8");
const corte = meia.indexOf(Buffer.from("ç", "utf8")) + 1; // dentro do caractere de 2 bytes
fs.appendFileSync(p4, meia.subarray(0, corte));
await ler("S4 meia linha (corte no meio do multibyte)", S.S4);
fs.appendFileSync(p4, meia.subarray(corte));
await ler("S4 linha completada", S.S4);
await ler("S4 sem mudanca", S.S4);
fs.writeFileSync(p4, linhaA({ sessao: S.S4, msg: "e1" }) + "\n");
await ler("S4 encolheu", S.S4);
{
  const tam = fs.statSync(p4).size;
  const antes = mtime(p4);
  fs.writeFileSync(p4, linhaA({ sessao: S.S4, msg: "e2" }) + "\n");
  if (fs.statSync(p4).size !== tam) throw new Error("cenario mesmo tamanho: tamanhos diferentes");
  fs.utimesSync(p4, new Date(antes + 5000), new Date(antes + 5000));
}
await ler("S4 mesmo tamanho, mtime novo", S.S4);
{
  const antes = mtime(p4);
  fs.appendFileSync(p4, linhaA({ sessao: S.S4, msg: "e3" }) + "\n");
  fs.utimesSync(p4, new Date(antes - 60_000), new Date(antes - 60_000));
}
await ler("S4 maior com mtime mais velho", S.S4);
fs.appendFileSync(p4, linhaA({ sessao: S.S4, msg: "e3" }) + "\n" + linhaA({ sessao: S.S4, msg: "e4" }) + "\n");
await ler("S4 cresceu com chave ja vista", S.S4);
// Cresceu com o mtime IGUAL ao do cache: o TS aceita (>=) e le so a cauda. O mtime fica num
// ms inteiro (o Date nao guarda fracao de ms) antes da leitura que enche o cache.
const mtimeFixo = Math.floor(AGORA / HORA) * HORA - 7 * 60_000;
fs.utimesSync(p4, new Date(mtimeFixo), new Date(mtimeFixo));
await ler("S4 mtime fixado", S.S4);
fs.appendFileSync(p4, linhaA({ sessao: S.S4, msg: "e5" }) + "\n");
fs.utimesSync(p4, new Date(mtimeFixo), new Date(mtimeFixo));
if (mtime(p4) !== mtimeFixo) throw new Error("cenario mtime igual: mtime nao voltou");
await ler("S4 cresceu com o mesmo mtime", S.S4);
await limpar("conteudo");
await ler("S4 depois de limpar o conteudo", S.S4);
fs.rmSync(p4);
await ler("S4 apagado (descoberta em cache)", S.S4);
await limpar("descoberta");
await ler("S4 apagado (descoberta limpa)", S.S4);

// Arquivo novo de subagente para S1, visto so depois de limpar a descoberta.
escrever(`B-x/${S.S1}/subagents/agent-novo.jsonl`, linhaA({ sessao: S.S1, msg: "novo", lado: true, usage: { input_tokens: 11 } }) + "\n");
await ler("S1 subagente novo (descoberta em cache)", S.S1);
await limpar("descoberta");
await ler("S1 subagente novo (descoberta limpa)", S.S1);

// listarSessoesRecentes.
await listar("8 dias", 8);
await listar("8 dias (varredura em cache)", 8);
await listar("1 dia (mesma varredura)", 1);
await listar("0,5 dia", 0.5);
await listar("30 dias", 30);
await listar("dias negativos", -1);
await listar("agoraMs fracionario", 8, R, AGORA + 0.5);
escrever(`_z/${S.S12}.jsonl`, linhaA({ sessao: S.S12, msg: "a" }) + "\n");
await listar("arquivo novo com a varredura em cache", 8);
{
  const p5 = path.join(PROJ, "B-x", `${S.S5}.jsonl`);
  const novo = Math.floor(AGORA / HORA) * HORA - HORA;
  fs.utimesSync(p5, new Date(novo), new Date(novo));
}
await listar("mtime renovado com a varredura em cache", 8);
fs.rmSync(path.join(PROJ, "a-y", `${S.S6}.jsonl`));
await listar("arquivo apagado com a varredura em cache", 8);
await limpar("descoberta");
await listar("depois de limpar a varredura", 8);
await listar("raiz inexistente", 8, path.join(GERADO, "nao-existe"));
await listar("raiz que e arquivo", 8, path.join(PROJ, "solto.jsonl"));
await ler("raiz inexistente", S.S1, path.join(GERADO, "nao-existe"));

// TTLs contra o TS: `avancar` desloca o Date.now do TS e o relogio do Rust pelo mesmo valor.
// Cada lado carimba o cache com o proprio relogio, alguns ms de diferenca: margem de 500 ms em
// volta de cada limite. O caso exato (> contra >=) fica com os testes unitarios do crate.
const avancar = (ms) => op(`avancar ${ms}`, { op: "avancar", ms });
const T = { S13: id(0xabc00 + 13), S14: id(0xabc00 + 14), S15: id(0xabc00 + 15) };
await limpar("descoberta");
await ler("TTL indice novo", S.S1);
escrever(`a-y/${T.S13}.jsonl`, linhaA({ sessao: T.S13, msg: "t1" }) + "\n");
await avancar(4500);
await ler("TTL miss a 4,5 s (sem refresco)", T.S13);
await avancar(1000);
await ler("TTL miss a 5,5 s (refresco acha)", T.S13);
escrever(`a-y/${T.S13}/subagents/agent-t.jsonl`, linhaA({ sessao: T.S13, msg: "t2", lado: true, usage: { input_tokens: 7 } }) + "\n");
await avancar(29000);
await ler("TTL hit a 29 s do refresco (indice velho)", T.S13);
await avancar(1500);
await ler("TTL hit a 30,5 s (indice refeito)", T.S13);
// Refresco que nao acha nada tambem renova o carimbo.
await avancar(5500);
await ler("TTL miss a 5,5 s (refresco nao acha)", T.S14);
escrever(`B-x/${T.S14}.jsonl`, linhaA({ sessao: T.S14, msg: "t3" }) + "\n");
await avancar(4500);
await ler("TTL miss a 4,5 s do refresco vazio", T.S14);
await avancar(1000);
await ler("TTL miss a 5,5 s do refresco vazio", T.S14);
// Varredura: 30 s pelo relogio, independente do agoraMs passado.
await limpar("descoberta");
await listar("TTL varredura nova", 8);
escrever(`_z/${T.S15}.jsonl`, linhaA({ sessao: T.S15, msg: "t4" }) + "\n");
await avancar(29500);
await listar("TTL varredura a 29,5 s (arquivo novo fora)", 8);
await avancar(1000);
await listar("TTL varredura a 30,5 s (refeita)", 8);

// ---------------------------------------------------------------- subfatia 3: consumo

// custoUsd direto. Nomes do Object.prototype tirados do proprio V8 (o Rust tem a lista fixa).
const usoA = { input: 123457, output: 98765, cacheRead: 7654321, cacheWrite5m: 33333, cacheWrite1h: 4447 };
const usoZ = { input: 0, output: 0, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0 };
const modelosCusto = [
  "claude-sonnet-5-6", "claude-opus-5-6", "claude-fable-5-2", "claude-haiku-5-5", "claude-haiku-5-5 (>100k)",
  "claude-sonnet-5", "claude-sonnet-5-5", "claude-opus-5", "claude-opus-5-5", "claude-opus-4-6", "claude-opus-4-7",
  "claude-opus-4-8", "claude-haiku-4-5", "claude-fable-5", "claude-fable-5-1", "claude-haiku-4-5-20251001",
  "claude-fable-5-1-20260101", "claude-opus-5-5-2026010", "claude-opus-5-5-202601011", "claude-opus-5-5_20260101",
  "claude-opus-5-5-2026010١", "Claude-Opus-5-5", "claude-opus-5.5", "modelo-x", "", "<synthetic>", "desconhecido",
  "claude-opus-5-5-20260101-20260101", "\ud800", "-20260101",
];
for (const n of Object.getOwnPropertyNames(Object.prototype)) modelosCusto.push(n, `${n}-20260101`);
for (const m of modelosCusto) {
  await op(`custo ${JSON.stringify(m)}`, { op: "custo", uso: usoA, modelo: m });
  await op(`custo zerado ${JSON.stringify(m)}`, { op: "custo", uso: usoZ, modelo: m });
}
await op("custo fracionario", { op: "custo", uso: { input: 0.1, output: 0.2, cacheRead: 0.3, cacheWrite5m: 1e-7, cacheWrite1h: 3 }, modelo: "claude-opus-5-5" });
await op("custo enorme", { op: "custo", uso: { input: 1e308, output: 1e308, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0 }, modelo: "claude-sonnet-5" });
await op("custo negativo", { op: "custo", uso: { input: -5, output: 3, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0 }, modelo: "claude-haiku-4-5" });

// Fixture de consumo, raiz propria. Datas fixas: o resultado nao depende da hora da rodada.
const CONS = path.join(GERADO, "consumo");
const AG0 = Date.parse("2026-11-28T14:20:00.000Z"); // 11:20 em Brasilia
const FIM = Math.floor(AG0 / HORA) * HORA;
const iso = (ms) => new Date(ms).toISOString();
const C = Object.fromEntries([...Array(8)].map((_, i) => [`C${i + 1}`, id(0xc0700 + i + 1)]));
const u = (i, o, cr = 0, c5 = 0, c1 = 0, tier) => {
  const x = { input_tokens: i, output_tokens: o, cache_read_input_tokens: cr, cache_creation: { ephemeral_5m_input_tokens: c5, ephemeral_1h_input_tokens: c1 } };
  if (tier !== undefined) x.service_tier = tier;
  return x;
};
// Tres raizes: `consumo` (custo numerico nas janelas), `consumo-tier` (C1 + tier nao padrao) e
// `consumo-fora` (C1 + modelo fora da tabela). Juntas, o null esconderia a soma em ponto flutuante.
const CONS_TIER = path.join(GERADO, "consumo-tier");
const CONS_FORA = path.join(GERADO, "consumo-fora");
// `consumo-tier5h`: C1 + tier dentro do 5 h (e por isso tambem do 7 dias). Em `consumo-tier` o
// tier fica so no 7 dias: o 5 h tem de sair numerico, prova de que o tier e por janela.
const CONS_TIER5 = path.join(GERADO, "consumo-tier5h");
const RAIZES_C = [CONS, CONS_TIER, CONS_TIER5, CONS_FORA];
function escreverC(rel, linhas, raiz = CONS) {
  const p = path.join(raiz, rel);
  fs.mkdirSync(path.dirname(p), { recursive: true });
  fs.writeFileSync(p, linhas.join("\n") + "\n");
  fs.utimesSync(p, new Date(AG0 - HORA), new Date(AG0 - HORA));
}
let nMsg = 0;
const L = (sessao, ts, modelo, usage) => linhaA({ sessao, msg: `m${++nMsg}`, ts, modelo, usage });
// C1: varios modelos e baldes em volta das pontas do 5 h e do 7 dias.
const horasC1 = [-6, -5, -4, -1, 0, 1].map((h) => iso(FIM + h * HORA));
const bordas7d = ["2026-11-21T03:00:00.000Z", "2026-11-21T02:00:00.000Z", "2026-11-29T02:00:00.000Z", "2026-11-29T03:00:00.000Z", "2026-11-20T15:00:00.000Z"];
const modelosC1 = ["claude-opus-5-5", "claude-fable-5-1", "claude-sonnet-5", "claude-haiku-4-5-20251001", "claude-opus-4-7"];
const linhasC1 = [];
[...horasC1, ...bordas7d].forEach((t, i) => {
  linhasC1.push(L(C.C1, t, modelosC1[i % 5], u(1000 + 37 * i, 333 + i, 77777 + 1001 * i, 1234 + i, 99 * i)));
  linhasC1.push(L(C.C1, t, modelosC1[(i + 2) % 5], u(7 + i, 13)));
});
linhasC1.push(L(C.C1, horasC1[3], "<synthetic>", u(0, 0)));
for (const r of RAIZES_C) escreverC(`p1/${C.C1}.jsonl`, linhasC1, r);
// C2: tier nao padrao num balde dentro do 7 dias e fora do 5 h.
escreverC(`p1/${C.C2}.jsonl`, [
  L(C.C2, "2026-11-25T12:00:00.000Z", "claude-sonnet-5", u(500, 50, 0, 0, 0, "priority")),
], CONS_TIER);
escreverC(`p1/${C.C2}.jsonl`, [L(C.C2, horasC1[4], "claude-sonnet-5", u(5, 5, 0, 0, 0, "priority"))], CONS_TIER5);
// C3: nomes do prototipo e modelo da tabela, em baldes velhos (fora das duas janelas).
escreverC(`p2/${C.C3}.jsonl`, [
  L(C.C3, "2020-01-01T00:00:00.000Z", "constructor", u(10, 1)),
  L(C.C3, "2020-01-01T00:00:00.000Z", "toString-20260101", u(10, 1)),
  L(C.C3, "2020-01-01T00:00:00.000Z", "claude-opus-5-5", u(10, 1)),
]);
// C4: baldes absurdos. -002025-11-25 vira "2026-11-25" no Intl (ano sem era) e entra no 7 dias.
escreverC(`p2/${C.C4}.jsonl`, [
  L(C.C4, "-002025-11-25T12:00:00.000Z", "claude-haiku-4-5", u(4, 4)),
  L(C.C4, "+275760-09-12T12:00:00.000Z", "claude-haiku-4-5", u(4, 4)),
  L(C.C4, "0000-06-01T12:00:00.000Z", "claude-haiku-4-5", u(4, 4)),
  L(C.C4, "1500-03-01T12:00:00.000Z", "claude-haiku-4-5", u(4, 4)),
  L(C.C4, "1913-12-31T03:00:00.000Z", "claude-haiku-4-5", u(4, 4)),
]);
// C5: so linha sem usage (modelos vazio): custo null, nao 0.
escreverC(`p2/${C.C5}.jsonl`, [JSON.stringify({ type: "user", sessionId: C.C5, timestamp: horasC1[4] })]);
// C6: so modelo fora da tabela, dentro do 5 h.
escreverC(`p1/${C.C6}.jsonl`, [L(C.C6, horasC1[4], "modelo-x", u(9, 9))], CONS_FORA);
// C7: modelo do prototipo zerado dentro do 5 h (pulado na janela; na sessao vira NaN).
escreverC(`p1/${C.C7}.jsonl`, [L(C.C7, horasC1[2], "valueOf", u(0, 0)), L(C.C7, horasC1[2], "claude-opus-5", u(3, 3))]);

for (const [n, s] of Object.entries(C)) {
  for (const r of RAIZES_C) {
    await op(`consumoSessao ${n} ${path.basename(r)}`, { op: "consumoSessao", sessionId: s, raiz: r });
  }
}
await op("consumoSessao id invalido", { op: "consumoSessao", sessionId: "x", raiz: CONS });

const janelas = (rot, agoraMs, raiz = CONS) => op(`janelas ${rot}`, { op: "janelas", agoraMs, raiz });
const agoras = [
  ["AG0", AG0], ["hora cheia", FIM], ["hora :59:59.999", FIM + HORA - 1], ["fracionario", AG0 + 0.7],
  ["23:59:59.999 local", Date.parse("2026-11-28T02:59:59.999Z")], ["00:00 local", Date.parse("2026-11-28T03:00:00.000Z")],
  ["um dia depois", AG0 + 24 * HORA], ["seis dias antes", AG0 - 6 * 24 * HORA], ["1985 horario de verao", Date.parse("1985-11-02T02:30:00Z")],
  // Ano com menos de 4 digitos e ano negativo: o rotulo mostra o ano do Intl (sem zeros, sem era).
  ["ano 500", Date.UTC(500, 5, 15, 12)], ["ano -50", Date.UTC(-50, 5, 15, 12)], ["ano 0", Date.parse("0000-01-03T12:00:00.000Z")],
  // Escopo de 8 dias do listar: o arquivo (mtime AG0 - 1 h) fica com 7 d 13 h de idade.
  ["7 dias e meio depois", AG0 + 7 * 24 * HORA + 12 * HORA],
];
await op("metas nulas", { op: "metas" });
for (const [rot, ag] of agoras) {
  await limpar("descoberta");
  await janelas(rot, ag);
}
await op("metas preenchidas", { op: "metas", meta5hUsd: 12.5, meta7dUsd: 5, metaTokens5h: 2000000 });
await limpar("descoberta");
await janelas("AG0 com metas", AG0);
await janelas("AG0 com metas (cache)", AG0);
for (const r of [CONS_TIER, CONS_TIER5, CONS_FORA]) {
  for (const [rot, ag] of agoras.slice(0, 3)) {
    await limpar("descoberta");
    await janelas(`${path.basename(r)} ${rot}`, ag, r);
  }
}
// Virada do ano 999 para 1000: o 7 dias compara TEXTO e "999-12-31" > "1000-01-01". O balde
// (22:53 local de 31/12/999) cai no 5 h e fica fora do 7 dias: o tier marca so o 5 h. O listar
// so tem piso de mtime, entao o arquivo com mtime de 2026 entra.
const CONS_1000 = path.join(GERADO, "consumo-ano1000");
escreverC(`p1/${C.C2}.jsonl`, [L(C.C2, "1000-01-01T02:00:00.000Z", "claude-sonnet-5", u(5, 5, 0, 0, 0, "priority"))], CONS_1000);
await limpar("descoberta");
await janelas("virada 999-1000 com tier", Date.parse("1000-01-01T04:00:00.000Z"), CONS_1000);
await limpar("descoberta");
await janelas("raiz inexistente", AG0, path.join(GERADO, "nao-existe"));
await janelas("agora invalido", "x");

// ---------------------------------------------------------------- subfatia 4: classificacao
// Tabelas geradas em combinacao. Instantes em ms; "NaN" (texto) vira Date invalido nos dois lados.
// `contagem` guarda a resposta do TS por caso, para provar que cada ramo foi visitado.
const contagem = new Map();
const contar = (chave) => contagem.set(chave, (contagem.get(chave) ?? 0) + 1);
const B = Date.parse("2026-11-28T10:00:00.000Z");
const AGC = Date.parse("2026-11-28T14:20:00.000Z");
const LIM = 30 * 60 * 1000;
for (const spawnPid of [null, 1234]) {
  for (const bootAt of [null, B, B - 60000, B - 60001, B - 60000.5, B - 60001.5, B + 5000, "NaN"]) {
    for (const bootAtual of [null, B, "NaN"]) {
      for (const identidade of [null, "erro", "negada", "confirmada"]) {
        for (const mtime of [null, AGC - LIM, AGC - LIM - 1, AGC - LIM - 0.5, AGC + 1000, "NaN"]) {
          const sessao = { encerradaEm: null, spawnPid, bootAt, bootAtual, identidade };
          contar(await op(`classificar ${JSON.stringify([spawnPid, bootAt, bootAtual, identidade, mtime])}`, { op: "classificar", sessao, mtime, agoraMs: AGC }));
        }
      }
    }
  }
}
for (const encerradaEm of [0, "NaN", AGC]) {
  for (const identidade of [null, "confirmada"]) {
    const sessao = { encerradaEm, spawnPid: 1, bootAt: B, bootAtual: B, identidade };
    contar(await op(`classificar encerrada ${encerradaEm} ${identidade}`, { op: "classificar", sessao, mtime: AGC, agoraMs: AGC }));
  }
}
// TimeClip dos Dates: trunca para o zero. Com instante inteiro do outro lado, truncar ou nao da
// no mesmo; so aparece com bootAtual fracionario ou instante negativo fracionario.
for (const [bootAt, bootAtual] of [[B - 60000, B + 0.5], [B - 60000, B + 0.9], [-60000, 0.5], [-60000.5, 0], [-0.5, 60000]]) {
  const sessao = { encerradaEm: null, spawnPid: 1, bootAt, bootAtual, identidade: "confirmada" };
  contar(await op(`classificar boot fracionario ${bootAt} ${bootAtual}`, { op: "classificar", sessao, mtime: null, agoraMs: AGC }));
}
// agora fracionario (o new Date trunca) e invalido.
for (const agoraMs of [AGC + 0.9, AGC - 0.9, "NaN", 8.64e15 + 1]) {
  for (const mtime of [AGC - LIM, AGC - LIM - 1, AGC - LIM + 1, null]) {
    const sessao = { encerradaEm: null, spawnPid: 1, bootAt: B, bootAtual: B, identidade: "confirmada" };
    contar(await op(`classificar agora ${agoraMs} ${mtime}`, { op: "classificar", sessao, mtime, agoraMs }));
  }
}

const S0 = Date.parse("2026-11-28T14:20:00.000Z");
const processos = [
  undefined,
  {},
  { Name: "powershell.exe" },
  { Name: "PowerShell.exe", CreationDate: "2026-11-28T14:20:00.000Z" },
  { Name: 5, CreationDate: "2026-11-28T14:20:00.000Z" },
  { Name: "powershell.exe", CreationDate: 5 },
  { Name: "powershell.exe", CreationDate: null },
  ...[
    "2026-11-28T14:20:00.0000000Z", "2026-11-28T14:20:00.1234567Z", "2026-11-28T14:22:00.000Z", "2026-11-28T14:22:00.001Z",
    "2026-11-28T14:18:00.000Z", "2026-11-28T14:17:59.999Z", "/Date(1787232724026)/", "", "x", "2026-11-28 14:20:00",
    "Sat Nov 28 2026 11:20:00 GMT-0300", "2026-11-28T15:20:00+01:00", "2026-11-28", "  2026-11-28T14:20:00Z  ",
  ].map((c) => ({ Name: "powershell.exe", CreationDate: c, ProcessId: 9 })),
];
for (const processo of processos) {
  for (const spawnedAt of [S0, S0 + 120000, S0 - 120000, S0 + 120001, S0 + 120000.9, "NaN"]) {
    for (const tolerancia of [undefined, 0, 120001]) {
      const o = { op: "identidade", spawnedAt };
      if (processo !== undefined) o.processo = processo;
      if (tolerancia !== undefined) o.tolerancia = tolerancia;
      contar(`identidade ${await op(`identidade ${JSON.stringify([processo, spawnedAt, tolerancia])}`, o)}`);
    }
  }
}

const M = Date.parse("2026-11-28T12:00:00.000Z");
const DIA_C = 24 * 60 * 60 * 1000;
for (const sidecar of [
  null,
  { desdeMs: M - 5000, mtimeMs: M, mensagem: "Claude precisa de permissao" },
  { desdeMs: M + 0.7, mtimeMs: M, mensagem: null },
  { desdeMs: -0.5, mtimeMs: M, mensagem: "" },
  { desdeMs: 8.64e15 + 1, mtimeMs: M, mensagem: "\u00e1\ud83d\ude00" },
  { desdeMs: "NaN", mtimeMs: M, mensagem: null },
  { desdeMs: M, mtimeMs: "NaN", mensagem: null },
]) {
  for (const mtimeTranscript of [null, M - 1, M, M + 1, M + 0.5, "NaN"]) {
    for (const agoraMs of [M + DIA_C, M + DIA_C + 1, M + DIA_C + 0.5, M]) {
      const r = await op(`aprovacao ${JSON.stringify([sidecar, mtimeTranscript, agoraMs])}`, { op: "aprovacao", sidecar, mtimeTranscript, agoraMs });
      contar(`aprovacao nula ${r === "null"}`);
    }
  }
}

// Ressalva do /clear: cenarios a mao. Sessoes vao como objeto {"0": ..} (o parser do Rust nao
// guarda arrays). `alvo` = linha do app; `orfa` = sessao sem SessaoClaude.
const T0 = AGC - 3 * 60 * 60 * 1000;
const alvo = (id, cwd, extra = {}) => ({ claudeSessionId: id, origemApp: true, cwd, estado: "aberta_parada", ultimoTurnoEm: null, spawnedAt: T0, ...extra });
const orfa = (id, cwd, turno, extra = {}) => ({ claudeSessionId: id, origemApp: false, cwd, estado: "indeterminada", ultimoTurnoEm: turno, spawnedAt: null, ...extra });
const comoObj = (lista) => Object.fromEntries(lista.map((x, i) => [String(i), x]));
const cenarios = [
  ["basico", [alvo("a1", "E:/work/X"), orfa("o1", "e:\\work\\x", AGC - 600000)], { a1: "confirmada" }],
  ["orfa no limite", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC - LIM)], { a1: "confirmada" }],
  ["orfa velha", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC - LIM - 1)], { a1: "confirmada" }],
  ["orfa no spawn", [alvo("a1", "E:/x", { spawnedAt: AGC - 1000 }), orfa("o1", "E:/x", AGC - 1000)], { a1: "confirmada" }],
  ["orfa antes do spawn", [alvo("a1", "E:/x", { spawnedAt: AGC - 999 }), orfa("o1", "E:/x", AGC - 1000)], { a1: "confirmada" }],
  ["orfa 1 ms depois do spawn", [alvo("a1", "E:/x", { spawnedAt: AGC - 1001 }), orfa("o1", "E:/x", AGC - 1000)], { a1: "confirmada" }],
  ["spawn null", [alvo("a1", "E:/x", { spawnedAt: null }), orfa("o1", "E:/x", AGC - 1000)], { a1: "confirmada" }],
  ["spawn NaN", [alvo("a1", "E:/x", { spawnedAt: "NaN" }), orfa("o1", "E:/x", AGC - 1000)], { a1: "confirmada" }],
  ["turno NaN", [alvo("a1", "E:/x"), orfa("o1", "E:/x", "NaN")], { a1: "confirmada" }],
  ["turno null", [alvo("a1", "E:/x"), orfa("o1", "E:/x", null)], { a1: "confirmada" }],
  ["alvo ja aberta", [alvo("a1", "E:/x", { estado: "aberta" }), orfa("o1", "E:/x", AGC)], { a1: "confirmada" }],
  ["identidade negada", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC)], { a1: "negada" }],
  ["identidade erro", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC)], { a1: "erro" }],
  ["identidade null", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC)], { a1: null }],
  ["identidade ausente", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC)], {}],
  ["cwd null no alvo", [alvo("a1", null), orfa("o1", "E:/x", AGC)], { a1: "confirmada" }],
  ["cwd null na orfa", [alvo("a1", "E:/x"), orfa("o1", null, AGC)], { a1: "confirmada" }],
  ["duas linhas mesmo cwd", [alvo("a1", "E:/x"), alvo("a2", "e:\\X"), orfa("o1", "E:/x", AGC)], { a1: "confirmada", a2: "confirmada" }],
  ["duas orfas", [alvo("a1", "E:/x"), orfa("o1", "E:/x", AGC), orfa("o2", "E:/x", AGC - 5)], { a1: "confirmada" }],
  ["orfa marcada como app", [alvo("a1", "E:/x"), alvo("a2", "E:/x", { estado: "indeterminada", ultimoTurnoEm: AGC })], { a1: "confirmada" }],
  ["orfa confirmada e parada", [orfa("o1", "E:/x", AGC, { estado: "aberta_parada" })], { o1: "confirmada" }],
  ["cwd diferente", [alvo("a1", "E:/x"), orfa("o1", "E:/y", AGC)], { a1: "confirmada" }],
  ["sigma final igual", [alvo("a1", "C:/ΟΔΟΣ"), orfa("o1", "c:\\οδος", AGC)], { a1: "confirmada" }],
  ["sigma final vs medial", [alvo("a1", "C:/ΟΔΟΣ"), orfa("o1", "c:\\οδοσ", AGC)], { a1: "confirmada" }],
  ["sigma antes de barra", [alvo("a1", "C:/ΟΔΟΣ/A"), orfa("o1", "c:\\οδος\\a", AGC)], { a1: "confirmada" }],
  ["sigma isolado", [alvo("a1", "C:/Σ"), orfa("o1", "c:\\σ", AGC)], { a1: "confirmada" }],
  ["I com ponto", [alvo("a1", "C:/İ"), orfa("o1", "c:\\i\u0307", AGC)], { a1: "confirmada" }],
  ["I com ponto vs i", [alvo("a1", "C:/İ"), orfa("o1", "c:\\i", AGC)], { a1: "confirmada" }],
  ["sharp s maiusculo", [alvo("a1", "C:/ẞ"), orfa("o1", "c:\\ß", AGC)], { a1: "confirmada" }],
  ["acentos", [alvo("a1", "C:/ÁRVORE/Ç"), orfa("o1", "c:\\árvore\\ç", AGC)], { a1: "confirmada" }],
  ["surrogate solitario", [alvo("a1", "C:/A\ud800B"), orfa("o1", "c:\\a\ud800b", AGC)], { a1: "confirmada" }],
  ["sigma antes de surrogate", [alvo("a1", "C:/ΑΣ\ud800"), orfa("o1", "c:\\ας\ud800", AGC)], { a1: "confirmada" }],
  ["sigma antes de surrogate, medial", [alvo("a1", "C:/ΑΣ\ud800"), orfa("o1", "c:\\ασ\ud800", AGC)], { a1: "confirmada" }],
  ["surrogates diferentes", [alvo("a1", "C:/\ud800"), orfa("o1", "c:\\\udc00", AGC)], { a1: "confirmada" }],
  ["emoji", [alvo("a1", "C:/\ud83d\ude00X"), orfa("o1", "c:\\\ud83d\ude00x", AGC)], { a1: "confirmada" }],
];
// Perto da epoca, spawnedAt negativo fracionario: -0.5 vira 0 no new Date, e o turno 0 deixa
// de ser posterior ao spawn.
for (const [sp, turno] of [[-0.5, 0], [-0.5, -0.3], [-1.5, -1], [1, 1.5]]) {
  const lista = [alvo("a1", "E:/x", { spawnedAt: sp }), orfa("o1", "E:/x", turno)];
  const r = await op(`ressalva perto da epoca ${sp} ${turno}`, { op: "ressalva", sessoes: comoObj(lista), identidades: { a1: "confirmada" }, agoraMs: 1000 });
  contar(`ressalva marcou ${r.includes("apos /clear")}`);
}
for (const [nome, lista, ident] of cenarios) {
  for (const agoraMs of [AGC, AGC + 0.9]) {
    const r = await op(`ressalva ${nome} ${agoraMs}`, { op: "ressalva", sessoes: comoObj(lista), identidades: ident, agoraMs });
    contar(`ressalva marcou ${r.includes("apos /clear")}`);
  }
}
console.log("subfatia 4, respostas do TS por ramo:");
for (const [k, n] of [...contagem].sort()) console.log(`  ${n}x ${k}`);

// ---------------------------------------------------------------- subfatia 5: pecas com I/O
{
  const S5 = path.join(GERADO, "s5");
  fs.rmSync(S5, { recursive: true, force: true });
  const APROV = path.join(S5, "aprovacao");
  const TMP5 = path.join(S5, "tmp");
  fs.mkdirSync(APROV, { recursive: true });
  fs.mkdirSync(TMP5, { recursive: true });
  const TR = path.join(S5, "transcript.jsonl");
  fs.writeFileSync(TR, "{}\n");
  fs.utimesSync(TR, 1764590000.1234567, 1764590000.1234567);
  const MT = 1764595000.987654;
  const sidecar = (id, conteudo) => {
    const p = path.join(APROV, `${id}.json`);
    fs.writeFileSync(p, conteudo);
    fs.utimesSync(p, MT, MT);
  };
  const ok = (extra = {}) => JSON.stringify({ at: "2026-11-30T10:00:00.000Z", message: "m", transcript_path: TR, ...extra });
  const casosSidecar = [
    ["aaaaaaaa-01", ok()],
    ["aaaaaaaa-02", "\uFEFF" + ok()],
    ["aaaaaaaa-03", "\uFEFF\uFEFF" + ok()],
    ["aaaaaaaa-04", "{"],
    ["aaaaaaaa-05", "[1,2]"],
    ["aaaaaaaa-06", "null"],
    ["aaaaaaaa-07", "5"],
    ["aaaaaaaa-08", '"x"'],
    ["aaaaaaaa-09", ok({ at: "nao-data" })],
    ["aaaaaaaa-10", ok({ at: 5 })],
    ["aaaaaaaa-11", ok({ message: "" })],
    ["aaaaaaaa-12", ok({ message: 7 })],
    ["aaaaaaaa-13", ok({ transcript_path: "" })],
    ["aaaaaaaa-14", ok({ transcript_path: path.join(S5, "nao-existe.jsonl") })],
    ["aaaaaaaa-15", ok({ transcript_path: S5 })],
    ["aaaaaaaa-16", Buffer.concat([Buffer.from('{"message":"a'), Buffer.from([0xff, 0xc3]), Buffer.from('b","at":"2026-01-01"}')])],
    ["aaaaaaaa-17", '{"at":"x","at":"2026-11-30T09:00:00Z","message":"m1","message":"m2"}'],
    ["aaaaaaaa-18", '{"__proto__":{"at":"2026-11-30T09:00:00Z"},"message":"p"}'],
    ["aaaaaaaa-19", ""],
    ["aaaaaaaa-20", ok({ at: "Mon, 30 Nov 2026 10:00:00 GMT", message: "\ud800 só" })],
    ["aaaaaaaa-21", '{"message":"x","transcript_path":"' + TR.replace(/\\/g, "/") + '"}'],
    ["AAAAAAAA-22", ok()],
    ["a".repeat(64), ok()],
    ["a".repeat(65), ok()],
    ["curto", ok()],
  ];
  for (const [id, c] of casosSidecar) sidecar(id, c);
  for (const [id] of casosSidecar) await op(`sidecarAprov ${id.slice(0, 12)}`, { op: "sidecarAprov", id, dir: APROV });
  await op("sidecarAprov sem arquivo", { op: "sidecarAprov", id: "bbbbbbbb-00", dir: APROV });
  await op("sidecarAprov id com barra", { op: "sidecarAprov", id: "../aprovacao/aaaaaaaa-01", dir: APROV });
  await op("sidecarAprov pasta com / e .", { op: "sidecarAprov", id: "aaaaaaaa-01", dir: APROV.replace(/\\/g, "/") + "/./" });
  await op("sidecarAprov pasta inexistente", { op: "sidecarAprov", id: "aaaaaaaa-01", dir: path.join(S5, "nada") });

  // Ambiente: so valores "limpos" (path.join normaliza o texto; o arquivo aberto e o mesmo).
  const original = Object.fromEntries(
    ["TAREFAS_SIDECAR_APROVACAO_DIR", "CLAUDE_CONFIG_DIR", "USERPROFILE", "TEMP", "TMP", "SystemRoot", "windir"].map((k) => [k, process.env[k] ?? null])
  );
  const env = (nome, valor) => op(`env ${nome}`, { op: "env", nome, valor });
  for (const o of ["X:\\o", "", null]) {
    for (const c of ["C:\\cfg", "", null]) {
      await env("TAREFAS_SIDECAR_APROVACAO_DIR", o);
      await env("CLAUDE_CONFIG_DIR", c);
      await op(`dirAprov ${JSON.stringify([o, c])}`, { op: "dirAprov" });
    }
  }
  await env("USERPROFILE", "C:\\Usuario");
  await op("dirAprov USERPROFILE", { op: "dirAprov" });
  for (const [t, m, sr, wd] of [
    ["C:\\x\\", "C:\\y", "C:\\W", "C:\\Win"],
    ["", "C:\\y\\", "C:\\W", "C:\\Win"],
    ["C:\\", "", "C:\\W", "C:\\Win"],
    ["C:\\a\\b", null, "C:\\W", null],
    [null, null, "C:\\W", "C:\\Win"],
    [null, null, "", "C:\\Win"],
    [null, null, null, null],
    ["x\\", null, null, null],
  ]) {
    await env("TEMP", t);
    await env("TMP", m);
    await env("SystemRoot", sr);
    await env("windir", wd);
    await op(`tmpdir ${JSON.stringify([t, m, sr, wd])}`, { op: "tmpdir" });
    await op(`caminhoPid ${JSON.stringify([t, m])}`, { op: "caminhoPid", id: "1234abcd-0000" });
  }
  await env("TEMP", TMP5);
  const textosPid = ["1234\n", " 42 ", "\uFEFF7", "\u00a012\u00a0", "0", "-1", "1.5", "9007199254740991", "9007199254740992", "007", "", "abc", "12 34", "\u0661\u0662", "1e3", "+5", "99999999999999999999999"];
  for (const [i, t] of textosPid.entries()) {
    await op(`parsearPid ${JSON.stringify(t)}`, { op: "parsearPid", texto: t });
    fs.writeFileSync(path.join(TMP5, `tarefas-sessao-pid-${i}.pid`), t);
    await op(`lerPid ${JSON.stringify(t)}`, { op: "lerPid", id: `pid-${i}` });
  }
  fs.writeFileSync(path.join(TMP5, "tarefas-sessao-pid-bytes.pid"), Buffer.from([0x31, 0x32, 0xff]));
  await op("lerPid bytes invalidos", { op: "lerPid", id: "pid-bytes" });
  await op("lerPid sem arquivo", { op: "lerPid", id: "pid-nada" });
  for (const [k, v] of Object.entries(original)) await env(k, v);

  for (const [agoraMs, uptime] of [[1764600000000, 546594.328], [90000, 0], [-90000, 0], [150000, 0], [29999.999, 0], [1764600000000, 0.0005], [8.64e15, 0], [8.64e15 + 60000, 0], [0, 1e300]]) {
    await op(`bootAt ${agoraMs} ${uptime}`, { op: "bootAt", agoraMs, uptime });
  }

  // Pre-filtro e identidade com processos de verdade.
  const vivo = spawn(process.execPath, ["-e", "setTimeout(() => {}, 120000)"], { stdio: "ignore" });
  const t0ps = Date.now();
  const ps = spawn("powershell.exe", ["-NoLogo", "-NoProfile", "-Command", "Start-Sleep 120"], { stdio: "ignore" });
  const ps2 = spawn("powershell.exe", ["-NoLogo", "-NoProfile", "-Command", "Start-Sleep 120"], { stdio: "ignore" });
  const morto = spawnSync(process.execPath, ["-e", ""]).pid;
  await new Promise((r) => setTimeout(r, 1500));
  const nomePid = (pid) => (pid === vivo.pid ? "vivo" : pid === ps.pid ? "ps" : pid === morto ? "morto" : String(pid));
  for (const pid of [vivo.pid, ps.pid, morto, 4, 0, 1, 999999, 2147483647, 2147483648, -1, -5, 1.5, 4294967295, -2147483648, -2147483649]) {
    await op(`prefiltro ${nomePid(pid)}`, { op: "prefiltro", pid });
  }
  const cand = (id, pid, spawnedAt) => ({ claudeSessionId: id, pid, spawnedAt });
  const lotes = [
    ["vazio", []],
    ["so mortos", [cand("m1", morto, t0ps), cand("m2", 2147483648, t0ps)]],
    ["um ps (objeto)", [cand("p1", ps.pid, t0ps)]],
    ["dois ps (array)", [cand("p1", ps.pid, t0ps), cand("p2", ps2.pid, t0ps)]],
    ["ps fora da tolerancia", [cand("p1", ps.pid, t0ps - 600000), cand("p2", ps2.pid, t0ps + 600000)]],
    ["ps com spawnedAt NaN", [cand("p1", ps.pid, "NaN")]],
    ["node e System", [cand("n1", vivo.pid, t0ps), cand("s4", 4, t0ps)]],
    ["misto", [cand("p1", ps.pid, t0ps), cand("n1", vivo.pid, t0ps), cand("m1", morto, t0ps), cand("e1", 1.5, t0ps), cand("z0", 0, t0ps)]],
  ];
  // Respostas impressas: prova de que os ramos "vivo", "confirmada" e "negada" foram exercidos
  // de verdade (iguais nos dois lados, mas nao todos "erro").
  console.log("subfatia 5, respostas do TS com processos reais:");
  for (const pid of [vivo.pid, ps.pid, morto, 4]) console.log(`  prefiltro ${nomePid(pid)}: ${await op(`prefiltro ${nomePid(pid)} (2)`, { op: "prefiltro", pid })}`);
  for (const [nome, l] of lotes) console.log(`  ${nome}: ${await op(`identidadeProcessos ${nome}`, { op: "identidadeProcessos", candidatos: comoObj(l) })}`);
  vivo.kill();
  ps.kill();
  ps2.kill();

  // Workspace: raiz "E:/Exemplo\Raiz/" no ambiente dos dois processos.
  const cwds = [
    "E:\\Exemplo\\Raiz\\financas", "e:/exemplo/raiz/financas/casos", "E:\\Exemplo\\Raiz\\financasX", "E:\\Exemplo\\Raiz\\pessoal",
    "E:\\Exemplo\\Raiz\\atelier\\", "E:\\EXEMPLO\\RAIZ\\MUSICA", "E:\\Exemplo\\Raiz", "E:\\Exemplo\\Raiz\\", "", null,
    "E:\\Outra\\financas", "E:\\Exemplo\\Raiz\\produtos\\x", "E:\\Exemplo\\Raiz\\comercial", "E:\\Exemplo\\Raiz\\JUR\u0130DICO",
    "E:\\Exemplo\\Raiz\\financas\ud800", "E:\\Exemplo\\Raiz\\\ud800financas", "E:/Exemplo/Raiz//financas",
  ];
  for (const cwd of cwds) for (const ws of [null, "", "musica", "livre"]) await op(`workspace ${JSON.stringify([cwd, ws])}`, { op: "workspace", cwd, ws });
}

// Linha de base: a fixture da subfatia 1.
if (fs.existsSync(BASE_SUBFATIA1)) {
  const lista = JSON.parse(await listar("base subfatia 1", 30, BASE_SUBFATIA1, Date.now()));
  for (const s of lista.sessoes) await ler(`base subfatia 1 ${s.sessionId.slice(0, 8)}`, s.sessionId, BASE_SUBFATIA1);
  for (const s of lista.sessoes) await ler(`base subfatia 1 ${s.sessionId.slice(0, 8)} (cache)`, s.sessionId, BASE_SUBFATIA1);
} else {
  console.log("aviso: rust/f3/sessoes-gerado/projetos nao existe (rode o reset da F0); linha de base pulada");
}

ts.fim();
rs.fim();
if (fs.existsSync(BANCO_FALSO)) {
  console.log("FALHA: o lado TS abriu o banco falso (alguma consulta do Prisma rodou)");
  process.exit(1);
}
console.log(`\nconferir-transcripts: ${iguais}/${iguais + difs.length} iguais`);
if (difs.length) {
  console.log(difs.map((d) => `  - ${d}`).join("\n"));
  process.exit(1);
}
