import { ok, report } from "./test-helpers.ts";
import { GOAL_STATUSES, isValidGoalStatus, EVENTO_ORIGENS } from "../lib/validation.ts";

ok(GOAL_STATUSES.length === 4, "exatamente 4 status de Goal");
ok(isValidGoalStatus("ativo"), "ativo existe");
ok(isValidGoalStatus("pausado"), "pausado existe");
ok(isValidGoalStatus("concluido"), "concluido existe");
ok(isValidGoalStatus("arquivado"), "arquivado existe");
ok(!isValidGoalStatus("done"), "REJEITA 'done': vocabulario de Task, nao de Goal");
ok((EVENTO_ORIGENS as readonly string[]).includes("auto"), "EVENTO_ORIGENS ganha 'auto' (rotina revisar-goals)");
report();
