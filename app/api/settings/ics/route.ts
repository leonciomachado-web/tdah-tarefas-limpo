import { NextRequest, NextResponse } from "next/server";
import { setIcsUrl } from "@/lib/icsCache";
import { prisma, initPrisma } from "@/lib/prisma";

// These handlers read live DB state but take no request input, so Next would prerender them
// at build time and serve that frozen snapshot from `next start`. Force per-request rendering.
export const dynamic = "force-dynamic";

export async function GET() {
  await initPrisma();
  const linha = await prisma.icsCacheExterno.findUnique({ where: { id: 1 } });
  return NextResponse.json({ url: linha?.url ?? null });
}

export async function PUT(request: NextRequest) {
  try {
    const body = await request.json();
    await setIcsUrl(body.url);
    return NextResponse.json({ ok: true });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
