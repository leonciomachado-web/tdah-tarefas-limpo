import { prisma, initPrisma } from "./prisma.ts";

export interface Settings {
  workStart: string;
  workEnd: string;
  lunchMin: number;
  dayStartOffsetH: number;
  // Consumption goals for the sessions dashboard (Phase 6, design §4.1/§7.3).
  // Null means "no goal defined": never replaced by 0 nor by a "suggested"
  // default, neither here nor in getSettings/updateSettings. Nullable, not
  // optional: a read via Prisma never produces `undefined` for a nullable
  // column, only `null`, so this type should never accept "field missing".
  // Functions that only need the 3 workday fields (e.g. capacidadeMin in
  // lib/capacity.ts) should declare Pick<Settings, ...> instead of the
  // whole Settings, instead of forcing test literals to fill in these 3 fields.
  metaCusto5hUsd: number | null;
  metaCusto7dUsd: number | null;
  metaTokens5h: number | null;
}

export async function getSettings(): Promise<Settings> {
  await initPrisma();
  return prisma.settings.upsert({
    where: { id: 1 },
    update: {},
    create: { id: 1 },
  });
}

export async function updateSettings(partial: Partial<Settings>): Promise<Settings> {
  await initPrisma();
  return prisma.settings.upsert({
    where: { id: 1 },
    update: partial,
    create: { id: 1, ...partial },
  });
}
