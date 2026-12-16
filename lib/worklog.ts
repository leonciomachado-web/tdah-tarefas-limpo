import { prisma, initPrisma } from "./prisma.ts";
import { WORKSPACES } from "./validation.ts";
import { limparLinha, limparTexto } from "./sanitizar.ts";
import { WORKSPACE_ROOT } from "./config.ts";

export function resolveWorkspaceFromCwd(cwd: string): string | null {
  // Without TAREFAS_WORKSPACE_ROOT configured (lib/config.ts), automatic
  // inference is off; auto-log keeps recording normally, it just doesn't
  // credit a workspace on its own.
  if (!WORKSPACE_ROOT) return null;

  // Normalize both cwd and the root to backslash (consistent path
  // comparison), and ensure a trailing slash on the root, since
  // TAREFAS_WORKSPACE_ROOT is typed externally (env var) with no
  // guarantee it already has one.
  const normalizado = cwd.replace(/\//g, "\\").toLowerCase();
  let raizNorm = WORKSPACE_ROOT.replace(/\//g, "\\").toLowerCase();
  if (!raizNorm.endsWith("\\")) raizNorm += "\\";

  for (const ws of WORKSPACES) {
    if (ws === "pessoal") continue; // nunca inferido — só explícito

    const wsPath = (raizNorm + ws).toLowerCase();

    // Check if path starts with workspace path AND the next character is a separator or end
    if (normalizado.startsWith(wsPath)) {
      const charAfter = normalizado[wsPath.length];
      // Valid boundary: either end of string or a path separator
      if (charAfter === undefined || charAfter === "\\") {
        return ws;
      }
    }
  }
  return null;
}

export interface LogWorkInput {
  sessionId: string;
  promptId?: string;
  cwd: string;
  summary: string;
  stopHookActive?: boolean;
}

export interface WorkLog {
  id: string;
  sessionId: string;
  promptId: string | null;
  cwd: string;
  workspace: string | null;
  summary: string | null;
  source: string;
  createdAt: Date;
  promotedTaskId: string | null;
}

export async function logWork(input: LogWorkInput): Promise<WorkLog | null> {
  if (input.stopHookActive) return null;
  await initPrisma();
  if (input.promptId) {
    const existente = await prisma.workLog.findUnique({ where: { promptId: input.promptId } });
    if (existente) return null;
  }
  return prisma.workLog.create({
    data: {
      sessionId: input.sessionId,
      promptId: input.promptId ?? null,
      cwd: limparLinha(input.cwd),
      workspace: resolveWorkspaceFromCwd(input.cwd),
      summary: limparTexto(input.summary).slice(0, 2000),
    },
  });
}

export async function listWorkLogsBySession() {
  await initPrisma();
  const todos = await prisma.workLog.findMany({ orderBy: { createdAt: "desc" } });
  const porSessao = new Map<string, { sessionId: string; cwd: string; workspace: string | null; turnos: WorkLog[] }>();
  for (const log of todos) {
    if (!porSessao.has(log.sessionId)) {
      porSessao.set(log.sessionId, { sessionId: log.sessionId, cwd: log.cwd, workspace: log.workspace, turnos: [] });
    }
    porSessao.get(log.sessionId)!.turnos.push(log);
  }
  return Array.from(porSessao.values());
}
