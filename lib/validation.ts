import { z } from "zod";
import { WORKSPACES_CONFIG } from "./config.ts";

// Derived from WORKSPACES_CONFIG (lib/config.ts); the list itself (with
// each workspace's color) lives there, here we just extract the ids, to
// keep this API (WORKSPACES/Workspace/isValidWorkspace) the same for
// every existing consumer (API routes, MCP tools, tests, UI).
export type Workspace = (typeof WORKSPACES_CONFIG)[number]["id"];
// Cast to a non-empty tuple (not a generic array): WORKSPACES_CONFIG
// always has ≥1 item by construction, and mcp-server/index.ts needs
// exactly this shape for `z.enum(WORKSPACES)`.
export const WORKSPACES = WORKSPACES_CONFIG.map((w) => w.id) as unknown as readonly [
  Workspace,
  ...Workspace[],
];

export const STATUSES = ["todo", "doing", "waiting", "done"] as const;
export type Status = (typeof STATUSES)[number];

export const STATUS_CATEGORIA: Record<Status, "NOVA" | "EM_ANDAMENTO" | "BLOQUEADA" | "CONCLUIDA"> = {
  todo: "NOVA",
  doing: "EM_ANDAMENTO",
  waiting: "BLOQUEADA",
  done: "CONCLUIDA",
};

export const PRIORITIES = ["alta", "media", "baixa"] as const;
export type Priority = (typeof PRIORITIES)[number];
export function isValidPriority(value: string): value is Priority {
  return (PRIORITIES as readonly string[]).includes(value);
}

export const SUGGESTION_KINDS = [
  "plannedFor",
  "deadline",
  "dependsOn",
  "parent",
  "priority",
  "order",
  "breakdown",
  "newTask",
  "newGoal",
  "linkGoal",
] as const;
export type SuggestionKind = (typeof SUGGESTION_KINDS)[number];
export function isValidSuggestionKind(value: string): value is SuggestionKind {
  return (SUGGESTION_KINDS as readonly string[]).includes(value);
}

export const PERFIL_OBSERVACAO_ORIGENS = ["check-in-manha", "check-in-noite", "despejo-voz", "manual"] as const;
export type PerfilObservacaoOrigem = (typeof PERFIL_OBSERVACAO_ORIGENS)[number];
export function isValidPerfilObservacaoOrigem(value: string): value is PerfilObservacaoOrigem {
  return (PERFIL_OBSERVACAO_ORIGENS as readonly string[]).includes(value);
}
export function assertValidPerfilObservacaoOrigem(value: string): PerfilObservacaoOrigem {
  if (!isValidPerfilObservacaoOrigem(value)) {
    throw new Error(`origem inválida: "${value}". Use um de: ${PERFIL_OBSERVACAO_ORIGENS.join(", ")}`);
  }
  return value;
}

export const EMAIL_DIGEST_CONTAS = ["trabalho", "pessoal"] as const;
export type EmailDigestConta = (typeof EMAIL_DIGEST_CONTAS)[number];
export function isValidEmailDigestConta(value: string): value is EmailDigestConta {
  return (EMAIL_DIGEST_CONTAS as readonly string[]).includes(value);
}
export function assertValidEmailDigestConta(value: string): EmailDigestConta {
  if (!isValidEmailDigestConta(value)) {
    throw new Error(`conta inválida: "${value}". Use um de: ${EMAIL_DIGEST_CONTAS.join(", ")}`);
  }
  return value;
}

export const EMAIL_DIGEST_CLASSIFICACOES = ["responder", "ignorar"] as const;
export type EmailDigestClassificacao = (typeof EMAIL_DIGEST_CLASSIFICACOES)[number];
export function isValidEmailDigestClassificacao(value: string): value is EmailDigestClassificacao {
  return (EMAIL_DIGEST_CLASSIFICACOES as readonly string[]).includes(value);
}
export function assertValidEmailDigestClassificacao(value: string): EmailDigestClassificacao {
  if (!isValidEmailDigestClassificacao(value)) {
    throw new Error(`classificação inválida: "${value}". Use um de: ${EMAIL_DIGEST_CLASSIFICACOES.join(", ")}`);
  }
  return value;
}

export const EMAIL_DIGEST_STATUSES = ["pendente", "revisado"] as const;
export type EmailDigestStatus = (typeof EMAIL_DIGEST_STATUSES)[number];
export function isValidEmailDigestStatus(value: string): value is EmailDigestStatus {
  return (EMAIL_DIGEST_STATUSES as readonly string[]).includes(value);
}
export function assertValidEmailDigestStatus(value: string): EmailDigestStatus {
  if (!isValidEmailDigestStatus(value)) {
    throw new Error(`status inválido: "${value}". Use um de: ${EMAIL_DIGEST_STATUSES.join(", ")}`);
  }
  return value;
}

export const SUGGESTION_STATUSES = ["pending", "accepted", "rejected", "stale"] as const;
export type SuggestionStatus = (typeof SUGGESTION_STATUSES)[number];

export const WORKLOG_SOURCES = ["stop-hook", "backstop", "manual"] as const;
export type WorkLogSource = (typeof WORKLOG_SOURCES)[number];

