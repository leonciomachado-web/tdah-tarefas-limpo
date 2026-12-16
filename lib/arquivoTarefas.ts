// Arquivamento de tarefas concluídas antigas e de WorkLog antigo para um banco SQLite SEPARADO do banco de execução.
// Regras (proposta do banco, seções 7, 9 e 11):
// - Só vai para o arquivo o que é PASSADO: concluída há mais de `dias` (padrão 7) e WorkLog com mais de `dias`.
// - Tarefa aberta, planejada ou com prazo futuro NUNCA é arquivada, qualquer que seja a data.
// - Cada tarefa arquivada que tem objetivo soma 1 em Goal.concluidasArquivadas, na MESMA transação que a apaga do
//   banco de execução. Restaurar tira 1.
// - O histórico fica guardado inteiro no arquivo (a tarefa com seus eventos, ocorrências, timers e sugestões).
//
// Ordem de segurança por tarefa: (1) grava no arquivo e confirma; (2) numa transação do banco de execução, confere que a
// tarefa continua igual, apaga e soma o contador. Se o processo cair entre (1) e (2), a tarefa fica nos dois lugares e
// a próxima rodada repete o passo (1) sem duplicar (INSERT OR IGNORE).
//
// O contador é atualizado com SQL direto. A coluna vem da migration 20261126080100_add_goal_concluidas_arquivadas;
// num banco sem ela, a execução recusa rodar.
import { DatabaseSync } from "node:sqlite";
import { existsSync } from "node:fs";
import { prisma, initPrisma } from "./prisma.ts";

export const DIAS_PADRAO = 7;
const DIA_MS = 24 * 60 * 60 * 1000;
const LOTE_WORKLOG = 500;

const CAMPOS_DATA = new Set(["createdAt", "updatedAt", "completedAt", "startedAt", "endedAt", "decidedAt"]);

export function corteEmMs(agoraMs: number, dias: number = DIAS_PADRAO): number {
  return agoraMs - dias * DIA_MS;
}

// ---------------------------------------------------------------------------------------------------------------
// Banco de arquivo
// ---------------------------------------------------------------------------------------------------------------

