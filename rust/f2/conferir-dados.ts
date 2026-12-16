// Projeto Rust, F2: conferência diferencial Prisma x sqlx.
//
// Para cada cenário de `cenarios.json`: duas cópias limpas de rust/f0/base.db
// (dados FICTÍCIOS), uma operada pelo Prisma (as mesmas chamadas de lib/) e
// outra pelo binário `conferir` do crate tarefas-dados. Compara, depois de
// normalizar ids (cuid, por ordem de aparição) e instantes de "agora":
//   1. o resultado de cada operação (JSON, com a ordem das chaves);
//   2. o banco inteiro no fim (todas as tabelas, com o tipo de cada valor).
//
// Uso (raiz do repositório):
//   node node_modules/tsx/dist/cli.mjs rust/f2/conferir-dados.ts [filtro]
//
// Argumento "$N.campo" num args = campo do resultado da operação N do mesmo
// lado (cada lado tem os seus próprios ids).

import { spawn } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync } from "node:fs";
import path from "node:path";
import { createInterface } from "node:readline";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import { PrismaClient } from "@prisma/client";

type Op = { op: string; args?: Record<string, unknown> };
type Cenario = { nome: string; ops: Op[] };
type Resposta = { ok?: unknown; erro?: string; msg?: string };

const aqui = path.dirname(fileURLToPath(import.meta.url));
const base = path.join(aqui, "..", "f0", "base.db");
const tmp = path.join(aqui, "tmp");
const exe = path.join(aqui, "..", "tarefas-dados", "target", "debug", "conferir.exe");

function copiaLimpa(destino: string): void {
  for (const extra of ["", "-wal", "-shm", "-journal"]) rmSync(destino + extra, { force: true });
  const db = new DatabaseSync(base, { readOnly: true });
  db.exec(`VACUUM INTO '${destino.replaceAll("'", "''")}'`);
  db.close();
}

// --- Lado Prisma: as chamadas como estão em lib/ ----------------------------

// Recusa de domínio (`throw new Error` de lib/ com motivo de negócio): a cópia
// fiel lança esta classe no mesmo ponto; o Rust devolve Erro::Recusa.
class Recusa extends Error {
  code = "RECUSA";
}

function classificarErroPrisma(e: unknown): Resposta {
  const code = (e as { code?: string }).code;
  const tipo =
    code === "RECUSA" ? "Recusa" : code === "P2025" ? "NaoEncontrado" : code === "P2002" ? "Unicidade" : code === "P2003" ? "ChaveEstrangeira" : "Banco";
  return { erro: tipo, msg: String((e as Error).message ?? e).slice(0, 200) };
}

// Datas chegam como ISO no JSON; o Prisma quer Date.
function conv(d: Record<string, any>): Record<string, any> {
  const fora: Record<string, any> = { ...d };
  if (typeof fora.completedAt === "string") fora.completedAt = new Date(fora.completedAt);
  return fora;
}

// Banco de arquivo do lado Prisma no cenário corrente (fatia 5b).
let arqAtual = "";

// Cópia de SELECT_TAREFA de mcp-remoto/dados.ts (fatia 5c), na mesma ordem.
const SELECT_TAREFA_REMOTO = {
  id: true,
  title: true,
  description: true,
  workspace: true,
  status: true,
  plannedFor: true,
  plannedTime: true,
  deadline: true,
  deadlineTime: true,
  priority: true,
  sourcePath: true,
  sourceSessionId: true,
} as const;

