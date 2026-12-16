import { readdirSync, statSync, openSync, readSync, closeSync } from "node:fs";
import path from "node:path";
import { prisma, initPrisma } from "./prisma.ts";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";

const SEIS_HORAS_MS = 6 * 60 * 60 * 1000;

interface ArquivoSessao {
  sessionId: string;
  caminho: string;
  mtimeMs: number;
}

// Scans `raiz/<any-project-folder>/*.jsonl`, one level of recursion, never
// descending into subfolders like `subagents/`/`tool-results/` (a
// subagent's transcript isn't "a session" for the backstop's purpose).
function listarArquivosDeSessao(raiz: string): ArquivoSessao[] {
  const resultado: ArquivoSessao[] = [];
  let pastasDeProjeto: string[];
  try {
    pastasDeProjeto = readdirSync(raiz, { withFileTypes: true })
      .filter((e) => e.isDirectory())
      .map((e) => path.join(raiz, e.name));
  } catch {
    return [];
  }
  for (const pasta of pastasDeProjeto) {
    let entradas: string[];
    try {
      entradas = readdirSync(pasta, { withFileTypes: true })
        .filter((e) => e.isFile() && e.name.endsWith(".jsonl"))
        .map((e) => e.name);
    } catch {
      continue;
    }
    for (const nome of entradas) {
      const caminho = path.join(pasta, nome);
      const stat = statSync(caminho);
      resultado.push({ sessionId: nome.replace(/\.jsonl$/, ""), caminho, mtimeMs: stat.mtimeMs });
    }
  }
  return resultado;
}

// Reads only a LIMITED PREFIX of the transcript (64KB) to extract `cwd`,
// never the whole file (which can be 13-54MB, see design/HANDOFF). This
// isn't "parsing content/transcript" in the forbidden sense (conversation
// semantics); it's searching for a structural metadata field, with a cost
// limited by construction (independent of the file's total size).
//
// FIX (found testing against real transcripts on this machine, not just a
// synthetic fixture): `cwd` NEVER appears on the first line of a real
// .jsonl file; the first lines are `queue-operation` records
// (enqueue/dequeue, no cwd) and/or a SessionStart hook `attachment`, each
// of which can pass 4-8KB on its own (a hook's `stdout` carries the
// injected system prompt text itself). Top-level `cwd` only shows up from
// the 3rd line onward, typically inside an `attachment` or the first
// `type:"user"` record. Reading only line 0 (this plan's earlier version)
// always resolved to an empty string against real data, silently losing
// the workspace of almost every session, not just a rare case.
const PREFIXO_BYTES = 65536; // 64KB — generoso o bastante pra cobrir várias linhas de hook antes do cwd aparecer, ainda ínfimo perto de 13-54MB

function extrairCwdDoInicio(caminho: string): string {
  let fd: number | undefined;
  try {
    fd = openSync(caminho, "r");
    const buffer = Buffer.alloc(PREFIXO_BYTES);
    const bytesLidos = readSync(fd, buffer, 0, PREFIXO_BYTES, 0);
    const prefixo = buffer.toString("utf-8", 0, bytesLidos);
    for (const linha of prefixo.split("\n")) {
      if (!linha.trim()) continue;
      try {
        const registro = JSON.parse(linha);
        if (typeof registro.cwd === "string") return registro.cwd;
      } catch {
        // incomplete line (cut off by the 64KB limit) or not valid JSON; skip and move to the next one
      }
    }
    return "";
  } catch {
    return "";
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

export async function runJobBackstop(
  projectsRoot: string,
  agoraMs: number
): Promise<{ status: "ok" | "error"; stubsGravados: number }> {
  const hoje = logicalDateForJob("backstop", new Date(agoraMs));
  const { id } = await comRetry(() => startJobRun("backstop", hoje));

  try {
    await initPrisma();
    const arquivos = listarArquivosDeSessao(projectsRoot);
    const antigos = arquivos.filter((a) => agoraMs - a.mtimeMs > SEIS_HORAS_MS);
    // WorkLog antigo vai para o banco de arquivo (lib/arquivoTarefas.ts). Sem isto o backstop recriaria, a cada rodada,
    // o stub de toda sessão antiga cujo WorkLog já foi arquivado. Só age se TAREFAS_ARQUIVO_DB estiver definida.
    const arquivadas = process.env.TAREFAS_ARQUIVO_DB
      ? await (await import("./arquivoTarefas.ts")).sessoesComWorkLogArquivado(process.env.TAREFAS_ARQUIVO_DB)
      : new Set<string>();

    let gravados = 0;
    for (const arquivo of antigos) {
      const jaTemLog = await comRetry(() =>
        prisma.workLog.findFirst({ where: { sessionId: arquivo.sessionId } })
      );
      if (jaTemLog || arquivadas.has(arquivo.sessionId)) continue;

      const cwd = extrairCwdDoInicio(arquivo.caminho);
      await comRetry(() =>
        prisma.workLog.create({
          data: { sessionId: arquivo.sessionId, cwd, summary: null, source: "backstop" },
        })
      );
      gravados++;
    }

    await comRetry(() => finishJobRun(id, "ok", `${gravados} stub(s) gravado(s)`));
    return { status: "ok", stubsGravados: gravados };
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", mensagem));
    return { status: "error", stubsGravados: 0 };
  }
}
