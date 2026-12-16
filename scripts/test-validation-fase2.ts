import { ok, report } from "./test-helpers.ts";
import {
  STATUSES,
  STATUS_CATEGORIA,
  PRIORITIES,
  SUGGESTION_KINDS,
  isValidPriority,
  isValidSuggestionKind,
} from "../lib/validation.ts";

ok(STATUSES.includes("waiting"), "STATUSES inclui waiting");
ok(STATUS_CATEGORIA.todo === "NOVA", "categoria de todo é NOVA");
ok(STATUS_CATEGORIA.doing === "EM_ANDAMENTO", "categoria de doing é EM_ANDAMENTO");
ok(STATUS_CATEGORIA.waiting === "BLOQUEADA", "categoria de waiting é BLOQUEADA");
ok(STATUS_CATEGORIA.done === "CONCLUIDA", "categoria de done é CONCLUIDA");

ok(isValidPriority("alta") && isValidPriority("media") && isValidPriority("baixa"), "prioridades válidas aceitas");
ok(!isValidPriority("urgente"), "prioridade fora da lista rejeitada");

ok(
  SUGGESTION_KINDS.includes("plannedFor") &&
    SUGGESTION_KINDS.includes("deadline") &&
    SUGGESTION_KINDS.includes("dependsOn") &&
    SUGGESTION_KINDS.includes("parent") &&
    SUGGESTION_KINDS.includes("priority") &&
    SUGGESTION_KINDS.includes("order") &&
    SUGGESTION_KINDS.includes("breakdown"),
  "SUGGESTION_KINDS tem os 7 tipos do design"
);
ok(isValidSuggestionKind("breakdown"), "isValidSuggestionKind aceita breakdown");
ok(!isValidSuggestionKind("gamificacao"), "isValidSuggestionKind rejeita valor fora da lista");

report();