async function opPrisma(p: PrismaClient, op: string, a: Record<string, any>): Promise<unknown> {
  switch (op) {
    case "settings.get":
      return p.settings.upsert({ where: { id: 1 }, update: {}, create: { id: 1 } });
    case "settings.update":
      return p.settings.upsert({ where: { id: 1 }, update: a, create: { id: 1, ...a } });
    case "perfil.get":
      return p.perfilTdah.upsert({ where: { id: 1 }, update: {}, create: { id: 1 } });
    case "perfil.update":
      return p.perfilTdah.upsert({ where: { id: 1 }, update: a, create: { id: 1, ...a } });
    case "observacao.criar":
      return p.perfilObservacao.create({ data: { texto: a.texto, origem: a.origem } });
    case "observacao.listar": {
      const where: Record<string, unknown> = {};
      if (a.origem) where.origem = a.origem;
      if (a.desde) where.createdAt = { gte: new Date(a.desde) };
      return p.perfilObservacao.findMany({ where, orderBy: { createdAt: "desc" } });
    }
    case "task.criar":
      return p.task.create({ data: a as any });
    case "task.buscar":
      return p.task.findUnique({ where: { id: a.id } });
    case "task.buscarOuErro":
      return p.task.findUniqueOrThrow({ where: { id: a.id } });
    case "task.listar": {
      const where: Record<string, unknown> = {};
      if (a.workspace) where.workspace = a.workspace;
      if (a.status) where.status = a.status;
      if (a.dueBefore) where.plannedFor = { lte: a.dueBefore };
      return p.task.findMany({ where, orderBy: [{ order: "asc" }, { createdAt: "asc" }] });
    }
    case "evento.criar":
      return p.taskEvento.create({
        data: {
          taskId: a.taskId,
          campo: a.campo,
          valorAntigo: a.valorAntigo ?? null,
          valorNovo: a.valorNovo ?? null,
          origem: a.origem ?? "ui",
        },
      });
    case "task.atualizar":
      return p.task.update({ where: { id: a.id }, data: conv(a.data) });
    case "ocorrencia.registrar":
      return p.taskOcorrencia.upsert({
        where: { taskId_date: { taskId: a.taskId, date: a.date } },
        update: {
          ...(a.completed !== undefined && { completed: a.completed }),
          ...(a.pausado !== undefined && { pausado: a.pausado }),
        },
        create: { taskId: a.taskId, date: a.date, isDue: a.isDue, completed: a.completed ?? false, pausado: a.pausado ?? false },
      });
    case "ocorrencia.buscar":
      return p.taskOcorrencia.findUnique({ where: { taskId_date: { taskId: a.taskId, date: a.date } } });
    case "ocorrencia.listarIntervalo":
      if (a.taskIds.length === 0) return [];
      return p.taskOcorrencia.findMany({ where: { taskId: { in: a.taskIds }, date: { gte: a.de, lte: a.ate } } });
    case "evento.listar":
      return p.taskEvento.findMany({ where: { taskId: a.taskId }, orderBy: { createdAt: "desc" } });
    // --- fatia 3: goals (lib/goals.ts) ---
    case "goal.listar":
      return p.goal.findMany({ orderBy: { createdAt: "asc" } });
    case "goal.buscar":
      return p.goal.findUnique({ where: { id: a.id } });
    case "goal.criar":
      return p.goal.create({
        data: { title: a.title, description: a.description ?? null, parentGoalId: a.parentGoalId ?? null },
      });
    case "goal.atualizar":
      return p.goal.update({ where: { id: a.id }, data: conv(a.data) });
    case "task.listarComGoal":
      return p.task.findMany({
        where: { goalId: { not: null } },
        select: { id: true, title: true, status: true, workspace: true, goalId: true },
      });
    case "evento.listarCriacao":
      return p.taskEvento.findMany({
        where: { taskId: { in: a.taskIds }, campo: "criada" },
        select: { taskId: true, origem: true },
      });
    // --- worklog (lib/worklog.ts, jobBackstop.ts, arquivoTarefas.ts) ---
    case "worklog.buscarPorPrompt":
      return p.workLog.findUnique({ where: { promptId: a.promptId } });
    case "worklog.criar":
      return p.workLog.create({
        data: {
          sessionId: a.sessionId,
          ...(a.promptId !== undefined && { promptId: a.promptId }),
          cwd: a.cwd,
          ...(a.workspace !== undefined && { workspace: a.workspace }),
          ...(a.summary !== undefined && { summary: a.summary }),
          ...(a.source !== undefined && { source: a.source }),
        },
      });
    case "worklog.listar":
      return p.workLog.findMany({ orderBy: { createdAt: "desc" } });
    case "worklog.primeiroDaSessao":
      return p.workLog.findFirst({ where: { sessionId: a.sessionId } });
    case "worklog.contarAntesDe":
      return p.workLog.count({ where: { createdAt: { lt: new Date(a.corte) } } });
    case "worklog.loteAntesDe":
      return p.workLog.findMany({ where: { createdAt: { lt: new Date(a.corte) } }, orderBy: { createdAt: "asc" }, take: a.take });
    case "worklog.apagar":
      return p.workLog.deleteMany({ where: { id: { in: a.ids } } });
    // --- jobrun (lib/jobrun.ts, jobDigest.ts, jobSessoesVarredura.ts) ---
    case "job.iniciar":
      return p.jobRun.create({
        data: { jobName: a.jobName, scheduledFor: a.scheduledFor, startedAt: new Date(), status: "error", detail: "em andamento" },
      });
    case "job.finalizar":
      return p.jobRun.update({ where: { id: a.id }, data: { finishedAt: new Date(), status: a.status, detail: a.detail ?? null } });
    case "job.buscar":
      return p.jobRun.findFirst({ where: { jobName: a.jobName, scheduledFor: a.scheduledFor }, orderBy: { startedAt: "desc" } });
    case "job.algumOk":
      return p.jobRun.findFirst({ where: { jobName: a.jobName, scheduledFor: a.scheduledFor, status: "ok" } });
    case "job.primeiroOk":
      return p.jobRun.findFirst({
        where: { jobName: a.jobName, scheduledFor: a.scheduledFor, status: "ok" },
        orderBy: { startedAt: "asc" },
      });
    case "job.alertas": {
      const doisDiasAtras = new Date(Date.now() - 2 * 24 * 60 * 60 * 1000);
      const jobs = await p.jobRun.findMany({ where: { startedAt: { gte: doisDiasAtras } }, distinct: ["jobName"], select: { jobName: true } });
      const naoSuperados: any[] = [];
      for (const { jobName } of jobs) {
        const ultimoErro = await p.jobRun.findFirst({
          where: { jobName, status: "error", startedAt: { gte: doisDiasAtras } },
          orderBy: { startedAt: "desc" },
        });
        if (!ultimoErro) continue;
        const okMaisRecente = await p.jobRun.findFirst({ where: { jobName, status: "ok", startedAt: { gt: ultimoErro.startedAt } } });
        if (!okMaisRecente) naoSuperados.push(ultimoErro);
      }
      naoSuperados.sort((x, y) => y.startedAt.getTime() - x.startedAt.getTime());
      return naoSuperados;
    }
    case "job.okAnteriorDigest": {
      const anterior = await p.jobRun.findFirst({
        where: { jobName: "digest", status: "ok", scheduledFor: { lt: a.hoje } },
        orderBy: { scheduledFor: "desc" },
      });
      return anterior?.scheduledFor ?? null;
    }
    case "job.okComDetalhe":
      return p.jobRun.findFirst({ where: { jobName: a.jobName, status: "ok", detail: { contains: a.trecho } } });
    // --- icsCache (lib/icsCache.ts, app/api/settings/ics) ---
    case "ics.buscar":
      return p.icsCacheExterno.findUnique({ where: { id: 1 } });
    case "ics.gravarEventos":
      await p.icsCacheExterno.update({ where: { id: 1 }, data: { fetchedAt: new Date(), eventosJson: a.eventosJson } });
      return null;
    case "ics.definirUrl":
      await p.icsCacheExterno.upsert({
        where: { id: 1 },
        update: { url: a.url, fetchedAt: new Date(0), eventosJson: "[]" },
        create: { id: 1, url: a.url, fetchedAt: new Date(0), eventosJson: "[]" },
      });
      return null;
    // --- fatia 4: suggestions (lib/suggestions.ts, arquivoTarefas.ts) ---
    case "sug.criar":
      return p.suggestion.create({ data: a as any });
    case "sug.listar": {
      const where: Record<string, unknown> = {};
      if (a.taskId) where.taskId = a.taskId;
      if (a.status) where.status = a.status;
      const sugestoes = await p.suggestion.findMany({ where, include: { task: true } });
      if (a.status !== "pending") return sugestoes;
      return sugestoes.filter((s) => !s.task || s.task.updatedAt.getTime() <= s.createdAt.getTime());
    }
    case "sug.buscarComTask":
      return p.suggestion.findUniqueOrThrow({ where: { id: a.id }, include: { task: true } });
    case "sug.decidir":
      return p.suggestion.update({
        where: { id: a.id },
        data: { status: a.status, decidedAt: new Date(), ...(a.taskId !== undefined && { taskId: a.taskId }) },
      });
    case "sug.pendentesDasTasks":
      return p.suggestion.findMany({ where: { taskId: { in: a.taskIds }, status: "pending" }, select: { taskId: true } });
    case "sug.listarDaTask":
      return p.suggestion.findMany({ where: { taskId: a.taskId } });
    // --- sessaoClaude (lib/sessaoClaude.ts, sessoes.ts, jobSessoesVarredura.ts, arquivoTarefas.ts) ---
    case "sessao.criar":
      return p.sessaoClaude.create({
        data: {
          claudeSessionId: a.claudeSessionId,
          taskId: a.taskId,
          tituloJanela: a.tituloJanela,
          cwd: a.cwd,
          spawnPid: a.spawnPid ?? null,
          bootAt: a.bootAt ? new Date(a.bootAt) : null,
        },
      });
    case "sessao.encerrar":
      return p.sessaoClaude.update({ where: { claudeSessionId: a.claudeSessionId }, data: { encerradaEm: new Date(a.quando) } });
    case "sessao.gravarPid":
      return p.sessaoClaude.update({
        where: { claudeSessionId: a.claudeSessionId },
        data: { spawnPid: a.spawnPid, bootAt: new Date(a.bootAt) },
      });
    case "sessao.abertasDaTask":
      return p.sessaoClaude.findMany({
        where: { taskId: a.taskId, encerradaEm: null },
        orderBy: { spawnedAt: "desc" },
        select: { claudeSessionId: true, tituloJanela: true, spawnedAt: true },
      });
    case "sessao.listar":
      return p.sessaoClaude.findMany({ orderBy: { spawnedAt: "desc" } });
    case "sessao.buscarPorClaudeId":
      return p.sessaoClaude.findUnique({ where: { claudeSessionId: a.claudeSessionId } });
    case "sessao.idsDaTask":
      return p.sessaoClaude.findMany({ where: { taskId: a.taskId }, select: { id: true } });
    // --- emailDigest (lib/emailDigest.ts) ---
    case "email.propor":
      return p.emailDigestItem.upsert({
        where: { account_messageId: { account: a.account, messageId: a.messageId } },
        update: {},
        create: {
          account: a.account,
          messageId: a.messageId,
          remetente: a.remetente,
          assunto: a.assunto,
          recebidoEm: new Date(a.recebidoEm),
          classificacao: a.classificacao,
          resumo: a.resumo,
          rascunhoId: a.rascunhoId ?? null,
        },
      });
    case "email.listar": {
      const where: Record<string, unknown> = {};
      if (a.status) where.status = a.status;
      if (a.recebidoDesde) where.recebidoEm = { gte: new Date(a.recebidoDesde) };
      if (a.somenteIds) {
        return p.emailDigestItem.findMany({ where, select: { account: true, messageId: true }, orderBy: { createdAt: "desc" } });
      }
      return p.emailDigestItem.findMany({ where, orderBy: { createdAt: "desc" } });
    }
    case "email.buscar":
      return p.emailDigestItem.findUnique({ where: { id: a.id } });
    case "email.marcarRevisado":
      return p.emailDigestItem.update({ where: { id: a.id }, data: { status: "revisado" } });
    // --- fatia 5a: timeEntries (lib/timeEntries.ts) ---
    case "timer.semear":
      return p.timeEntry.create({
        data: {
          taskId: a.taskId,
          startedAt: new Date(a.startedAt),
          ...(a.endedAt !== undefined && { endedAt: a.endedAt === null ? null : new Date(a.endedAt) }),
          ...(a.endReason !== undefined && { endReason: a.endReason }),
        },
      });
    case "timer.cortar":
      return cortarVencidas(p, new Date(a.agora));
    case "timer.iniciar":
      return iniciarTimer(p, a.taskId);
    case "timer.fecharDaTask":
      return p.$transaction(async (tx) => {
        const aberta = await tx.timeEntry.findFirst({ where: { taskId: a.taskId, endedAt: null } });
        if (!aberta) return null;
        return tx.timeEntry.update({ where: { id: aberta.id }, data: { endedAt: new Date(), endReason: a.reason } });
      });
    case "timer.fecharQualquer":
      return p.$transaction(async (tx) => {
        const aberta = await tx.timeEntry.findFirst({ where: { endedAt: null } });
        if (!aberta) return null;
        return tx.timeEntry.update({ where: { id: aberta.id }, data: { endedAt: new Date(), endReason: a.reason } });
      });
    case "timer.somar": {
      const fechadas = await p.timeEntry.findMany({ where: { taskId: a.taskId, endedAt: { not: null } } });
      return fechadas.reduce((t, e) => t + (e.endedAt!.getTime() - e.startedAt.getTime()), 0);
    }
    // --- casos (lib/casos.ts): só as consultas; as métricas são puras (núcleo, F1) ---
    case "caso.raiz":
      return raizDoCaso(p, a.taskId);
    case "caso.tarefas":
      return tarefasDoCaso(p, a.raizId);
    case "caso.registrarMarco":
      await registrarMarco(p, a.taskId, a.marco, new Date(a.quando));
      return null;
    case "caso.candidatas":
      return p.task.findMany({ where: { parentId: null } });
    case "caso.contarFilhos":
      return p.task.count({ where: { parentId: a.id } });
    case "caso.entradas":
      return p.timeEntry.findMany({ where: { taskId: { in: a.taskIds } } });
    // --- fatia 5c: consultas fora dos módulos já portados ---
    case "task.todasPorAtualizacao": // searchTasks (lib/tasks.ts); o filtro de texto é em memória
      return p.task.findMany({ orderBy: [{ updatedAt: "desc" }] });
    case "task.estagnadas": // listTasksEstagnadas (lib/tasks.ts); o cálculo de dias é em memória
      return p.task.findMany({
        where: { status: { notIn: ["done", "waiting"] }, frequency: null },
        include: { eventos: { orderBy: { createdAt: "desc" }, take: 1 } },
      });
    case "task.waitingSemData": // runJobVigiaWaiting (lib/jobVigiaWaiting.ts)
      return p.task.findMany({ where: { status: "waiting", frequency: null } });
    case "task.abertasComPrazo": // scripts/job-vigia-prazo-fatal.ts
      return p.task.findMany({
        where: { deadline: { not: null }, status: { not: "done" } },
        select: { id: true, description: true, deadline: true, deadlineTime: true, plannedFor: true, plannedTime: true },
      });
    case "remoto.leves": {
      // mcp-remoto/dados.ts listarTarefas, consulta 1 (where idêntico ao do original).
      const where: Record<string, unknown> = {
        workspace: a.workspace ? a.workspace : { in: a.permitidos },
        status: a.status ? a.status : { not: "done" },
      };
      if (a.dueBefore) where.plannedFor = { lte: a.dueBefore };
      return p.task.findMany({
        where,
        select: { id: true, status: true, plannedFor: true, deadline: true, order: true, createdAt: true },
      });
    }
    case "remoto.completas": // listarTarefas, consulta 2 (o original só chama com ids não vazios)
      return p.task.findMany({ where: { id: { in: a.ids } }, select: SELECT_TAREFA_REMOTO });
    case "remoto.verTarefa":
      return p.task.findFirst({ where: { id: a.id, workspace: { in: a.permitidos } }, select: SELECT_TAREFA_REMOTO });
    case "remoto.tasksDeObjetivos": // listarObjetivos, 2ª consulta (a 1ª é goal.listar)
      return p.task.findMany({
        where: { goalId: { not: null }, workspace: { in: a.permitidos } },
        select: { id: true, status: true, goalId: true },
      });
    // --- fatia 5d: breakdown atômico e diff do calendário ---
    case "sug.aceitarBreakdown": {
      // acceptSuggestion, kind "breakdown": a parte depois do JSON.parse (os títulos chegam lidos).
      const sugestao = await p.suggestion.findUniqueOrThrow({ where: { id: a.id }, include: { task: true } });
      const alvo = sugestao.task!;
      const id = a.id;
      return p.$transaction(async (tx) => {
        const criadas: any[] = [];
        for (const tituloBruto of a.titulos as string[]) {
          const title = tituloBruto.trim();
          if (!title) throw new Recusa("título vazio na lista de breakdown — nenhuma subtarefa é criada");
          const nova = await tx.task.create({
            data: { title, workspace: alvo.workspace, parentId: alvo.id },
          });
          await tx.taskEvento.create({
            data: { taskId: nova.id, campo: "criada", valorAntigo: null, valorNovo: nova.title, origem: "ui" },
          });
          criadas.push(nova);
        }
        await tx.suggestion.update({ where: { id }, data: { status: "accepted", decidedAt: new Date() } });
        return criadas;
      });
    }
    case "cal.paraCriar": // scripts/tarefas-sync-calendario-diff.ts
      return p.task.findMany({
        where: { deadline: { not: null }, status: { not: "done" }, googleEventId: null },
        select: { id: true, title: true, workspace: true, deadline: true, deadlineTime: true },
      });
    case "cal.comEvento":
      return p.task.findMany({
        where: { deadline: { not: null }, status: { not: "done" }, googleEventId: { not: null } },
        select: { id: true, title: true, workspace: true, deadline: true, deadlineTime: true, googleEventId: true },
      });
    case "cal.paraApagar":
      return p.task.findMany({
        where: { googleEventId: { not: null }, OR: [{ status: "done" }, { deadline: null }] },
        select: { id: true, title: true, googleEventId: true },
      });
    // --- fatia 5b: arquivoTarefas (lib/arquivoTarefas.ts) ---
    case "arq.sessoes": {
      // sessoesComWorkLogArquivado: Set -> array ordenado para comparar.
      if (!existsSync(arqAtual)) return [];
      const db = abrirArquivo(arqAtual);
      try {
        return [...new Set(db.prepare("SELECT DISTINCT sessionId FROM WorkLogArquivado").all().map((r: any) => String(r.sessionId)))].sort();
      } finally {
        db.close();
      }
    }
    case "arq.planejar":
      return arqPlanejar(p, Date.parse(a.agora), a.dias);
    case "arq.temColuna":
      return arqTemColuna(p);
    case "arq.tarefa":
      return comArquivo((arq) => arqTarefa(p, arq, a.id, Date.parse(a.agora)));
    case "arq.worklogs":
      return comArquivo((arq) => arqWorkLogs(p, arq, Date.parse(a.corte), Date.parse(a.agora)));
    case "arq.rodar":
      return arqRodar(p, { agoraMs: Date.parse(a.agora), dias: a.dias, executar: a.executar, incluirWorkLog: a.incluirWorkLog });
    case "arq.listar":
      return comArquivo(async (arq) => arqListar(arq, { busca: a.busca, limite: a.limite }));
    case "arq.restaurar":
      return comArquivo((arq) => arqRestaurar(p, arq, a.id));
    // Semeaduras cruas para os cenários (sem lib/ por trás).
    case "evento.semearComId":
      return p.taskEvento.create({ data: { id: a.id, taskId: a.taskId, campo: a.campo, createdAt: new Date(a.createdAt) } });
    case "worklog.semear":
      return p.workLog.create({ data: { sessionId: a.sessionId, cwd: a.cwd, createdAt: new Date(a.createdAt), ...(a.summary !== undefined && { summary: a.summary }) } });
    case "goal.semearContador":
      await p.$executeRawUnsafe('UPDATE "Goal" SET "concluidasArquivadas" = ? WHERE "id" = ?', a.valor, a.id);
      return null;
    default:
      throw new Error(`operação desconhecida: ${op}`);
  }
}

