import { ok, report } from "./test-helpers.ts";
import { shouldDo, proximasOcorrencias, regraDeTask, type RegraRecorrencia } from "../lib/recurrence.ts";

// daily, everyX=1: every day starting from the anchor
const diaria: RegraRecorrencia = { frequency: "daily", everyX: 1, startDate: "2026-08-01" };
ok(!shouldDo("2026-07-31", diaria), "antes da âncora não é devido");
ok(shouldDo("2026-08-01", diaria), "no dia da âncora é devido");
ok(shouldDo("2026-08-05", diaria), "todo dia depois da âncora é devido (everyX=1)");

// daily, everyX=3: every 3 days
const aCada3Dias: RegraRecorrencia = { frequency: "daily", everyX: 3, startDate: "2026-08-01" };
ok(shouldDo("2026-08-01", aCada3Dias), "dia 0 é devido");
ok(!shouldDo("2026-08-02", aCada3Dias), "dia 1 não é devido");
ok(!shouldDo("2026-08-03", aCada3Dias), "dia 2 não é devido");
ok(shouldDo("2026-08-04", aCada3Dias), "dia 3 é devido (múltiplo de 3)");

// weekly, repeatDays Mon/Wed/Fri, everyX=1
const semanalTerca: RegraRecorrencia = {
  frequency: "weekly",
  everyX: 1,
  startDate: "2026-08-03", // segunda-feira
  repeatDays: ["seg", "qua", "sex"],
};
ok(shouldDo("2026-08-03", semanalTerca), "segunda (na lista) é devida");
ok(!shouldDo("2026-08-04", semanalTerca), "terça (fora da lista) não é devida");
ok(shouldDo("2026-08-05", semanalTerca), "quarta (na lista) é devida");
ok(shouldDo("2026-08-10", semanalTerca), "segunda da semana seguinte é devida");

// weekly, everyX=2 (biweekly, only on even weeks counted from the anchor)
const quinzenal: RegraRecorrencia = {
  frequency: "weekly",
  everyX: 2,
  startDate: "2026-08-03", // segunda, semana 0
  repeatDays: ["seg"],
};
ok(shouldDo("2026-08-03", quinzenal), "semana 0 (âncora) é devida");
ok(!shouldDo("2026-08-10", quinzenal), "semana 1 não é devida (everyX=2)");
ok(shouldDo("2026-08-17", quinzenal), "semana 2 é devida");

// monthly: same day of the month, every N months
const mensal: RegraRecorrencia = { frequency: "monthly", everyX: 1, startDate: "2026-08-15" };
ok(shouldDo("2026-08-15", mensal), "mês da âncora, mesmo dia, é devido");
ok(!shouldDo("2026-08-16", mensal), "um dia depois não é devido");
ok(shouldDo("2026-09-15", mensal), "mês seguinte, mesmo dia, é devido");
ok(!shouldDo("2026-04-30", { ...mensal, startDate: "2026-01-31" }), "dia 31 num mês sem dia 31 nunca é devido (sem rollover)");

// yearly
const anual: RegraRecorrencia = { frequency: "yearly", everyX: 1, startDate: "2026-03-10" };
ok(shouldDo("2026-03-10", anual), "ano da âncora é devido");
ok(shouldDo("2027-03-10", anual), "ano seguinte, mesmo dia/mês, é devido");
ok(!shouldDo("2027-03-11", anual), "um dia depois não é devido");

// proximasOcorrencias
const proximas = proximasOcorrencias(diaria, "2026-08-01", 3);
ok(
  proximas.length === 3 && proximas[0] === "2026-08-01" && proximas[2] === "2026-08-03",
  "proximasOcorrencias devolve N datas a partir de aPartirDe, na ordem"
);

// regraDeTask
ok(
  regraDeTask({ frequency: null, everyX: null, startDate: null, repeatDays: null }) === null,
  "regraDeTask devolve null para tarefa comum (frequency null)"
);
const regra = regraDeTask({ frequency: "weekly", everyX: 1, startDate: "2026-08-03", repeatDays: '["seg","qua"]' });
ok(
  regra !== null && regra.frequency === "weekly" && Array.isArray(regra.repeatDays) && regra.repeatDays!.length === 2,
  "regraDeTask parseia repeatDays de JSON"
);

report();
