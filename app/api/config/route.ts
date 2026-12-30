import { NextResponse } from "next/server";
import { emailsDasContas } from "@/lib/contasEmail";

export const dynamic = "force-dynamic";

// Mesmo corpo de `rust/tarefas-api/src/config.rs`.
export async function GET() {
  return NextResponse.json({ contas: emailsDasContas() });
}