// --- Fatia 5a: cópias fiéis de lib/timeEntries.ts e lib/casos.ts com o cliente
// do cenário (lib/ usa o cliente global). Mesmas consultas, mesma ordem.

const TOLERANCIA_TIMER_MS = 6 * 60 * 60 * 1000;

async function cortarVencidas(p: PrismaClient, agora: Date): Promise<number> {
  const limite = new Date(agora.getTime() - TOLERANCIA_TIMER_MS);
  return p.$transaction(async (tx) => {
    const vencidas = await tx.timeEntry.findMany({ where: { endedAt: null, startedAt: { lt: limite } } });
    for (const e of vencidas) {
      await tx.timeEntry.update({
        where: { id: e.id },
        data: { endedAt: new Date(e.startedAt.getTime() + TOLERANCIA_TIMER_MS), endReason: "corte_automatico" },
      });
    }
    return vencidas.length;
  });
}

async function raizDoCaso(p: PrismaClient, taskId: string): Promise<any> {
  const inicial = await p.task.findUnique({ where: { id: taskId } });
  if (!inicial) return null;
  let atual: any = inicial;
  let prof = 0;
  while (atual.parentId !== null && prof < 20) {
    const pai = await p.task.findUnique({ where: { id: atual.parentId } });
    if (!pai) break;
    atual = pai;
    prof++;
  }
  const qtd = await p.task.count({ where: { parentId: atual.id } });
  return qtd > 0 ? atual : null;
}

