import { NextRequest, NextResponse } from "next/server";
import { updateGoal } from "@/lib/goals";

// Muda o status de um Goal (botao "Concluir objetivo" da tela /roadmap).
// Corpo: { status: "ativo" | "pausado" | "concluido" | "arquivado" }. So o status passa por
// aqui; titulo, descricao e pai continuam fora da rota de proposito. updateGoal valida o
// status e grava completedAt (data ao concluir, nulo ao reabrir).
export async function PATCH(request: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  try {
    const body = await request.json();
    if (typeof body?.status !== "string") throw new Error("status e obrigatorio");
    const goal = await updateGoal((await params).id, { status: body.status });
    return NextResponse.json({ goal });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
