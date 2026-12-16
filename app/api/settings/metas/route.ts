import { NextRequest, NextResponse } from "next/server";
import { getSettings, updateSettings, type Settings } from "@/lib/settings";
import { origemAutorizadaNaRota } from "@/lib/originGuard";
import { patchMetasSchema } from "@/lib/validation";

// GET aqui so escapa do cache estatico do Next hoje porque PATCH no mesmo
// arquivo forca o segmento inteiro pra dinamico (achado Minor da revisao
// da Task 8) -- protecao incidental, some se GET/PATCH forem separados um
// dia. Explicito pelo mesmo motivo de app/api/sessoes/route.ts: metas
// precisam refletir a ultima escrita, nunca uma foto do build.
export const dynamic = "force-dynamic";

function metasResponse(settings: Pick<Settings, "metaCusto5hUsd" | "metaCusto7dUsd" | "metaTokens5h">) {
  return {
    metaCusto5hUsd: settings.metaCusto5hUsd,
    metaCusto7dUsd: settings.metaCusto7dUsd,
    metaTokens5h: settings.metaTokens5h,
  };
}

export async function GET() {
  const settings = await getSettings();
  return NextResponse.json(metasResponse(settings));
}

// Rota MUTAVEL (design §7.3): passa por origemAutorizadaNaRota, mesmo padrao
// de defesa em profundidade de abrir-claude/route.ts. `server.mjs` ja tem o
// gate por cima pra todo metodo mutavel, isto aqui nao depende dele continuar
// no lugar.
export async function PATCH(request: NextRequest) {
  let body: unknown;
  try {
    body = await request.json();
  } catch {
    return NextResponse.json({ error: "corpo da requisição não é JSON válido" }, { status: 400 });
  }

  // Zod (lib/validation.ts): numero nao-negativo finito OU `null` explicito
  // (limpa a meta, design §7.3, nunca vira 0 silencioso). Negativo rejeita
  // com 400 (regra binding do brief). Validacao de entrada e leitura pura,
  // sem efeito colateral, entao roda ANTES do gate de origem, no mesmo
  // espirito de abrir-claude/route.ts: so o que de fato MUTA (updateSettings,
  // abaixo) precisa estar atras do gate.
  const parsed = patchMetasSchema.safeParse(body);
  if (!parsed.success) {
    return NextResponse.json(
      { error: parsed.error.issues.map((i) => `${i.path.join(".")}: ${i.message}`).join("; ") },
      { status: 400 }
    );
  }

  if (!origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))) {
    return NextResponse.json({ error: "origem não confiável" }, { status: 403 });
  }

  const settings = await updateSettings(parsed.data);
  return NextResponse.json(metasResponse(settings));
}
