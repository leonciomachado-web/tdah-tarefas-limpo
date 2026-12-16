// Lado TS do conferir-transcripts.mjs: um processo longo (os caches de lib/transcripts.ts
// vivem entre as operacoes), uma operacao JSON por linha no stdin, uma resposta por linha.
// Maps saem como arrays de pares; numero nao finito e -0 saem como texto.
import { registerHooks } from "node:module";
import { createInterface } from "node:readline";
import { custoUsd } from "../../lib/custoTokens.ts";
import {
  bucketHoraUTC,
  lerSessao,
  limparCacheDescobertaTranscripts,
  limparCacheTranscripts,
  limparTodosCachesTranscripts,
  listarSessoesRecentes,
} from "../../lib/transcripts.ts";

// Subfatia 3: lib/sessoes.ts sem tocar no codigo. O gancho troca lib/settings.ts pelo
// substituto em memoria e acrescenta o export de calcularConsumoSessao. Trava: o Prisma so pode
// apontar para um arquivo inexistente dentro de transcripts-gerado/ (o conferidor confere no fim
// que ele continua inexistente, prova de que nenhuma consulta rodou).
if (!/transcripts-gerado[\\/]nao-existe\.db$/.test(process.env.DATABASE_URL ?? "")) {
  console.error("DATABASE_URL precisa apontar para transcripts-gerado/nao-existe.db");
  process.exit(3);
}
registerHooks({
  resolve(spec, ctx, next) {
    const r = next(spec, ctx);
    if (r.url.endsWith("/lib/settings.ts")) {
      return { ...r, url: new URL("./consumo-settings-substituto.mjs", import.meta.url).href, format: "module" };
    }
    return r;
  },
  load(url, ctx, next) {
    const r = next(url, ctx);
    if (!url.endsWith("/lib/sessoes.ts")) return r;
    const src = typeof r.source === "string" ? r.source : Buffer.from(r.source as Uint8Array).toString("utf8");
    return { ...r, source: `${src}\nexport { calcularConsumoSessao, resolverWorkspace };\n` };
  },
});
const sessoes = await import("../../lib/sessoes.ts");
if (typeof sessoes.calcularConsumoSessao !== "function" || typeof sessoes.janelasDeConsumo !== "function") {
  console.error("gancho falhou: calcularConsumoSessao nao exportada");
  process.exit(3);
}

// Subfatia 5: pecas com I/O (sidecar de PID, tmpdir, boot).
const sessaoClaude = await import("../../lib/sessaoClaude.ts");
const ps1Sessao = await import("../../lib/ps1Sessao.ts");
const os = await import("node:os");

// avancar {ms}: desloca o Date.now (o unico relogio de lib/transcripts.ts) para provar os TTLs.
let deslocamento = 0;
const dateNowReal = Date.now;
Date.now = () => dateNowReal() + deslocamento;

// Instante do pedido: null fica null; numero ou texto ("NaN") vira Date (texto passa por Number).
function data(v: unknown): Date | null {
  return v === null || v === undefined ? null : new Date(Number(v));
}

function substituto(_k: string, v: unknown): unknown {
  if (v instanceof Map) return [...v];
  if (typeof v === "number") {
    if (!Number.isFinite(v)) return String(v);
    if (Object.is(v, -0)) return "-0";
  }
  return v;
}

