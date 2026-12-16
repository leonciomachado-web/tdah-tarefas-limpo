import { NextResponse } from "next/server";
import { listAlertasNaoResolvidos } from "@/lib/jobrun";

// These handlers read live DB state but take no request input, so Next would prerender them
// at build time and serve that frozen snapshot from `next start`. Force per-request rendering.
export const dynamic = "force-dynamic";

export async function GET() {
  const runs = await listAlertasNaoResolvidos();
  const alertas = runs.map((r) => ({ jobName: r.jobName, scheduledFor: r.scheduledFor, detail: r.detail }));
  return NextResponse.json({ alertas });
}