async function tarefasDoCaso(p: PrismaClient, raizId: string): Promise<any[]> {
  const raiz = await p.task.findUnique({ where: { id: raizId } });
  if (!raiz) return [];
  const visitados = new Set<string>([raiz.id]);
  const resultado: any[] = [raiz];
  let fronteira = [raiz.id];
  while (fronteira.length > 0) {
    const filhos = await p.task.findMany({ where: { parentId: { in: fronteira } } });
    const novos = filhos.filter((f) => !visitados.has(f.id));
    if (novos.length === 0) break;
    for (const f of novos) visitados.add(f.id);
    resultado.push(...novos);
    fronteira = novos.map((f) => f.id);
  }
  return resultado;
}

async function registrarMarco(p: PrismaClient, taskId: string, marco: string, quando: Date): Promise<void> {
  const campo = `marco:${marco}`;
  const existente = await p.taskEvento.findFirst({ where: { taskId, campo } });
  if (existente) return;
  await p.taskEvento.create({ data: { taskId, campo, valorAntigo: null, valorNovo: quando.toISOString() } });
}

async function iniciarTimer(p: PrismaClient, taskId: string): Promise<unknown> {
  const task = await p.task.findUnique({ where: { id: taskId } });
  if (!task) return null;
  const agora = new Date();
  await cortarVencidas(p, agora);
  const r = await p.$transaction(async (tx) => {
    const aberta = await tx.timeEntry.findFirst({ where: { endedAt: null } });
    if (aberta) {
      if (aberta.taskId === taskId) return { entrada: aberta, nova: false };
      await tx.timeEntry.update({ where: { id: aberta.id }, data: { endedAt: agora, endReason: "corte_automatico" } });
    }
    const nova = await tx.timeEntry.create({ data: { taskId, startedAt: agora } });
    return { entrada: nova, nova: true };
  });
  if (r.nova) {
    try {
      const raiz = await raizDoCaso(p, taskId);
      if (raiz) {
        const ids = (await tarefasDoCaso(p, raiz.id)).map((t) => t.id);
        const total = await p.timeEntry.count({ where: { taskId: { in: ids } } });
        if (total === 1) await registrarMarco(p, raiz.id, "comecou", r.entrada.startedAt);
      }
    } catch (err) {
      console.error("iniciarTimer: falha ao registrar marco", err);
    }
  }
  return r.entrada;
}

