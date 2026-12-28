import { NextRequest, NextResponse } from "next/server";
import { listEventos } from "@/lib/tasks";

export async function GET(request: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  try {
    const eventos = await listEventos((await params).id);
    return NextResponse.json({ eventos });
  } catch (err) {
    // Leitura pura (findMany) — qualquer erro aqui é falha de servidor
    // (DB/conexão), nunca entrada inválida do cliente; 500 genérico, sem
    // vazar detalhe interno (stack/driver) no corpo da resposta.
    console.error("GET /api/tasks/[id]/eventos falhou:", err);
    return NextResponse.json({ error: "Não foi possível carregar o histórico." }, { status: 500 });
  }
}