export function abrirArquivo(caminho: string): DatabaseSync {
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

// Sessões que já têm WorkLog no arquivo. O job de backstop usa isto para não recriar "stub" de sessão antiga que já foi
// arquivada (sem isto, cada rodada do backstop recriaria o stub de todas as sessões antigas).
export async function sessoesComWorkLogArquivado(caminho: string | undefined): Promise<Set<string>> {
  if (!caminho || !existsSync(caminho)) return new Set();
  const db = abrirArquivo(caminho);
  try {
    return new Set(db.prepare("SELECT DISTINCT sessionId FROM WorkLogArquivado").all().map((r) => String(r.sessionId)));
  } finally {
    db.close();
  }
}

// ---------------------------------------------------------------------------------------------------------------
// Planejamento: o que pode ir para o arquivo
// ---------------------------------------------------------------------------------------------------------------

export interface Pulada {
  id: string;
  motivo: string;
}

export interface Plano {
  corteMs: number;
  taskIds: string[];
  puladas: Pulada[];
  workLogs: number;
}

export async function planejar(agoraMs: number, dias: number = DIAS_PADRAO): Promise<Plano> {
  await initPrisma();
  const corteMs = corteEmMs(agoraMs, dias);
  const candidatas = await prisma.task.findMany({
    where: { status: "done", frequency: null, completedAt: { lt: new Date(corteMs) } },
    select: { id: true },
  });
  const conjunto = new Set(candidatas.map((t) => t.id));
  const puladas: Pulada[] = [];
  const pular = (id: string, motivo: string) => {
    if (conjunto.delete(id)) puladas.push({ id, motivo });
  };

  // Sugestão pendente ou timer aberto: deixa a tarefa onde está.
  const pendentes = await prisma.suggestion.findMany({ where: { taskId: { in: [...conjunto] }, status: "pending" }, select: { taskId: true } });
  for (const s of pendentes) if (s.taskId) pular(s.taskId, "tem sugestão pendente");
  const timersAbertos = await prisma.timeEntry.findMany({ where: { taskId: { in: [...conjunto] }, endedAt: null }, select: { taskId: true } });
  for (const t of timersAbertos) pular(t.taskId, "tem timer aberto");

  // Quem tem filha ou dependente FORA do lote ficaria com o vínculo apagado (SetNull). Fica onde está.
  // Repete até estabilizar: tirar uma tarefa do lote pode prender o pai ou quem depende dela.
  for (;;) {
    const ids = [...conjunto];
    if (ids.length === 0) break;
    const ligadas = await prisma.task.findMany({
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

  const workLogs = await prisma.workLog.count({ where: { createdAt: { lt: new Date(corteMs) } } });
  return { corteMs, taskIds: await ordenarParaArquivar([...conjunto]), puladas, workLogs };
}

// Ordem de arquivamento: quem APONTA (filha, dependente) antes do alvo (pai, tarefa de que depende). Se o pai saísse
// primeiro, apagá-lo zeraria o parentId da filha (SetNull) e o arquivo guardaria a filha sem o vínculo.
async function ordenarParaArquivar(ids: string[]): Promise<string[]> {
  if (ids.length < 2) return ids;
  const linhas = await prisma.task.findMany({ where: { id: { in: ids } }, select: { id: true, parentId: true, dependsOnId: true } });
  const noLote = new Set(ids);
  const alvos = new Map<string, string[]>(); // tarefa -> alvos (dentro do lote) que só podem sair depois dela
  const pendentesDeQuemApontaPara = new Map<string, number>(); // alvo -> quantas apontam para ele e ainda não saíram
  for (const l of linhas) {
    const lista = [l.parentId, l.dependsOnId].filter((a): a is string => !!a && noLote.has(a) && a !== l.id);
    alvos.set(l.id, lista);
    for (const a of lista) pendentesDeQuemApontaPara.set(a, (pendentesDeQuemApontaPara.get(a) ?? 0) + 1);
  }
  const pronta = ids.filter((i) => !pendentesDeQuemApontaPara.get(i));
  const ordem: string[] = [];
  while (pronta.length) {
    const atual = pronta.shift()!;
    ordem.push(atual);
    for (const a of alvos.get(atual) ?? []) {
      const n = (pendentesDeQuemApontaPara.get(a) ?? 0) - 1;
      pendentesDeQuemApontaPara.set(a, n);
      if (n === 0) pronta.push(a);
    }
  }
  // Ciclo (não esperado): o que sobrar entra no fim, na ordem original.
  for (const i of ids) if (!ordem.includes(i)) ordem.push(i);
  return ordem;
}

// ---------------------------------------------------------------------------------------------------------------
// Coluna do contador
// ---------------------------------------------------------------------------------------------------------------

export async function temColunaContador(): Promise<boolean> {
  await initPrisma();
  const colunas = (await prisma.$queryRawUnsafe('PRAGMA table_info("Goal")')) as Array<{ name: string }>;
  return colunas.some((c) => c.name === "concluidasArquivadas");
}

// ---------------------------------------------------------------------------------------------------------------
// Arquivar uma tarefa
// ---------------------------------------------------------------------------------------------------------------

export type ResultadoTarefa = "arquivada" | "ja-nao-existe" | "mudou-durante-a-rodada";

export async function arquivarTarefa(arq: DatabaseSync, id: string, agoraMs: number): Promise<ResultadoTarefa> {
  await initPrisma();
  const tarefa = await prisma.task.findUnique({ where: { id } });
  if (!tarefa) return "ja-nao-existe";
  if (tarefa.status !== "done" || !tarefa.completedAt) return "mudou-durante-a-rodada";
  const [eventos, ocorrencias, timeEntries, suggestions, sessoes] = await Promise.all([
    prisma.taskEvento.findMany({ where: { taskId: id } }),
    prisma.taskOcorrencia.findMany({ where: { taskId: id } }),
    prisma.timeEntry.findMany({ where: { taskId: id } }),
    prisma.suggestion.findMany({ where: { taskId: id } }),
    prisma.sessaoClaude.findMany({ where: { taskId: id }, select: { id: true } }),
  ]);
  const payload = { task: tarefa, eventos, ocorrencias, timeEntries, suggestions, sessaoIds: sessoes.map((s) => s.id) };

  // (1) arquivo primeiro; repetir é seguro.
  arq.prepare(
    "INSERT OR IGNORE INTO TaskArquivada (id, arquivadaEm, completedAt, goalId, workspace, title, payload) VALUES (?, ?, ?, ?, ?, ?, ?)",
  ).run(id, agoraMs, tarefa.completedAt.getTime(), tarefa.goalId, tarefa.workspace, tarefa.title, JSON.stringify(payload));

  // (2) banco de execução: confere, apaga e soma o contador, tudo ou nada.
  const confirmou = await prisma.$transaction(async (tx) => {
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
    // A tarefa mudou (foi reaberta ou editada) depois que copiei: a cópia no arquivo não vale.
    arq.prepare("DELETE FROM TaskArquivada WHERE id = ?").run(id);
    return "mudou-durante-a-rodada";
  }
  return "arquivada";
}

// ---------------------------------------------------------------------------------------------------------------
// Arquivar WorkLog
// ---------------------------------------------------------------------------------------------------------------

export async function arquivarWorkLogs(arq: DatabaseSync, corteMs: number, agoraMs: number): Promise<number> {
  await initPrisma();
  let total = 0;
  for (;;) {
    const lote = await prisma.workLog.findMany({ where: { createdAt: { lt: new Date(corteMs) } }, orderBy: { createdAt: "asc" }, take: LOTE_WORKLOG });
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
    // Só apaga do banco de execução o que já está confirmado no arquivo.
    const ids = lote.map((w) => w.id);
    const confirmados = new Set(
      arq.prepare(`SELECT id FROM WorkLogArquivado WHERE id IN (${ids.map(() => "?").join(",")})`).all(...ids).map((r) => String(r.id)),
    );
    const apagar = ids.filter((i) => confirmados.has(i));
    if (apagar.length !== ids.length) throw new Error("Arquivo não confirmou todos os WorkLog do lote; nada mais foi apagado.");
    await prisma.workLog.deleteMany({ where: { id: { in: apagar } } });
    total += apagar.length;
  }
  return total;
}

// ---------------------------------------------------------------------------------------------------------------
// Rodada completa
// ---------------------------------------------------------------------------------------------------------------

export interface Relatorio {
  executou: boolean;
  corteMs: number;
  candidatas: number;
  puladas: Pulada[];
  arquivadas: number;
  mudaramDuranteARodada: number;
  workLogsArquivados: number;
  workLogsCandidatos: number;
  contadoresSomados: number;
}

export interface OpcoesRodada {
  caminhoArquivo: string;
  agoraMs?: number;
  dias?: number;
  executar: boolean;
  incluirWorkLog?: boolean;
}

export async function rodarArquivamento(op: OpcoesRodada): Promise<Relatorio> {
  const agoraMs = op.agoraMs ?? Date.now();
  const dias = op.dias ?? DIAS_PADRAO;
  const plano = await planejar(agoraMs, dias);
  const incluirWorkLog = op.incluirWorkLog !== false;
  const relatorio: Relatorio = {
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

  if (!(await temColunaContador())) {
    throw new Error("A coluna Goal.concluidasArquivadas não existe neste banco. Aplique a migration do contador (passo 2) antes de arquivar.");
  }
  const arq = abrirArquivo(op.caminhoArquivo);
  try {
    const comObjetivo = new Set(
      (await prisma.task.findMany({ where: { id: { in: plano.taskIds }, goalId: { not: null } }, select: { id: true } })).map((t) => t.id),
    );
    for (const id of plano.taskIds) {
      const r = await arquivarTarefa(arq, id, agoraMs);
      if (r === "arquivada") {
        relatorio.arquivadas++;
        if (comObjetivo.has(id)) relatorio.contadoresSomados++;
      } else if (r === "mudou-durante-a-rodada") {
        relatorio.mudaramDuranteARodada++;
      }
    }
    if (incluirWorkLog) relatorio.workLogsArquivados = await arquivarWorkLogs(arq, plano.corteMs, agoraMs);
  } finally {
    arq.close();
  }
  return relatorio;
}

// ---------------------------------------------------------------------------------------------------------------
// Consultar e restaurar
// ---------------------------------------------------------------------------------------------------------------

export interface ResumoArquivada {
  id: string;
  title: string;
  workspace: string;
  goalId: string | null;
  completedAt: number;
}

export function listarArquivadas(arq: DatabaseSync, opcoes: { busca?: string; limite?: number } = {}): ResumoArquivada[] {
  const limite = Math.max(1, Math.min(opcoes.limite ?? 50, 500));
  const linhas = opcoes.busca
    ? arq.prepare("SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada WHERE title LIKE ? ORDER BY completedAt DESC LIMIT ?").all(`%${opcoes.busca}%`, limite)
    : arq.prepare("SELECT id, title, workspace, goalId, completedAt FROM TaskArquivada ORDER BY completedAt DESC LIMIT ?").all(limite);
  return linhas.map((r) => ({
    id: String(r.id),
    title: String(r.title),
    workspace: String(r.workspace),
    goalId: r.goalId === null ? null : String(r.goalId),
    completedAt: Number(r.completedAt),
  }));
}

function reviver(_chave: string, valor: unknown): unknown {
  return typeof valor === "string" && CAMPOS_DATA.has(_chave) ? new Date(valor) : valor;
}

type Linha = Record<string, unknown>;

export async function restaurarTarefa(arq: DatabaseSync, id: string): Promise<{ restaurada: boolean; vinculosLimpos: string[] }> {
  await initPrisma();
  const linha = arq.prepare("SELECT payload FROM TaskArquivada WHERE id = ?").get(id);
  if (!linha) throw new Error(`Tarefa ${id} não está no arquivo.`);
  if (await prisma.task.findUnique({ where: { id }, select: { id: true } })) {
    throw new Error(`Tarefa ${id} já existe no banco de execução; não restaurei.`);
  }
  const p = JSON.parse(String(linha.payload), reviver) as {
    task: Linha;
    eventos: Linha[];
    ocorrencias: Linha[];
    timeEntries: Linha[];
    suggestions: Linha[];
    sessaoIds: string[];
  };
  const vinculosLimpos: string[] = [];

  await prisma.$transaction(async (tx) => {
    const t = { ...p.task } as Record<string, unknown>;
    // Referência que sumiu (a outra ponta também foi arquivada ou apagada): vira nula, para não violar a chave estrangeira.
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
    if (p.eventos.length) await tx.taskEvento.createMany({ data: p.eventos as never });
    if (p.ocorrencias.length) await tx.taskOcorrencia.createMany({ data: p.ocorrencias as never });
    if (p.timeEntries.length) await tx.timeEntry.createMany({ data: p.timeEntries as never });
    if (p.suggestions.length) await tx.suggestion.createMany({ data: p.suggestions as never });
    if (p.sessaoIds.length) await tx.sessaoClaude.updateMany({ where: { id: { in: p.sessaoIds }, taskId: null }, data: { taskId: id } });
    // Contador: só desce se a tarefa estava contada no objetivo (goalId original e o objetivo ainda existe).
    const goalId = p.task.goalId as string | null;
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
