import { NextRequest, NextResponse } from "next/server";
import { listSuggestions } from "@/lib/suggestions";

// Rota nova e enxuta (Task 16) — deliberadamente NÃO estende
// `GET /api/tasks?view=agenda` (Task 7, já revisada): a agenda não carrega
// `suggestions` por tarefa, então o front busca esta lista à parte, uma vez,
// e casa por `taskId` no cliente. Sem filtro, `status` default é "pending"
// (o único caso que a UI de fato usa: marcador inline + bandeja só contam
// pendentes).
export async function GET(request: NextRequest) {
  const { searchParams } = new URL(request.url);
  try {
    const suggestions = await listSuggestions({
      status: searchParams.get("status") ?? "pending",
      taskId: searchParams.get("taskId") ?? undefined,
    });
    // Serializa só os campos que a UI precisa — `listSuggestions` inclui a
    // `task` inteira (usada internamente para a checagem de staleness), que
    // não precisa viajar pra cá (a UI já tem os dados da tarefa via
    // `GET /api/tasks?view=agenda`).
    const serializado = suggestions.map((s) => ({
      id: s.id,
      taskId: s.taskId,
      // Só o título (não a task inteira): a bandeja do cabeçalho lista também
      // sugestões de tarefas fora da janela da agenda, que não estão no `pool`.
      taskTitle: s.task?.title ?? null,
      kind: s.kind,
      value: s.value,
      rationale: s.rationale,
      status: s.status,
      createdAt: s.createdAt,
      decidedAt: s.decidedAt,
    }));
    return NextResponse.json({ suggestions: serializado });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