// --- Fatia 5b: cópia fiel de lib/arquivoTarefas.ts com o cliente do cenário.
// Diferença única: os `throw new Error` de domínio viram `new Recusa(...)`.

const DIAS_PADRAO = 7;
const DIA_MS = 24 * 60 * 60 * 1000;
const LOTE_WORKLOG = 500;
const CAMPOS_DATA = new Set(["createdAt", "updatedAt", "completedAt", "startedAt", "endedAt", "decidedAt"]);

function abrirArquivo(caminho: string): DatabaseSync {
  const db = new DatabaseSync(caminho);
  db.exec("PRAGMA journal_mode = WAL;");
  db.exec("PRAGMA busy_timeout = 5000;");
  db.exec(`
    CREATE TABLE IF NOT EXISTS TaskArquivada (
      id TEXT PRIMARY KEY,
      arquivadaEm INTEGER NOT NULL,
      completedAt INTEGER NOT NULL,
      goalId TEXT,
      workspace TEXT NOT NULL,
      title TEXT NOT NULL,
      payload TEXT NOT NULL
    );
    CREATE INDEX IF NOT EXISTS TaskArquivada_completedAt_idx ON TaskArquivada(completedAt);
    CREATE INDEX IF NOT EXISTS TaskArquivada_goalId_idx ON TaskArquivada(goalId);
    CREATE TABLE IF NOT EXISTS WorkLogArquivado (
      id TEXT PRIMARY KEY,
      arquivadoEm INTEGER NOT NULL,
      sessionId TEXT NOT NULL,
      promptId TEXT,
      cwd TEXT NOT NULL,
      workspace TEXT,
      summary TEXT,
      source TEXT NOT NULL,
      createdAt INTEGER NOT NULL,
      promotedTaskId TEXT
    );
    CREATE INDEX IF NOT EXISTS WorkLogArquivado_sessionId_idx ON WorkLogArquivado(sessionId);
    CREATE INDEX IF NOT EXISTS WorkLogArquivado_createdAt_idx ON WorkLogArquivado(createdAt);
  `);
  return db;
}

function comArquivo<T>(fn: (arq: DatabaseSync) => Promise<T>): Promise<T> {
  const arq = abrirArquivo(arqAtual);
  return fn(arq).finally(() => arq.close());
}

async function arqPlanejar(p: PrismaClient, agoraMs: number, dias: number = DIAS_PADRAO) {
  const corteMs = agoraMs - dias * DIA_MS;
  const candidatas = await p.task.findMany({
    where: { status: "done", frequency: null, completedAt: { lt: new Date(corteMs) } },
    select: { id: true },
  });
  const conjunto = new Set(candidatas.map((t) => t.id));
  const puladas: { id: string; motivo: string }[] = [];
  const pular = (id: string, motivo: string) => {
    if (conjunto.delete(id)) puladas.push({ id, motivo });
  };
  const pendentes = await p.suggestion.findMany({ where: { taskId: { in: [...conjunto] }, status: "pending" }, select: { taskId: true } });
  for (const s of pendentes) if (s.taskId) pular(s.taskId, "tem sugestão pendente");
  const timersAbertos = await p.timeEntry.findMany({ where: { taskId: { in: [...conjunto] }, endedAt: null }, select: { taskId: true } });
  for (const t of timersAbertos) pular(t.taskId, "tem timer aberto");
  for (;;) {
    const ids = [...conjunto];
    if (ids.length === 0) break;
    const ligadas = await p.task.findMany({
      where: { OR: [{ parentId: { in: ids } }, { dependsOnId: { in: ids } }] },
      select: { id: true, parentId: true, dependsOnId: true },
    });
    let mudou = false;
    for (const l of ligadas) {
      if (conjunto.has(l.id)) continue;
      if (l.parentId && conjunto.has(l.parentId)) {
        pular(l.parentId, `tem tarefa ligada fora do lote (${l.id})`);
        mudou = true;
      }
      if (l.dependsOnId && conjunto.has(l.dependsOnId)) {
        pular(l.dependsOnId, `tem tarefa que depende dela fora do lote (${l.id})`);
        mudou = true;
      }
    }
    if (!mudou) break;
  }
  const workLogs = await p.workLog.count({ where: { createdAt: { lt: new Date(corteMs) } } });
  return { corteMs, taskIds: await arqOrdenar(p, [...conjunto]), puladas, workLogs };
}

