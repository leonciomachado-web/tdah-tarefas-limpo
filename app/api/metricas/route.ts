import { NextRequest, NextResponse } from "next/server";
import { listarCasos } from "@/lib/casos";

// These handlers read live DB state but take no request input, so Next would prerender them
// at build time and serve that frozen snapshot from `next start`. Force per-request rendering.
export const dynamic = "force-dynamic";

export async function GET(_request: NextRequest) {
  try {
    const casos = await listarCasos();

    // Sort by tempoDecorridoMs descending, with null values sorted last
    casos.sort((a, b) => {
      const aMs = a.tempoDecorridoMs;
      const bMs = b.tempoDecorridoMs;

      // Both null: maintain current order
      if (aMs === null && bMs === null) return 0;

      // a is null, b is not: a goes last
      if (aMs === null) return 1;

      // b is null, a is not: b goes last
      if (bMs === null) return -1;

      // Both have values: sort descending
      return bMs - aMs;
    });

    return NextResponse.json({ casos });
  } catch (err) {
    return NextResponse.json({ error: (err as Error).message }, { status: 400 });
  }
}
