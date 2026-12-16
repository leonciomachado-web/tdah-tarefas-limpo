import { NextResponse } from "next/server";
import { listTasks } from "@/lib/tasks";
import { gerarFeedIcs } from "@/lib/icsFeed";

// These handlers read live DB state but take no request input, so Next would prerender them
// at build time and serve that frozen snapshot from `next start`. Force per-request rendering.
export const dynamic = "force-dynamic";

export async function GET() {
  const todas = await listTasks({});
  const comDeadline = todas.filter((t) => t.deadline !== null && t.status !== "done");
  const corpo = gerarFeedIcs(comDeadline);
  return new NextResponse(corpo, {
    status: 200,
    headers: { "Content-Type": "text/calendar; charset=utf-8" },
  });
}
