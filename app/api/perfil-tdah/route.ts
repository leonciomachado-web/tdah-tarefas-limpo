import { NextRequest, NextResponse } from "next/server";
import { getPerfilTdah, updatePerfilTdah, type PerfilTdah } from "@/lib/perfilTdah";
import { origemAutorizadaNaRota } from "@/lib/originGuard";
import { patchPerfilTdahSchema } from "@/lib/validation";

// GET/PATCH in the same file forces the segment to be dynamic (same finding
// as app/api/settings/metas/route.ts) — explicit on purpose, not incidental.
export const dynamic = "force-dynamic";

function perfilResponse(perfil: PerfilTdah) {
  return {
    diagnosticos: perfil.diagnosticos,
    gatilhos: perfil.gatilhos,
    regulacao: perfil.regulacao,
  };
}

export async function GET() {
  const perfil = await getPerfilTdah();
  return NextResponse.json(perfilResponse(perfil));
}

// Validation (a pure read) runs before the origin gate, same pattern as
// app/api/settings/metas/route.ts: only the actual write (updatePerfilTdah)
// needs to sit behind the gate.
export async function PATCH(request: NextRequest) {
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "request body is not valid JSON" }, { status: 400 });
  }

  const parsed = patchPerfilTdahSchema.safeParse(body);
  if (!parsed.success) {
    return NextResponse.json(
      { error: parsed.error.issues.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ") },
      { status: 400 }
    );
  }

  if (!origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))) {
    return NextResponse.json({ error: "untrusted origin" }, { status: 403 });
  }

  const perfil = await updatePerfilTdah(parsed.data);
  return NextResponse.json(perfilResponse(perfil));
}
