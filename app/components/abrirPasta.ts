// Calls the route that opens a local folder in Explorer; why this is safe
// only here: see the comment in app/api/abrir-pasta/route.ts. Shared
// between TarefaCard (card button) and TarefaDetalhe ("open" button next
// to the field). Takes taskId (no longer the direct path); the route
// looks up sourcePath in the database from it, which has been the single
// source of truth since fix 2 (audit 08/12/2026); same pattern as
// abrirClaude.ts.
export async function abrirPasta(taskId: string): Promise<{ ok: boolean; error?: string }> {
  try {
    const res = await fetch("/api/abrir-pasta", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ taskId }),
    });
    if (!res.ok) {
      const body = await res.json().catch(() => null);
      return { ok: false, error: body?.error ?? "could not open the folder" };
    }
    return { ok: true };
  } catch (err) {
    console.error("abrirPasta: network/fetch failure", err);
    return { ok: false, error: "could not open the folder" };
  }
}
