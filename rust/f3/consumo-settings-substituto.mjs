// Substituto de lib/settings.ts no lado TS do conferir-transcripts.mjs (subfatia 3): o
// janelasDeConsumo le as metas daqui, sem Prisma e sem banco. A operacao `metas` troca o valor.
export async function getSettings() {
  return globalThis.__metasConsumo ?? { metaCusto5hUsd: null, metaCusto7dUsd: null, metaTokens5h: null };
}
