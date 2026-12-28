import { NextRequest, NextResponse } from "next/server";
import { tarefasDoCaso } from "@/lib/casos";

// Detalhe de um objetivo (Task 1, Fase D) — raiz + etapas ordenadas por
// createdAt asc. Reaproveita tarefasDoCaso(raizId) como está: o resultado é
// sempre [raiz, ...descendentes], raiz no índice 0 (antes de reordenar).
export async function GET(_request: NextRequest, { params }: { params: Promise<{ raizId: string }> }) {
  try {
    const tarefas = await tarefasDoCaso((await params).raizId);

    // Nota de precisão (brief da Task 1, passo 6): esta condição (0 ou 1
    // item) NÃO é idêntica à definição estrutural de raiz de caso em
    // lib/casos.ts (parentId===null + >=1 filho) — tarefasDoCaso(raizId) não
    // confere se o id recebido tem parentId===null, só se há filhos. Risco
    // baixo na prática: o único caminho de entrada real (link "ver etapas →"
    // em /metricas, Task 1 passo 8) sempre passa raizId vindos de
    // listarCasos(), que já filtra parentId===null.
    if (tarefas.length <= 1) {
      return NextResponse.json({ error: "objetivo não encontrado" }, { status: 404 });
    }

    const raiz = tarefas[0];
    // Etapas = o caso inteiro (raiz + descendentes), reordenado por
    // createdAt asc — mesma convenção de qtdTarefas/etapasConcluidas em
    // lib/casos.ts, que também contam a raiz.
    const etapas = [...tarefas].sort((a, b) => a.createdAt.getTime() - b.createdAt.getTime());

    return NextResponse.json({ raiz, etapas });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
