import { NextResponse } from "next/server";
import { listEmailDigestItems } from "@/lib/emailDigest";

export const dynamic = "force-dynamic";

export async function GET() {
  const itens = await listEmailDigestItems({ status: "pendente" });
  return NextResponse.json({ itens });
}
