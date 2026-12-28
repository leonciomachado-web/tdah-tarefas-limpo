import { NextRequest, NextResponse } from "next/server";
import { updateTask, completeTask, adiarTask } from "@/lib/tasks";
import { marcarOcorrencia } from "@/lib/ocorrencias";

export async function PATCH(request: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  try {
    const body = await request.json();
    if (body.ocorrencia) {
      const ocorrencia = await marcarOcorrencia((await params).id, body.ocorrencia.date, body.ocorrencia.completed);
      return NextResponse.json({ ocorrencia });
    }
    if (body.adiar === true) {
      const task = await adiarTask((await params).id);
      return NextResponse.json({ task });
    }
    const task = body.complete === true ? await completeTask((await params).id) : await updateTask((await params).id, body);
    return NextResponse.json({ task });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