const rl = createInterface({ input: process.stdin, crlfDelay: Infinity });
for await (const linha of rl) {
  if (linha.trim() === "") continue;
  const op = JSON.parse(linha);
  let r: unknown;
  if (op.op === "lerSessao") r = await lerSessao(op.sessionId, { raiz: op.raiz });
  else if (op.op === "listar")
    r = await listarSessoesRecentes(op.dias, { raiz: op.raiz, agoraMs: op.agoraMs });
  else if (op.op === "bucket") r = bucketHoraUTC(op.ts);
  else if (op.op === "limpar") {
    if (op.qual === "conteudo") limparCacheTranscripts();
    else if (op.qual === "descoberta") limparCacheDescobertaTranscripts();
    else limparTodosCachesTranscripts();
    r = true;
  } else if (op.op === "custo") r = custoUsd(op.uso, op.modelo);
  else if (op.op === "consumoSessao")
    r = sessoes.calcularConsumoSessao(await lerSessao(op.sessionId, { raiz: op.raiz }));
  else if (op.op === "metas") {
    (globalThis as Record<string, unknown>).__metasConsumo = {
      metaCusto5hUsd: op.meta5hUsd ?? null,
      metaCusto7dUsd: op.meta7dUsd ?? null,
      metaTokens5h: op.metaTokens5h ?? null,
    };
    r = true;
  } else if (op.op === "janelas") {
    try {
      r = await sessoes.janelasDeConsumo(new Date(op.agoraMs), { raizTranscripts: op.raiz });
    } catch {
      r = "erro";
    }
  } else if (op.op === "classificar") {
    const s = op.sessao;
    r = sessoes.classificarEstado(
      { encerradaEm: data(s.encerradaEm), spawnPid: s.spawnPid === null ? null : Number(s.spawnPid), bootAt: data(s.bootAt), bootAtual: data(s.bootAtual), identidade: s.identidade },
      { mtimeMaisRecenteMs: op.mtime === null ? null : Number(op.mtime) },
      new Date(op.agoraMs)
    );
  } else if (op.op === "identidade") {
    r = sessoes.avaliarIdentidadeProcesso(op.processo ?? undefined, new Date(Number(op.spawnedAt)), op.tolerancia);
  } else if (op.op === "aprovacao") {
    const sc = op.sidecar === null ? null : { desdeMs: Number(op.sidecar.desdeMs), mtimeMs: Number(op.sidecar.mtimeMs), mensagem: op.sidecar.mensagem };
    r = sessoes.avaliarAguardandoAprovacao(sc, op.mtimeTranscript === null ? null : Number(op.mtimeTranscript), op.agoraMs);
  } else if (op.op === "ressalva") {
    const lista = Object.values(op.sessoes as Record<string, Record<string, unknown>>).map((x) => ({
      ...x,
      ultimoTurnoEm: data(x.ultimoTurnoEm),
      spawnedAt: data(x.spawnedAt),
      ressalva: null as string | null,
    }));
    sessoes.anotarRessalvaClear(lista as never, new Map(Object.entries(op.identidades)) as never, new Date(op.agoraMs));
    r = lista.map((x) => ({ claudeSessionId: x.claudeSessionId, estado: x.estado, ressalva: x.ressalva }));
  } else if (op.op === "env") {
    if (op.valor === null) delete process.env[op.nome];
    else process.env[op.nome] = op.valor;
    r = true;
  } else if (op.op === "dirAprov") r = sessoes.diretorioSidecarsAprovacao();
  else if (op.op === "sidecarAprov") {
    const sc = await sessoes.lerSidecarAprovacaoBestEffort(op.id, op.dir);
    r = sc === null ? null : { ...sc, mtimeTranscript: await sessoes.mtimeTranscriptDoSidecar(sc) };
  } else if (op.op === "tmpdir") r = os.tmpdir();
  else if (op.op === "caminhoPid") r = ps1Sessao.caminhoSidecarPid(op.id);
  else if (op.op === "lerPid") r = await sessaoClaude.lerPidDoSidecarBestEffort(op.id);
  else if (op.op === "parsearPid") r = sessaoClaude.parsearPidDoSidecar(op.texto);
  else if (op.op === "bootAt") {
    const d = sessaoClaude.calcularBootAtArredondado(op.agoraMs, op.uptime);
    r = Number.isNaN(d.getTime()) ? null : d.toISOString();
  } else if (op.op === "prefiltro") r = sessoes.avaliarPreFiltroPid(op.pid);
  else if (op.op === "identidadeProcessos") {
    const cands = Object.values(op.candidatos as Record<string, Record<string, unknown>>).map((c) => ({
      claudeSessionId: c.claudeSessionId as string,
      pid: c.pid as number,
      spawnedAt: data(c.spawnedAt) as Date,
    }));
    r = [...(await sessoes.confirmarIdentidadeProcessos(cands))].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
  } else if (op.op === "workspace") r = sessoes.resolverWorkspace(op.cwd, op.ws);
  else if (op.op === "avancar") {
    deslocamento += op.ms;
    r = true;
  } else {
    console.error(`operacao desconhecida: ${op.op}`);
    process.exit(2);
  }
  process.stdout.write(JSON.stringify(r ?? null, substituto) + "\n");
}