async function arqOrdenar(p: PrismaClient, ids: string[]): Promise<string[]> {
  if (ids.length < 2) return ids;
  const linhas = await p.task.findMany({ where: { id: { in: ids } }, select: { id: true, parentId: true, dependsOnId: true } });
  const noLote = new Set(ids);
  const alvos = new Map<string, string[]>();
  const pend = new Map<string, number>();
  for (const l of linhas) {
    const lista = [l.parentId, l.dependsOnId].filter((a): a is string => !!a && noLote.has(a) && a !== l.id);
    alvos.set(l.id, lista);
    for (const a of lista) pend.set(a, (pend.get(a) ?? 0) + 1);
  }
  const pronta = ids.filter((i) => !pend.get(i));
  const ordem: string[] = [];
  while (pronta.length) {
    const atual = pronta.shift()!;
    ordem.push(atual);
    for (const a of alvos.get(atual) ?? []) {
      const n = (pend.get(a) ?? 0) - 1;
      pend.set(a, n);
      if (n === 0) pronta.push(a);
    }
  }
  for (const i of ids) if (!ordem.includes(i)) ordem.push(i);
  return ordem;
}

async function arqTemColuna(p: PrismaClient): Promise<boolean> {
  const colunas = (await p.$queryRawUnsafe('PRAGMA table_info("Goal")')) as Array<{ name: string }>;
  return colunas.some((c) => c.name === "concluidasArquivadas");
}

async function arqTarefa(p: PrismaClient, arq: DatabaseSync, id: string, agoraMs: number): Promise<string> {
  const tarefa = await p.task.findUnique({ where: { id } });
  if (!tarefa) return "ja-nao-existe";
  if (tarefa.status !== "done" || !tarefa.completedAt) return "mudou-durante-a-rodada";
  const [eventos, ocorrencias, timeEntries, suggestions, sessoes] = await Promise.all([
    p.taskEvento.findMany({ where: { taskId: id } }),
    p.taskOcorrencia.findMany({ where: { taskId: id } }),
    p.timeEntry.findMany({ where: { taskId: id } }),
    p.suggestion.findMany({ where: { taskId: id } }),
    p.sessaoClaude.findMany({ where: { taskId: id }, select: { id: true } }),
  ]);
  const payload = { task: tarefa, eventos, ocorrencias, timeEntries, suggestions, sessaoIds: sessoes.map((s) => s.id) };
  arq.prepare(
    "INSERT OR IGNORE INTO TaskArquivada (id, arquivadaEm, completedAt, goalId, workspace, title, payload) VALUES (?, ?, ?, ?, ?, ?, ?)",
  ).run(id, agoraMs, tarefa.completedAt.getTime(), tarefa.goalId, tarefa.workspace, tarefa.title, JSON.stringify(payload));
  const confirmou = await p.$transaction(async (tx) => {
    const atual = await tx.task.findUnique({ where: { id }, select: { status: true, completedAt: true, updatedAt: true } });
    if (!atual || atual.status !== "done" || atual.completedAt?.getTime() !== tarefa.completedAt!.getTime() || atual.updatedAt.getTime() !== tarefa.updatedAt.getTime()) {
      return false;
    }
    if (tarefa.goalId) {
      await tx.$executeRawUnsafe('UPDATE "Goal" SET "concluidasArquivadas" = "concluidasArquivadas" + 1 WHERE "id" = ?', tarefa.goalId);
    }
    await tx.task.delete({ where: { id } });
    return true;
  });
  if (!confirmou) {
    arq.prepare("DELETE FROM TaskArquivada WHERE id = ?").run(id);
    return "mudou-durante-a-rodada";
  }
  return "arquivada";
}

async function arqWorkLogs(p: PrismaClient, arq: DatabaseSync, corteMs: number, agoraMs: number): Promise<number> {
  let total = 0;
  for (;;) {
    const lote = await p.workLog.findMany({ where: { createdAt: { lt: new Date(corteMs) } }, orderBy: { createdAt: "asc" }, take: LOTE_WORKLOG });
    if (lote.length === 0) break;
    arq.exec("BEGIN");
    try {
      const ins = arq.prepare(
        "INSERT OR IGNORE INTO WorkLogArquivado (id, arquivadoEm, sessionId, promptId, cwd, workspace, summary, source, createdAt, promotedTaskId) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
      );
      for (const w of lote) {
        ins.run(w.id, agoraMs, w.sessionId, w.promptId, w.cwd, w.workspace, w.summary, w.source, w.createdAt.getTime(), w.promotedTaskId);
      }
      arq.exec("COMMIT");
    } catch (e) {
      arq.exec("ROLLBACK");
      throw e;
    }
    const ids = lote.map((w) => w.id);
    const confirmados = new Set(
      arq.prepare(`SELECT id FROM WorkLogArquivado WHERE id IN (${ids.map(() => "?").join(",")})`).all(...ids).map((r: any) => String(r.id)),
    );
    const apagar = ids.filter((i) => confirmados.has(i));
    if (apagar.length !== ids.length) throw new Recusa("Arquivo não confirmou todos os WorkLog do lote; nada mais foi apagado.");
    await p.workLog.deleteMany({ where: { id: { in: apagar } } });
    total += apagar.length;
  }
  return total;
}

async function arqRodar(p: PrismaClient, op: { agoraMs: number; dias?: number; executar: boolean; incluirWorkLog?: boolean }) {
  const agoraMs = op.agoraMs;
  const dias = op.dias ?? DIAS_PADRAO;
  const plano = await arqPlanejar(p, agoraMs, dias);
  const incluirWorkLog = op.incluirWorkLog !== false;
  const relatorio = {
    executou: op.executar,
    corteMs: plano.corteMs,
    candidatas: plano.taskIds.length,
    puladas: plano.puladas,
    arquivadas: 0,
    mudaramDuranteARodada: 0,
    workLogsArquivados: 0,
    workLogsCandidatos: plano.workLogs,
    contadoresSomados: 0,
  };
  if (!op.executar) return relatorio;
  if (!(await arqTemColuna(p))) {
    throw new Recusa("A coluna Goal.concluidasArquivadas não existe neste banco. Aplique a migration do contador (passo 2) antes de arquivar.");
  }
  const arq = abrirArquivo(arqAtual);
  try {
    const comObjetivo = new Set(
      (await p.task.findMany({ where: { id: { in: plano.taskIds }, goalId: { not: null } }, select: { id: true } })).map((t) => t.id),
    );
    for (const id of plano.taskIds) {
      const r = await arqTarefa(p, arq, id, agoraMs);
      if (r === "arquivada") {
        relatorio.arquivadas++;
        if (comObjetivo.has(id)) relatorio.contadoresSomados++;
      } else if (r === "mudou-durante-a-rodada") {
        relatorio.mudaramDuranteARodada++;
      }
    }
    if (incluirWorkLog) relatorio.workLogsArquivados = await arqWorkLogs(p, arq, plano.corteMs, agoraMs);
  } finally {
    arq.close();
  }
  return relatorio;
}

