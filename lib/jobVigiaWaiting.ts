import { prisma, initPrisma } from "./prisma.ts";
import { todayCivilDate, proximoDiaCivil, isOverdue } from "./today.ts";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";

/**
 * Vigia das tarefas em `waiting`. "Aguardando" não tem data própria do evento
 * esperado (o app não tem esse campo), então a tarefa some do radar: sem
 * `plannedFor` não entra em "Hoje", e com `plannedFor` vencido só fica
 * atrasada, sem ninguém olhar. Este job fecha esse limbo todo dia:
 *
 *  - waiting SEM data (nem plannedFor nem deadline) -> plannedFor = amanhã
 *  - waiting com plannedFor vencido (ou sem plannedFor e deadline vencido)
 *    -> plannedFor = hoje, para reaparecer em "Hoje"
 *  - manda UM ntfy com a lista do que foi reagendado e o motivo.
 *
 * Só mexe em `plannedFor` (nunca em status, deadline ou texto). Recorrentes
 * ficam de fora. Sem schema novo, de propósito (incidente de 2026-09-20).
 * Quando nada precisa de atenção, não manda ntfy e registra JobRun ok.
 */

export interface AchadoWaiting {
  id: string;
  titulo: string;
  workspace: string;
  motivo: "sem_data" | "vencida";
  plannedForAnterior: string | null;
  deadline: string | null;
  novoPlannedFor: string;
}

export function classificarWaiting(
  tarefa: { id: string; title: string; workspace: string; plannedFor: string | null; deadline: string | null },
  hoje: string,
): AchadoWaiting | null {
  const base = {
    id: tarefa.id,
    titulo: tarefa.title,
    workspace: tarefa.workspace,
    plannedForAnterior: tarefa.plannedFor,
    deadline: tarefa.deadline,
  };
  if (!tarefa.plannedFor && !tarefa.deadline) {
    return { ...base, motivo: "sem_data", novoPlannedFor: proximoDiaCivil(hoje) };
  }
  const referencia = tarefa.plannedFor ?? tarefa.deadline!;
  if (isOverdue(referencia, hoje)) {
    return { ...base, motivo: "vencida", novoPlannedFor: hoje };
  }
  return null;
}

export function montarMensagem(achados: AchadoWaiting[]): string {
  const linhas = achados.map((a) => {
    const quando =
      a.motivo === "sem_data" ? "sem data nenhuma" : `data vencida (${a.plannedForAnterior ?? a.deadline})`;
    return `• [${a.workspace}] ${a.titulo}: ${quando}; reagendada para ${a.novoPlannedFor}`;
  });
  return (
    `${achados.length} tarefa(s) em "aguardando" estavam no limbo e voltaram para a agenda. ` +
    `Em cada uma: confira se o que se espera já aconteceu, conclua, ou ponha uma nova data de verificação.\n` +
    linhas.join("\n")
  );
}

export async function runJobVigiaWaiting(
  now: Date,
): Promise<{ status: "ok" | "reagendadas" | "alerta_falhou"; reagendadas: number }> {
  const hoje = logicalDateForJob("vigia-waiting", now);
  const { id } = await comRetry(() => startJobRun("vigia-waiting", hoje));
  await initPrisma();

  const waiting = await prisma.task.findMany({ where: { status: "waiting", frequency: null } });
  const achados = waiting
    .map((t) => classificarWaiting(t, todayCivilDate(now)))
    .filter((a): a is AchadoWaiting => a !== null);

  if (achados.length === 0) {
    await comRetry(() => finishJobRun(id, "ok", `${waiting.length} em waiting, todas com data em dia`));
    return { status: "ok", reagendadas: 0 };
  }

  for (const a of achados) {
    await prisma.task.update({ where: { id: a.id }, data: { plannedFor: a.novoPlannedFor } });
  }

  const mensagem = montarMensagem(achados);
  try {
    await comRetry(() => enviarNtfy({ titulo: "Tarefas: aguardando sem data", mensagem, prioridade: 4 }));
  } catch (err) {
    const erro = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", `${mensagem}\nntfy falhou: ${erro}`));
    return { status: "alerta_falhou", reagendadas: achados.length };
  }
  await comRetry(() => finishJobRun(id, "ok", mensagem));
  return { status: "reagendadas", reagendadas: achados.length };
}
