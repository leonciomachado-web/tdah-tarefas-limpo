import { CORES, corWorkspace, estiloEtiqueta } from "./agendaUtils";

// Mirrors the shape serialized by GET /api/goals (lib/goals.ts::GoalComProgresso),
// same convention as Etapa/ObjetivoResponse in app/objetivos/[raizId]/page.tsx:
// this page only consumes the API's JSON, never imports lib/ directly.
export interface TaskDeGoal {
  id: string;
  title: string;
  status: string;
  workspace: string;
  criadaPorRotina: boolean;
}

export interface GoalArvore {
  id: string;
  title: string;
  description: string | null;
  status: string;
  parentGoalId: string | null;
  createdAt: string;
  updatedAt: string;
  completedAt: string | null;
  subGoals: GoalArvore[];
  totalTasks: number;
  tasksConcluidas: number;
  tasks: TaskDeGoal[];
}

const ROTULO_STATUS: Record<string, string> = {
  ativo: "active",
  pausado: "paused",
  concluido: "completed",
  arquivado: "archived",
};

// Status badge color: "ativo" varies with progress (green if all good,
// amber if there's pending work), the rest are fixed. Same spirit as
// COR_CATEGORIA in app/objetivos/[raizId]/page.tsx, adapted to Goal
// vocabulary (design Goal/Roadmap §4).
function corStatusGoal(goal: GoalArvore): string {
  if (goal.status === "concluido") return CORES.verde;
  if (goal.status === "pausado") return CORES.textoMuted;
  if (goal.status === "arquivado") return CORES.textoMaisClaro;
  // ativo
  if (goal.totalTasks === 0) return CORES.textoMuted;
  return goal.tasksConcluidas === goal.totalTasks ? CORES.verde : CORES.ambar;
}

function ProgressoBar({ concluidas, total }: { concluidas: number; total: number }) {
  const pct = total === 0 ? 0 : Math.round((concluidas / total) * 100);
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
      <div
        style={{
          flex: 1,
          height: 6,
          borderRadius: 3,
          background: CORES.fundoNeutro,
          overflow: "hidden",
        }}
      >
        <div style={{ width: `${pct}%`, height: "100%", background: CORES.verde }} />
      </div>
      <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoMuted, whiteSpace: "nowrap" }}>
        {concluidas} of {total} ({pct}%)
      </span>
    </div>
  );
}

// Recursive card (design Goal/Roadmap §4): title, progress, status badge,
// native <details>/<summary> to expand subGoals + direct Tasks. Direct
// tasks are read-only at this stage; TarefaDetalhe isn't reused here on
// purpose (implementation finding: it's coupled to the TarefaAgenda shape,
// computed only by the agenda/view=today, not the raw Task; editing the
// Task still happens through the main agenda). A Task with "auto" origin
// (revisar-goals routine, design §3) gets the "🤖 auto" badge.
export default function GoalCard({ goal }: { goal: GoalArvore }) {
  return (
    <details
      style={{
        border: `1px solid ${CORES.borda}`,
        borderRadius: 6,
        padding: "8px 12px",
        marginBottom: 8,
        background: CORES.branco,
      }}
    >
      <summary style={{ cursor: "pointer", display: "flex", alignItems: "center", gap: 10, listStyle: "none" }}>
        <span style={{ fontWeight: 600 }}>{goal.title}</span>
        <span style={estiloEtiqueta({ cor: corStatusGoal(goal) })}>{ROTULO_STATUS[goal.status] ?? goal.status}</span>
        <span style={{ flex: 1, minWidth: 120 }}>
          <ProgressoBar concluidas={goal.tasksConcluidas} total={goal.totalTasks} />
        </span>
      </summary>

      <div style={{ marginTop: 10, paddingLeft: 4 }}>
        {goal.description ? (
          <p style={{ margin: "0 0 8px", color: CORES.textoSecundario, fontSize: 13 }}>{goal.description}</p>
        ) : null}

        {goal.tasks.length > 0 ? (
          <ul style={{ listStyle: "none", margin: "0 0 8px", padding: 0, display: "flex", flexDirection: "column", gap: 4 }}>
            {goal.tasks.map((t) => (
              <li key={t.id} style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 13 }}>
                <span style={{ color: t.status === "done" ? CORES.verde : CORES.texto }}>{t.title}</span>
                <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: corWorkspace(t.workspace) }}>
                  #{t.workspace}
                </span>
                {t.criadaPorRotina ? (
                  <span style={estiloEtiqueta({ cor: CORES.roxo })} title="Automatically created by the revisar-goals routine">
                    🤖 auto
                  </span>
                ) : null}
              </li>
            ))}
          </ul>
        ) : null}

        {goal.subGoals.length > 0 ? (
          <div style={{ display: "flex", flexDirection: "column", gap: 0 }}>
            {goal.subGoals.map((sub) => (
              <GoalCard key={sub.id} goal={sub} />
            ))}
          </div>
        ) : null}

        {goal.tasks.length === 0 && goal.subGoals.length === 0 ? (
          <p style={{ margin: 0, color: CORES.textoMuted, fontSize: 13 }}>No tasks or sub-goals yet.</p>
        ) : null}
      </div>
    </details>
  );
}