function arqListar(arq: DatabaseSync, opcoes: { busca?: string; limite?: number } = {}) {
  const limite = Math.max(1, Math.min(opcoes.limite ?? 50, 500));
  const linhas = opcoes.busca
    ? arq.prepare("SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada WHERE title LIKE ? ORDER BY completedAt DESC LIMIT ?").all(`%${opcoes.busca}%`, limite)
    : arq.prepare("SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada ORDER BY completedAt DESC LIMIT ?").all(limite);
  return linhas.map((r: any) => ({
    id: String(r.id),
    title: String(r.title),
    workspace: String(r.workspace),
    goalId: r.goalId === null ? null : String(r.goalId),
    completedAt: Number(r.completedAt),
  }));
}

function reviver(chave: string, valor: unknown): unknown {
  return typeof valor === "string" && CAMPOS_DATA.has(chave) ? new Date(valor) : valor;
}

async function arqRestaurar(p: PrismaClient, arq: DatabaseSync, id: string) {
  const linha = arq.prepare("SELECT payload FROM TaskArquivada WHERE id = ?").get(id) as any;
  if (!linha) throw new Recusa(`Tarefa ${id} não está no arquivo.`);
  if (await p.task.findUnique({ where: { id }, select: { id: true } })) {
    throw new Recusa(`Tarefa ${id} já existe no banco de execução; não restaurei.`);
  }
  const pl = JSON.parse(String(linha.payload), reviver);
  const vinculosLimpos: string[] = [];
  await p.$transaction(async (tx) => {
    const t = { ...pl.task } as Record<string, unknown>;
    for (const [campo, tabela] of [["parentId", "task"], ["dependsOnId", "task"], ["goalId", "goal"]] as const) {
      const alvo = t[campo] as string | null;
      if (!alvo) continue;
      const existe = tabela === "task" ? await tx.task.findUnique({ where: { id: alvo }, select: { id: true } }) : await tx.goal.findUnique({ where: { id: alvo }, select: { id: true } });
      if (!existe) {
        vinculosLimpos.push(`${campo}=${alvo}`);
        t[campo] = null;
      }
    }
    await tx.task.create({ data: t as never });
    if (pl.eventos.length) await tx.taskEvento.createMany({ data: pl.eventos as never });
    if (pl.ocorrencias.length) await tx.taskOcorrencia.createMany({ data: pl.ocorrencias as never });
    if (pl.timeEntries.length) await tx.timeEntry.createMany({ data: pl.timeEntries as never });
    if (pl.suggestions.length) await tx.suggestion.createMany({ data: pl.suggestions as never });
    if (pl.sessaoIds.length) await tx.sessaoClaude.updateMany({ where: { id: { in: pl.sessaoIds }, taskId: null }, data: { taskId: id } });
    const goalId = pl.task.goalId as string | null;
    if (goalId && t.goalId === goalId) {
      await tx.$executeRawUnsafe(
        'UPDATE "Goal" SET "concluidasArquivadas" = CASE WHEN "concluidasArquivadas" > 0 THEN "concluidasArquivadas" - 1 ELSE 0 END WHERE "id" = ?',
        goalId,
      );
    }
  });
  arq.prepare("DELETE FROM TaskArquivada WHERE id = ?").run(id);
  return { restaurada: true, vinculosLimpos };
}

// --- Referências "$N.campo" -------------------------------------------------

function resolver(args: Record<string, unknown> | undefined, anteriores: Resposta[]): Record<string, unknown> {
  // "$N.a.b" = caminho no resultado da op N; "$agora" = ISO de agora (o mesmo
  // instante normaliza igual nos dois lados). Recursivo em objetos e arrays.
  const um = (x: unknown): unknown => {
    if (x === "$agora") return new Date().toISOString();
    if (typeof x === "string") {
      const mm = /^\$(\d+)\.([\w.]+)$/.exec(x);
      if (!mm) return x;
      return mm[2].split(".").reduce<any>((o, k) => o?.[k], anteriores[Number(mm[1])]?.ok);
    }
    if (Array.isArray(x)) return x.map(um);
    if (x && typeof x === "object") return Object.fromEntries(Object.entries(x).map(([k, v]) => [k, um(v)]));
    return x;
  };
  return um(args ?? {}) as Record<string, unknown>;
}

// --- Normalização -----------------------------------------------------------

const CUID = /^c[a-z0-9]{24}$/;
const ISO = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/;
const JANELA_MS = 10 * 60 * 1000;
const CUID_DENTRO = /\bc[a-z0-9]{24}\b/g;
const ISO_DENTRO = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/g;

function normalizador(inicio: number) {
  const ids = new Map<string, string>();
  const recente = (ms: number) => Math.abs(ms - inicio) < JANELA_MS;
  const n = (v: unknown): unknown => {
    if (typeof v === "string") {
      if (CUID.test(v)) {
        if (!ids.has(v)) ids.set(v, `<id${ids.size}>`);
        return ids.get(v);
      }
      if (ISO.test(v) && recente(Date.parse(v))) return "<agora-iso>";
      // Texto com ids/instantes embutidos (o payload do arquivo é JSON em
      // string): troca por dentro, com o MESMO mapa, sem reparsear o JSON
      // (reparsear esconderia diferença de escape e de número).
      return v
        .replace(CUID_DENTRO, (m) => {
          if (!ids.has(m)) ids.set(m, `<id${ids.size}>`);
          return ids.get(m)!;
        })
        .replace(ISO_DENTRO, (m) => (recente(Date.parse(m)) ? "<agora-iso>" : m));
    }
    if (typeof v === "number" && Number.isInteger(v) && recente(v)) return "<agora-ms>";
    if (Array.isArray(v)) return v.map(n);
    if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, n(x)]));
    return v;
  };
  return n;
}