// Origin of a TaskEvento (audit trail): "ui" is the direct panel/PATCH by
// the user (including an accepted suggestion, since they decide by
// clicking Accept); "mcp" is an MCP tool called by an agent; "auto" is the
// system's one deliberate exception (Goal/Roadmap design §3, decided
// 2026-08-26): the revisar-goals routine creates a Task directly, with no
// Suggestion, and needs a trail distinct from "mcp" so the UI can show the
// auto-creation badge. Typed (not a free string) to catch a typo at
// compile time, not at runtime.
export const EVENTO_ORIGENS = ["ui", "mcp", "auto"] as const;
export type EventoOrigem = (typeof EVENTO_ORIGENS)[number];

export function isValidWorkspace(value: string): value is Workspace {
  return (WORKSPACES as readonly string[]).includes(value);
}

export function isValidStatus(value: string): value is Status {
  return (STATUSES as readonly string[]).includes(value);
}

export function assertValidWorkspace(value: string): Workspace {
  if (!isValidWorkspace(value)) {
    throw new Error(`workspace inválido: "${value}". Use um de: ${WORKSPACES.join(", ")}`);
  }
  return value;
}

// A recurring task shows up on a day through its rule (shouldDo), never
// through plannedFor (design §3.1/§7.1).
export function assertRecorrenteSemPlannedFor(frequency: unknown, plannedFor: unknown): void {
  if (frequency != null && plannedFor != null) {
    throw new Error("tarefa recorrente não aceita plannedFor: o dia vem da regra de recorrência");
  }
}

export function assertValidStatus(value: string): Status {
  if (!isValidStatus(value)) {
    throw new Error(`status inválido: "${value}". Use um de: ${STATUSES.join(", ")}`);
  }
  return value;
}

// Goal's own vocabulary, distinct from Task's vocabulary (STATUSES above):
// "concluido"/"arquivado" don't exist on Task, and "todo"/"doing"/
// "waiting"/"done" don't make sense for a long-term goal.
export const GOAL_STATUSES = ["ativo", "pausado", "concluido", "arquivado"] as const;
export type GoalStatus = (typeof GOAL_STATUSES)[number];
export function isValidGoalStatus(value: string): value is GoalStatus {
  return (GOAL_STATUSES as readonly string[]).includes(value);
}
export function assertValidGoalStatus(value: string): GoalStatus {
  if (!isValidGoalStatus(value)) {
    throw new Error(`status de Goal inválido: "${value}". Use um de: ${GOAL_STATUSES.join(", ")}`);
  }
  return value;
}

// Reasons a TimeEntry can end. Decided 2026-08-05 (design §7.4): naming
// from proposal B. "corte_automatico" is the SILENT 6h cutoff; there's no
// "auto_capped"/"stale_reaped" (proposal A, rejected entirely).
export const TIME_ENTRY_END_REASONS = ["executada", "adiada", "corte_automatico"] as const;
export type EndReason = (typeof TIME_ENTRY_END_REASONS)[number];
export function isValidEndReason(value: string): value is EndReason {
  return (TIME_ENTRY_END_REASONS as readonly string[]).includes(value);
}

// States of a SessaoClaude (Phase 6, sessions dashboard, design §3.3).
// "indeterminada" is an explicit "don't know": level-A liveness (PID +
// bootAt) may fail to decide, and the panel needs a state for that
// instead of guessing open or closed. "fechada" deliberately doesn't
// exist; the domain vocabulary is "encerrada" (see TimeEntry.endReason).
export const ESTADOS_SESSAO = ["aberta", "aberta_parada", "encerrada", "indeterminada"] as const;
export type EstadoSessao = (typeof ESTADOS_SESSAO)[number];
export function isValidEstadoSessao(value: string): value is EstadoSessao {
  return (ESTADOS_SESSAO as readonly string[]).includes(value);
}

// Consumption goals for the sessions dashboard (Phase 6, design §7.3,
// Task 8): a non-negative finite number, OR an explicit `null` to CLEAR
// the goal; that's how the user turns the progress bar off (design §7.3:
// null never becomes 0 or a "suggested" default). `.optional()` on the
// PATCH body schema (below) only decides whether the KEY can be missing
// (absent field = don't touch); if present, the value is always one of
// these two cases, never a string, NaN, or Infinity. Negative is
// rejected (400) by `.nonnegative()`, the brief's only hard requirement;
// zero is accepted on purpose (the brief asks for a "positive float",
// but the only binding rule is "negative rejects", so zero isn't
// treated as a special case here).
const metaCustoUsdSchema = z.number().finite().nonnegative().nullable();
const metaTokensSchema = z.number().int().nonnegative().nullable();

export const patchMetasSchema = z.object({
  metaCusto5hUsd: metaCustoUsdSchema.optional(),
  metaCusto7dUsd: metaCustoUsdSchema.optional(),
  metaTokens5h: metaTokensSchema.optional(),
});
export type PatchMetasInput = z.infer<typeof patchMetasSchema>;

export const patchPerfilTdahSchema = z.object({
  diagnosticos: z.string().nullable().optional(),
  gatilhos: z.string().nullable().optional(),
  regulacao: z.string().nullable().optional(),
});
export type PatchPerfilTdahInput = z.infer<typeof patchPerfilTdahSchema>;

export const patchEmailDigestItemSchema = z.object({
  status: z.literal("revisado"),
});
export type PatchEmailDigestItemInput = z.infer<typeof patchEmailDigestItemSchema>;
