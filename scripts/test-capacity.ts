import { ok, report } from "./test-helpers.ts";
import { capacidadeMin, cargaMin, percentualCarga, corDaCarga } from "../lib/capacity.ts";

const settings = { workStart: "09:00", workEnd: "18:00", lunchMin: 60, dayStartOffsetH: 0 };
ok(capacidadeMin(settings) === 480, "09:00-18:00 menos 60min de almoço = 480min (8h)");

const semJornada = { workStart: "09:00", workEnd: "13:00", lunchMin: 60, dayStartOffsetH: 0 };
ok(capacidadeMin(semJornada) === 180, "09:00-13:00 menos 60min = 180min");

ok(cargaMin([{ estimateMin: 30 }, { estimateMin: 90 }, { estimateMin: null }]) === 150, "estimateMin nulo conta como 30min (default de exibição)");

// §6.2: load(day) = Σ estimateMin of the day's FLOW items (no time set);
// items "with a time" (plannedTime) don't count toward load, they count
// toward capacity deduction (a time commitment); "waiting" items have their
// own lane and stay out of capacity too (§6.1, item 3 of the left lane).
ok(
  cargaMin([
    { estimateMin: 30, plannedTime: null, status: "todo" },
    { estimateMin: 90, plannedTime: "10:00", status: "todo" },
    { estimateMin: 60, plannedTime: null, status: "waiting" },
  ]) === 30,
  "cargaMin exclui itens com hora e itens waiting, só soma o fluxo do dia"
);

// §6.2: capacity(day) = workday - lunch - time-set commitments
ok(
  capacidadeMin(settings, [
    { estimateMin: 90, plannedTime: "10:00", status: "todo" },
    { estimateMin: 30, plannedTime: null, status: "todo" },
  ]) === 390,
  "capacidadeMin subtrai compromissos com hora (90min) da jornada (480min)"
);
ok(
  capacidadeMin(settings, [{ estimateMin: 60, plannedTime: "14:00", status: "waiting" }]) === 480,
  "compromisso com hora de tarefa waiting não deduz capacidade (waiting fica fora da capacidade)"
);
ok(
  capacidadeMin(settings, []) === 480,
  "sem tasksDoDia, capacidadeMin mantém compatibilidade (só jornada − almoço)"
);

// Overlapping time-set items take the shared minutes out of the day only once.
const comHora = (plannedTime: string, estimateMin: number | null, status = "todo") => ({ plannedTime, estimateMin, status });
ok(capacidadeMin(settings, [comHora("10:00", 60), comHora("10:00", 60)]) === 420, "duas reuniões no mesmo horário descontam 60min, não 120");
ok(capacidadeMin(settings, [comHora("10:00", 60), comHora("10:30", 60)]) === 390, "sobreposição parcial: 10:00-11:30 desconta 90min");
ok(capacidadeMin(settings, [comHora("10:30", 30), comHora("10:00", 120), comHora("11:00", 90)]) === 330, "uma dentro da outra e fora de ordem: 10:00-12:30 desconta 150min");
ok(capacidadeMin(settings, [comHora("10:00", 60), comHora("11:00", 60)]) === 360, "uma logo depois da outra não é sobreposição");
ok(capacidadeMin(settings, [comHora("10:00", null), comHora("10:00", 60)]) === 420, "sem estimativa vale 30min também na sobreposição");
ok(capacidadeMin(settings, [comHora("10:00", 60), comHora("10:00", 60, "waiting")]) === 420, "waiting não entra na sobreposição");

// All-day calendar event: a card for information, no load. A task of mine without estimate still counts 30min.
const diaInteiro = { plannedTime: null, estimateMin: null, status: "todo", externo: true };
ok(cargaMin([diaInteiro]) === 0, "evento de dia inteiro não soma carga");
ok(capacidadeMin(settings, [diaInteiro]) === 480, "evento de dia inteiro não muda a capacidade");
ok(cargaMin([diaInteiro, { plannedTime: null, estimateMin: null, status: "todo" }]) === 30, "tarefa sem estimativa segue contando 30min");

ok(percentualCarga(150, 480) < 80, "150/480 é < 80%");
ok(corDaCarga(percentualCarga(150, 480)) === "verde", "< 80% é verde");
ok(corDaCarga(85) === "ambar", "85% é âmbar");
ok(corDaCarga(96) === "vermelho", "96% é vermelho (>95%)");
ok(corDaCarga(80) === "ambar", "exatamente 80% já é âmbar (limiar inclusivo pelo lado de cima)");

report();
