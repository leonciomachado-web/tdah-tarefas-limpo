import { NextRequest, NextResponse } from "next/server";
import { marcarEmailDigestItemRevisado } from "@/lib/emailDigest";
import { origemAutorizadaNaRota } from "@/lib/originGuard";
import { patchEmailDigestItemSchema } from "@/lib/validation";

export const dynamic = "force-dynamic";

export async function PATCH(request: NextRequest, { params }: { params: Promise<{ id: string }> }) {
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "request body is not valid JSON" }, { status: 400 });
  }

  const parsed = patchEmailDigestItemSchema.safeParse(body);
  if (!parsed.success) {
    return NextResponse.json(
      { error: parsed.error.issues.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ") },
      { status: 400 }
    );
  }

  if (!origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))) {
    return NextResponse.json({ error: "untrusted origin" }, { status: 403 });
  }

  try {
    const item = await marcarEmailDigestItemRevisado((await params).id);
    return NextResponse.json(item);
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    // marcarEmailDigestItemRevisado só lança essa mensagem exata quando o id
    // não existe (lib/emailDigest.ts); qualquer outro erro (ex.: falha de
    // banco/IO) não é "não encontrado" e não deve ser relatado como 404.
    const naoEncontrado = err instanceof Error && err.message.includes("não encontrado");
    return NextResponse.json({ error: message }, { status: naoEncontrado ? 404 : 500 });
  }
}
