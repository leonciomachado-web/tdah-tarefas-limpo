import { NextRequest, NextResponse } from "next/server";
import { acceptSuggestion, rejectSuggestion } from "@/lib/suggestions";

export async function PATCH(request: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  try {
    const body = await request.json();
    const resultado = body.accept === true ? await acceptSuggestion((await params).id) : await rejectSuggestion((await params).id);
    return NextResponse.json({ resultado });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
