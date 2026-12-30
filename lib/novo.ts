import { proximoDiaCivil } from "./today.ts";

export interface FormTarefa {
  title: string; workspace: string; deadline: string; goalId: string; parentId: string;
  description: string; plannedFor: string; plannedTime: string; estimateMin: string;
  priority: string; dependsOnId: string;
}
export interface FormMeta { title: string; description: string; parentGoalId: string }
export interface Etapa { title: string; deadline: string }
export interface FormObjetivo {
  title: string; workspace: string; deadline: string; goalId: string;
  description: string; emSequencia: boolean; etapas: Etapa[];
}
export interface Progresso { raizId: string | null; etapaIds: string[] }
// Grava um corpo e devolve o id criado; lança Error com a mensagem do servidor.
export type Post = (url: string, corpo: Record<string, unknown>) => Promise<string>;

export function atalhosDePrazo(hoje: string): { hoje: string; amanha: string; sexta: string } {
  let sexta = hoje;
  while (new Date(`${sexta}T00:00:00Z`).getUTCDay() !== 5) sexta = proximoDiaCivil(sexta);
  return { hoje, amanha: proximoDiaCivil(hoje), sexta };
}

function semVazios(corpo: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(
    Object.entries(corpo)
      .map(([k, v]) => [k, typeof v === "string" ? v.trim() : v])
      .filter(([, v]) => v !== "" && v !== undefined && v !== null),
  );
}

export function validarTarefa(f: FormTarefa, prazoDaMae: string | null): string | null {
  if (!f.title.trim()) return "Write what the task is.";
  if (!f.deadline) return "Choose the due date.";
  if (f.plannedFor && f.plannedFor > f.deadline) return "The planned day is after the due date.";
  if (prazoDaMae && f.deadline > prazoDaMae) return "The due date is after the parent task's due date.";
  if (f.estimateMin && !/^\d{1,5}$/.test(f.estimateMin.trim())) return "Duration in minutes, numbers only.";
  return null;
}

export function validarMeta(f: FormMeta): string | null {
  return f.title.trim() ? null : "Write the goal's name.";
}

const preenchidas = (f: FormObjetivo) => f.etapas.filter((e) => e.title.trim());

export function validarObjetivo(f: FormObjetivo): string | null {
  if (!f.title.trim()) return "Write the project's name.";
  if (!f.deadline) return "Choose the due date.";
  if (preenchidas(f).length === 0) return "Write at least one step.";
  if (preenchidas(f).some((e) => e.deadline && e.deadline > f.deadline)) return "A step is due after the project.";
  return null;
}

export function corpoTarefa(f: FormTarefa): Record<string, unknown> {
  return semVazios({ ...f, estimateMin: f.estimateMin ? Number(f.estimateMin) : "" });
}

export function corpoMeta(f: FormMeta): Record<string, unknown> {
  return semVazios({ ...f });
}

export async function gravarObjetivo(
  f: FormObjetivo,
  progresso: Progresso,
  post: Post,
): Promise<{ progresso: Progresso; erro: string | null }> {
  let raizId = progresso.raizId;
  const etapaIds = [...progresso.etapaIds];
  try {
    raizId ??= await post("/api/tasks", semVazios({
      title: f.title, workspace: f.workspace, deadline: f.deadline, goalId: f.goalId, description: f.description,
    }));
    for (const etapa of preenchidas(f).slice(etapaIds.length)) {
      etapaIds.push(await post("/api/tasks", semVazios({
        title: etapa.title,
        workspace: f.workspace,
        deadline: etapa.deadline || f.deadline,
        goalId: f.goalId,
        parentId: raizId,
        // A cadeia liga etapa com etapa; a mãe fica fora, senão a etapa 1 nasce bloqueada.
        dependsOnId: f.emSequencia ? etapaIds.at(-1) : undefined,
      })));
    }
    return { progresso: { raizId, etapaIds }, erro: null };
  } catch (err) {
    return { progresso: { raizId, etapaIds }, erro: (err as Error).message };
  }
}
