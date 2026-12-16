// Shared agenda UI types; mirror exactly what `GET /api/tasks?view=agenda`
// (Task 7) returns once serialized to JSON (dates/optional fields become
// string | null, never `Date`/`undefined`).

import type { Workspace, Status, Priority } from "@/lib/validation";

export interface TarefaAgenda {
  id: string;
  title: string;
  description: string | null;
  workspace: Workspace;
  status: Status;
  order: number;
  completedAt: string | null;
  plannedFor: string | null;
  plannedTime: string | null;
  deadline: string | null;
  deadlineTime: string | null;
  estimateMin: number | null;
  priority: Priority | null;
  parentId: string | null;
  dependsOnId: string | null;
  sourcePath: string | null;
  // Set on recurring tasks, including the ones listed by their deadline
  // (which don't carry `recorrente`). Absent on external events.
  frequency?: string | null;
  // `recorrente` (Task 12) marks merged occurrences of a recurring task
  // due that day (via shouldDo()); never set on normal tasks. `externo`
  // (Task 15) marks external calendar (.ics) events, which aren't a real
  // Task in the database (synthetic id `externo:...`) and are therefore
  // always read-only in the UI. Both optional because most tasks are
  // neither one nor the other; see `GET /api/tasks?view=agenda` in
  // app/api/tasks/route.ts.
  recorrente?: boolean;
  externo?: boolean;
}

export interface DiaAgenda {
  data: string;
  capacidadeMin: number;
  cargaMin: number;
  percentual: number;
  cor: "verde" | "ambar" | "vermelho";
  tarefas: TarefaAgenda[];
}

export interface Lanes {
  atrasado: TarefaAgenda[];
  semData: TarefaAgenda[];
  estaSemana: TarefaAgenda[];
  aguardando: TarefaAgenda[];
}

export type LaneNome = keyof Lanes;

export interface AgendaResponse {
  dias: DiaAgenda[];
  lanes: Lanes;
}

// Payload carried in each useDroppable's `data`; how onDragEnd knows,
// without re-querying the DOM, whether the drop target is a day column or
// one of the 3 side lanes (which the design treats as "fake days", same
// interface).
export type AlvoDrop = { tipo: "dia"; data: string } | { tipo: "lane"; lane: LaneNome };

// Mirrors the shape serialized by `GET /api/suggestions` (Task 16); same
// principle as the comment at the top of the file: never `Date`/`undefined`,
// only what survives a JSON.stringify/parse round trip.
export interface Suggestion {
  id: string;
  taskId: string | null; // null when kind === "newTask" (suggestion for a task that doesn't exist yet)
  taskTitle?: string | null; // title of the target task; lets the tray name a task outside the visible agenda
  kind: string;
  value: string;
  rationale: string;
  status: string;
  createdAt: string;
  decidedAt: string | null;
}

// Shape of `Suggestion.value` (JSON) when kind === "newTask"; mirrors
// `ProposeNewTaskInput` without `rationale` (already comes separately in
// `Suggestion.rationale`, see lib/suggestions.ts::proposeNewTask). No
// sourcePath on purpose (security finding: today's only source is
// untrusted email).
export interface ValorNewTask {
  title: string;
  workspace: Workspace;
  description?: string;
  plannedFor?: string;
  deadline?: string;
}

// Shape of `Suggestion.value` (JSON) when kind === "newGoal"; mirrors
// `ProposeNewGoalInput` without `rationale` (same convention as
// ValorNewTask above, see lib/suggestions.ts::proposeNewGoal). No
// `workspace`: Goal is cross-workspace by design.
export interface ValorNewGoal {
  title: string;
  description?: string;
  parentGoalId?: string;
}
