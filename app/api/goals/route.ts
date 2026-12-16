import { NextRequest, NextResponse } from "next/server";
import { listGoalsArvore, createGoal } from "@/lib/goals";

// Arvore de Goals com progresso calculado (design Goal/Roadmap §4) — todo
// o dado num GET só, sem filtro server-side de status: base pequena
// (single-user), a tela /roadmap filtra no cliente, mesmo espirito do
// GET /api/tasks?view=agenda.
export async function GET() {
  try {
    const goals = await listGoalsArvore();
    return NextResponse.json({ goals });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}

// Criacao manual de Goal, sem depender de proposta da IA (formulario "+
// novo Goal" da tela /roadmap). Decomposicao proposta pela IA continua
// indo por Suggestion/propose_plan (kind=newGoal), nunca por aqui.
export async function POST(request: NextRequest) {
  try {
    const body = await request.json();
    const goal = await createGoal(body);
    return NextResponse.json(goal, { status: 201 });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
