import { prisma, initPrisma } from "./prisma.ts";
import {
  assertValidEmailDigestConta,
  assertValidEmailDigestClassificacao,
  assertValidEmailDigestStatus,
  type EmailDigestConta,
  type EmailDigestClassificacao,
  type EmailDigestStatus,
} from "./validation.ts";

export interface EmailDigestItem {
  id: string;
  account: EmailDigestConta;
  messageId: string;
  remetente: string;
  assunto: string;
  recebidoEm: Date;
  classificacao: EmailDigestClassificacao;
  resumo: string;
  rascunhoId: string | null;
  status: EmailDigestStatus;
  createdAt: Date;
}

export interface ProporEmailDigestItemInput {
  account: string;
  messageId: string;
  remetente: string;
  assunto: string;
  recebidoEm: Date;
  classificacao: string;
  resumo: string;
  rascunhoId?: string;
}

// Upsert por [account, messageId]: se já existir uma linha (de uma execução
// anterior da rotina, pendente ou já revisada), NÃO sobrescreve nada, só
// devolve a linha existente. Evita duplicar o mesmo e-mail em execuções
// sucessivas (janela sem limite de data, design §4) e evita ressuscitar um
// item que o usuário já revisou (design §4, Step 5).
export async function proporEmailDigestItem(input: ProporEmailDigestItemInput): Promise<EmailDigestItem> {
  await initPrisma();
  const account = assertValidEmailDigestConta(input.account);
  const classificacao = assertValidEmailDigestClassificacao(input.classificacao);
  const resumo = input.resumo.trim();
  if (!resumo) throw new Error("resumo não pode ser vazio");
  const messageId = input.messageId.trim();
  if (!messageId) throw new Error("messageId não pode ser vazio");

  // Upsert atômico (não findUnique + create em duas chamadas separadas): sob
  // execução concorrente, duas chamadas com o mesmo [account, messageId] podem
  // intercalar entre o findUnique e o create, cada uma vendo "não existe" e
  // tentando criar sua própria linha. `update: {}` é um no-op proposital em
  // caso de conflito, preservando o mesmo contrato "nunca sobrescreve" acima,
  // só que numa única operação atômica no banco.
  // Cast: os campos account/classificacao/status do EmailDigestItem retornado
  // pelo Prisma vêm tipados como String (colunas sem enum nativo no schema
  // SQLite). Seguro aqui porque account/classificacao já foram validados em
  // runtime acima, e status é sempre "pendente" na criação (default do schema).
  return prisma.emailDigestItem.upsert({
    where: { account_messageId: { account, messageId } },
    update: {},
    create: {
      account,
      messageId,
      remetente: input.remetente,
      assunto: input.assunto,
      recebidoEm: input.recebidoEm,
      classificacao,
      resumo,
      rascunhoId: input.rascunhoId ?? null,
    },
  }) as Promise<EmailDigestItem>;
}

export interface ListEmailDigestItemsFilter {
  status?: EmailDigestStatus;
  /** Só itens com recebidoEm >= esta data (a rotina digestao-email usa janela de 8 dias). */
  recebidoDesde?: Date;
  /** Devolve só { account, messageId } (a lista completa passa de 400 mil caracteres). */
  somenteIds?: boolean;
}

export async function listEmailDigestItems(
  filter: ListEmailDigestItemsFilter & { somenteIds: true }
): Promise<Pick<EmailDigestItem, "account" | "messageId">[]>;
export async function listEmailDigestItems(filter?: ListEmailDigestItemsFilter): Promise<EmailDigestItem[]>;
export async function listEmailDigestItems(filter: ListEmailDigestItemsFilter = {}): Promise<unknown[]> {
  await initPrisma();
  const where: Record<string, unknown> = {};
  if (filter.status) where.status = assertValidEmailDigestStatus(filter.status);
  if (filter.recebidoDesde) {
    if (Number.isNaN(filter.recebidoDesde.getTime())) throw new Error("recebidoDesde inválido");
    where.recebidoEm = { gte: filter.recebidoDesde };
  }
  if (filter.somenteIds) {
    return prisma.emailDigestItem.findMany({
      where,
      select: { account: true, messageId: true },
      orderBy: { createdAt: "desc" },
    });
  }
  // Cast: same reason as the upsert above; account/classificacao/status are
  // plain String columns in the schema, data was already validated at write
  // time (proporEmailDigestItem / marcarEmailDigestItemRevisado).
  return prisma.emailDigestItem.findMany({ where, orderBy: { createdAt: "desc" } }) as Promise<EmailDigestItem[]>;
}

export async function marcarEmailDigestItemRevisado(id: string): Promise<EmailDigestItem> {
  await initPrisma();
  const existente = await prisma.emailDigestItem.findUnique({ where: { id } });
  if (!existente) throw new Error(`EmailDigestItem não encontrado: "${id}"`);
  // Cast: same reason as above; status is a plain String column, and this
  // function only ever writes the literal "revisado".
  return prisma.emailDigestItem.update({
    where: { id },
    data: { status: "revisado" },
  }) as Promise<EmailDigestItem>;
}
