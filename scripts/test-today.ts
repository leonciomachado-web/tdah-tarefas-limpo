import { ok, report } from "./test-helpers.ts";
import { todayCivilDate, isOverdue, isDueToday, belongsInHoje, validarJanelaAgenda } from "../lib/today.ts";

ok(/^\d{4}-\d{2}-\d{2}$/.test(todayCivilDate()), "todayCivilDate() tem formato YYYY-MM-DD");

const FIXED_TODAY = "2026-07-22";

ok(isDueToday("2026-07-22", FIXED_TODAY), "isDueToday: mesma data é hoje");
ok(!isDueToday("2026-07-21", FIXED_TODAY), "isDueToday: data passada não é hoje");

ok(isOverdue("2026-07-21", FIXED_TODAY), "isOverdue: data passada está atrasada");
ok(!isOverdue("2026-07-22", FIXED_TODAY), "isOverdue: hoje não é atrasada");
ok(!isOverdue("2026-07-23", FIXED_TODAY), "isOverdue: data futura não é atrasada");

ok(
  belongsInHoje({ plannedFor: "2026-07-22", status: "todo" }, FIXED_TODAY),
  "belongsInHoje: plannedFor = hoje entra"
);
ok(
  belongsInHoje({ plannedFor: "2026-07-20", status: "todo" }, FIXED_TODAY),
  "belongsInHoje: plannedFor atrasada entra"
);
ok(
  !belongsInHoje({ plannedFor: "2026-07-25", status: "todo" }, FIXED_TODAY),
  "belongsInHoje: plannedFor futura NÃO entra"
);
ok(
  belongsInHoje({ plannedFor: null, status: "doing" }, FIXED_TODAY),
  "belongsInHoje: sem plannedFor mas status doing entra"
);
ok(
  !belongsInHoje({ plannedFor: null, status: "todo" }, FIXED_TODAY),
  "belongsInHoje: sem plannedFor e status todo NÃO entra"
);

// validarJanelaAgenda (30/11/2026): entrada que travava o servidor.
const lanca = (f: () => unknown) => { try { f(); return false; } catch { return true; } };
ok(!lanca(() => validarJanelaAgenda("2026-12-01", "2026-12-07")), "validarJanelaAgenda: semana normal passa");
ok(!lanca(() => validarJanelaAgenda("2026-12-01", "2026-12-01")), "validarJanelaAgenda: um dia passa");
ok(!lanca(() => validarJanelaAgenda("2026-01-01", "2026-12-31")), "validarJanelaAgenda: 365 dias passa");
ok(lanca(() => validarJanelaAgenda("2026-12-01", "👍")), "validarJanelaAgenda: to com emoji (travava o servidor) é recusado");
ok(lanca(() => validarJanelaAgenda("0001-01-01", "9999-12-31")), "validarJanelaAgenda: janela enorme é recusada");
ok(lanca(() => validarJanelaAgenda("2026-12-07", "2026-12-01")), "validarJanelaAgenda: to antes de from é recusado");
ok(lanca(() => validarJanelaAgenda("2026-02-30", "2026-03-02")), "validarJanelaAgenda: data inexistente é recusada");
ok(lanca(() => validarJanelaAgenda(null, "2026-12-01")), "validarJanelaAgenda: from ausente é recusado");
ok(lanca(() => validarJanelaAgenda("2026-12-1", "2026-12-07")), "validarJanelaAgenda: formato sem zero é recusado");

report();