function despejo(arquivo: string): Record<string, unknown[]> {
  const db = new DatabaseSync(arquivo, { readOnly: true });
  const tabelas = db
    .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
    .all()
    .map((t: any) => t.name as string);
  const fora: Record<string, unknown[]> = {};
  for (const t of tabelas) {
    const cols = db.prepare(`pragma table_info("${t}")`).all().map((c: any) => c.name as string);
    const sel = cols.map((c) => `"${c}", typeof("${c}") as "${c}__tipo"`).join(", ");
    fora[t] = db.prepare(`select ${sel} from "${t}" order by rowid`).all();
  }
  db.close();
  return fora;
}

// --- Execução ---------------------------------------------------------------

async function rodarRust(arquivo: string, arq: string, ops: Op[]): Promise<Resposta[]> {
  const filho = spawn(exe, [arquivo, arq], { stdio: ["pipe", "pipe", "inherit"] });
  const leitor = createInterface({ input: filho.stdout! })[Symbol.asyncIterator]();
  const respostas: Resposta[] = [];
  for (const o of ops) {
    filho.stdin!.write(JSON.stringify({ op: o.op, args: resolver(o.args, respostas) }) + "\n");
    const { value } = await leitor.next();
    respostas.push(JSON.parse(value as string));
  }
  filho.stdin!.end();
  await new Promise((r) => filho.on("close", r));
  return respostas;
}

async function rodarPrisma(arquivo: string, arq: string, ops: Op[]): Promise<Resposta[]> {
  arqAtual = arq;
  const p = new PrismaClient({
    datasourceUrl: `file:${arquivo}`,
    ...(process.env.F2_LOG_SQL ? { log: [{ emit: "event", level: "query" }] } : {}),
  } as any);
  if (process.env.F2_LOG_SQL) (p as any).$on("query", (e: any) => console.log(`  SQL ${e.query} -- ${e.params}`));
  await p.$queryRawUnsafe("PRAGMA journal_mode = WAL;");
  await p.$queryRawUnsafe("PRAGMA busy_timeout = 5000;");
  const respostas: Resposta[] = [];
  for (const o of ops) {
    try {
      const r = await opPrisma(p, o.op, resolver(o.args, respostas));
      respostas.push({ ok: JSON.parse(JSON.stringify(r ?? null)) });
    } catch (e) {
      respostas.push(classificarErroPrisma(e));
    }
  }
  await p.$disconnect();
  return respostas;
}

async function main(): Promise<void> {
  const filtro = process.argv[2] ?? "";
  const cenarios: Cenario[] = JSON.parse(readFileSync(path.join(aqui, "cenarios.json"), "utf8"));
  mkdirSync(tmp, { recursive: true });
  let falhas = 0;
  let total = 0;
  for (const c of cenarios.filter((x) => x.nome.includes(filtro))) {
    total++;
    const dbP = path.join(tmp, "prisma.db");
    const dbR = path.join(tmp, "rust.db");
    const arqP = path.join(tmp, "prisma-arq.db");
    const arqR = path.join(tmp, "rust-arq.db");
    for (const x of [arqP, arqR]) for (const extra of ["", "-wal", "-shm", "-journal"]) rmSync(x + extra, { force: true });
    copiaLimpa(dbP);
    copiaLimpa(dbR);
    const inicio = Date.now();
    const rp = await rodarPrisma(dbP, arqP, c.ops);
    const rr = await rodarRust(dbR, arqR, c.ops);
    // F2_DUMP=1: mostra cada resposta do Rust (prova que o cenário exercita o
    // ramo pretendido, e não que os dois lados erraram igual).
    if (process.env.F2_DUMP) rr.forEach((r, i) => console.log(`  [${i}] ${c.ops[i].op} ${JSON.stringify(r).slice(0, 400)}`));
    const nP = normalizador(inicio);
    const nR = normalizador(inicio);
    const problemas: string[] = [];
    c.ops.forEach((o, i) => {
      // Mensagem de erro não entra na comparação, só o tipo. Exceção: a Recusa
      // de domínio, cujo texto (com o id) chega ao usuário.
      const msgSe = (r: Resposta) => (r.erro === "Recusa" ? { msg: r.msg } : {});
      const a = JSON.stringify(nP({ ok: rp[i].ok, erro: rp[i].erro, ...msgSe(rp[i]) }));
      const b = JSON.stringify(nR({ ok: rr[i].ok, erro: rr[i].erro, ...msgSe(rr[i]) }));
      // Erro sem classe (Banco, Pedido) nunca conta como "igual", nem dos dois lados.
      for (const [lado, r] of [["prisma", rp[i]], ["rust", rr[i]]] as const) {
        if (r.erro === "Banco" || r.erro === "Pedido") problemas.push(`  op ${i} ${o.op}: erro sem classe no ${lado}: ${r.msg}`);
      }
      if (a !== b) problemas.push(`  op ${i} ${o.op}\n    prisma: ${a}\n    rust:   ${b}${rr[i].msg ? `\n    (rust msg: ${rr[i].msg})` : ""}`);
    });
    const dP = nP(despejo(dbP)) as Record<string, unknown[]>;
    const dR = nR(despejo(dbR)) as Record<string, unknown[]>;
    for (const t of Object.keys(dP)) {
      const a = JSON.stringify(dP[t]);
      const b = JSON.stringify(dR[t]);
      if (a !== b) problemas.push(`  banco: tabela ${t} difere\n    prisma: ${a.slice(0, 600)}\n    rust:   ${b.slice(0, 600)}`);
    }
    // Banco de arquivo (fatia 5b): existir de um lado só já é diferença.
    if (existsSync(arqP) !== existsSync(arqR)) {
      problemas.push(`  arquivo: existe no prisma=${existsSync(arqP)}, no rust=${existsSync(arqR)}`);
    } else if (existsSync(arqP)) {
      const aP = nP(despejo(arqP)) as Record<string, unknown[]>;
      const aR = nR(despejo(arqR)) as Record<string, unknown[]>;
      for (const t of new Set([...Object.keys(aP), ...Object.keys(aR)])) {
        const a = JSON.stringify(aP[t]);
        const b = JSON.stringify(aR[t]);
        if (a !== b) problemas.push(`  arquivo: tabela ${t} difere
    prisma: ${a?.slice(0, 900)}
    rust:   ${b?.slice(0, 900)}`);
      }
    }
    if (problemas.length) {
      falhas++;
      console.log(`DIFERE  ${c.nome}\n${problemas.join("\n")}`);
    } else {
      console.log(`igual   ${c.nome} (${c.ops.length} ops)`);
    }
  }
  console.log(`\n${total - falhas}/${total} cenários iguais`);
  process.exitCode = falhas ? 1 : 0;
}

main();
