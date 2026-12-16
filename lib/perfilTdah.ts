import { prisma, initPrisma } from "./prisma.ts";
import { assertValidPerfilObservacaoOrigem, type PerfilObservacaoOrigem } from "./validation.ts";

export interface PerfilTdah {
  diagnosticos: string | null;
  gatilhos: string | null;
  regulacao: string | null;
}

export async function getPerfilTdah(): Promise<PerfilTdah> {
  await initPrisma();
  return prisma.perfilTdah.upsert({
    where: { id: 1 },
    update: {},
    create: { id: 1 },
  });
}

export async function updatePerfilTdah(partial: Partial<PerfilTdah>): Promise<PerfilTdah> {
  await initPrisma();
  return prisma.perfilTdah.upsert({
    where: { id: 1 },
    update: partial,
    create: { id: 1, ...partial },
  });
}

export interface PerfilObservacao {
  id: string;
  texto: string;
  origem: PerfilObservacaoOrigem;
  createdAt: Date;
}

export async function registrarObservacao(texto: string, origem: PerfilObservacaoOrigem): Promise<PerfilObservacao> {
  await initPrisma();
  assertValidPerfilObservacaoOrigem(origem);
  const textoLimpo = texto.trim();
  if (!textoLimpo) throw new Error("texto da observação não pode ser vazio");
  // Cast: the `origem` column in the Prisma/SQLite schema is a plain
  // String (no native enum), so the client returns origem: string. Safe
  // because we just validated `origem` at runtime above.
  return prisma.perfilObservacao.create({ data: { texto: textoLimpo, origem } }) as Promise<PerfilObservacao>;
}

export interface ListObservacoesFilter {
  origem?: PerfilObservacaoOrigem;
  desde?: Date;
}

export async function listObservacoes(filter: ListObservacoesFilter = {}): Promise<PerfilObservacao[]> {
  await initPrisma();
  const where: Record<string, unknown> = {};
  if (filter.origem) where.origem = assertValidPerfilObservacaoOrigem(filter.origem);
  if (filter.desde) where.createdAt = { gte: filter.desde };
  // Cast: same reason as create above; the origem column is a plain
  // String in the schema, data was already validated at runtime on write
  // (registrarObservacao).
  return prisma.perfilObservacao.findMany({ where, orderBy: { createdAt: "desc" } }) as Promise<PerfilObservacao[]>;
}
