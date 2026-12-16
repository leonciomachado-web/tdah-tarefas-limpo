import { NextResponse } from "next/server";
import { listWorkLogsBySession } from "@/lib/worklog";

// These handlers read live DB state but take no request input, so Next would prerender them
// at build time and serve that frozen snapshot from `next start`. Force per-request rendering.
export const dynamic = "force-dynamic";

export async function GET() {
  const sessoes = await listWorkLogsBySession();
  return NextResponse.json({ sessoes });
}
