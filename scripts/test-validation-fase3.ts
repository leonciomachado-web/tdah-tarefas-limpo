import { ok, report } from "./test-helpers.ts";
import { TIME_ENTRY_END_REASONS, isValidEndReason } from "../lib/validation.ts";

ok(TIME_ENTRY_END_REASONS.length === 3, "exatamente 3 motivos de encerramento (decisão do usuário 05/08)");
ok(TIME_ENTRY_END_REASONS.includes("executada"), "motivo executada existe");
ok(TIME_ENTRY_END_REASONS.includes("adiada"), "motivo adiada existe");
ok(TIME_ENTRY_END_REASONS.includes("corte_automatico"), "motivo corte_automatico existe");
ok(isValidEndReason("corte_automatico"), "isValidEndReason aceita corte_automatico");
ok(!isValidEndReason("auto_capped"), "isValidEndReason REJEITA auto_capped (nomenclatura da proposta A, rejeitada)");
ok(!isValidEndReason("stale_reaped"), "isValidEndReason REJEITA stale_reaped (proposta A, rejeitada)");

report();
