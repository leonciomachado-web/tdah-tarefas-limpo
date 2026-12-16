// Calls the route that opens a new interactive Claude Code session in a
// terminal window, inside the task's folder (why this is safe only here:
// see the comment in app/api/abrir-pasta/route.ts). Takes taskId (no
// longer a direct path): the route looks up sourcePath in the database
// from it, which has been the single source of truth since fix 2 (audit
// 08/12/2026); the route already ignored `path` from then on, the
// parameter just stayed vestigial in the signature until this cleanup.
// Same pattern as abrirPasta.ts.
//
// Design 2026-08-25 (docs/superpowers/specs/2026-08-25-foco-sessao-existente-design.md):
// if a session is already open for this task, the route tries to focus the
// existing window on its own, with no warning here; replaces the
// duplicate-warning mini-task (window.confirm, `cancelado` field) merged
// on 08/25/2026 and removed in this same phase. From this helper's point
// of view, focusing or opening a new one are the same result: {ok: true}.

export interface ResultadoAbrirClaude {
  ok: boolean;
  error?: string;
}

export async function abrirClaude(taskId: string): Promise<ResultadoAbrirClaude> {
  try {
    const res = await fetch("/api/abrir-claude", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ taskId }),
    });
    const body = await res.json().catch(() => null);
    if (!res.ok) {
      return { ok: false, error: body?.error ?? "could not open Claude Code" };
    }
    return { ok: true };
  } catch (err) {
    console.error("abrirClaude: network/fetch failure", err);
    return { ok: false, error: "could not open Claude Code" };
  }
}
