// Escreve os casos .ics do porte (janela fixa: 2026-08-01 a 2026-08-31).
import { writeFileSync } from "node:fs";
const ev = (linhas, uid = "a@t") => ["BEGIN:VEVENT", `UID:${uid}`, ...linhas, "END:VEVENT"];
const cal = (...evs) => ["BEGIN:VCALENDAR", "VERSION:2.0", ...evs.flat(), "END:VCALENDAR", ""].join("\r\n");
const base = ["SUMMARY:Base", "DTSTART:20260803T140000Z", "DTEND:20260803T150000Z"];
const semanal = [...base, "RRULE:FREQ=WEEKLY;COUNT=4"];
const mudado = ["SUMMARY:Movido", "RECURRENCE-ID:20260810T140000Z", "DTSTART:20260811T160000Z", "DTEND:20260811T170000Z"];
const um = (...l) => cal(ev(l));
const casos = {
  simples: um(...base),
  semanal: um(...semanal),
  until: um(...base, "RRULE:FREQ=DAILY;UNTIL=20260807T140000Z"),
  byday: um(...base, "RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=7"),
  mensal_byday: um(...base, "RRULE:FREQ=MONTHLY;BYDAY=2TU"),
  count_cruza_janela: um("SUMMARY:C", "DTSTART:20260720T120000Z", "DTEND:20260720T130000Z", "RRULE:FREQ=WEEKLY;COUNT=5"),
  tzid_iana: um("SUMMARY:NY", "DTSTART;TZID=America/New_York:20260803T090000", "DTEND;TZID=America/New_York:20260803T100000"),
  tzid_windows: um("SUMMARY:W", "DTSTART;TZID=E. South America Standard Time:20260803T090000", "DTEND;TZID=E. South America Standard Time:20260803T100000"),
  tzid_horario_verao: um("SUMMARY:DST", "DTSTART;TZID=America/New_York:20261026T090000", "DTEND;TZID=America/New_York:20261026T100000", "RRULE:FREQ=WEEKLY;COUNT=3"),
  tzid_horario_verao_agosto: um("SUMMARY:DST2", "DTSTART;TZID=America/New_York:20260302T090000", "DTEND;TZID=America/New_York:20260302T100000", "RRULE:FREQ=WEEKLY;BYDAY=MO"),
  flutuante: um("SUMMARY:F", "DTSTART:20260803T090000", "DTEND:20260803T100000"),
  dia_inteiro: um("SUMMARY:D", "DTSTART;VALUE=DATE:20260803", "DTEND;VALUE=DATE:20260804"),
  dia_inteiro_recorrente: um("SUMMARY:DR", "DTSTART;VALUE=DATE:20260803", "RRULE:FREQ=WEEKLY;COUNT=3"),
  sem_dtend: um("SUMMARY:S", "DTSTART:20260803T140000Z"),
  sem_dtend_recorrente: um("SUMMARY:SR", "DTSTART:20260803T140000Z", "RRULE:FREQ=DAILY;COUNT=2"),
  duration: um("SUMMARY:Du", "DTSTART:20260803T140000Z", "DURATION:PT2H15M"),
  exdate: um(...semanal, "EXDATE:20260810T140000Z"),
  recorrencia_depois: cal(ev(semanal), ev(mudado)),
  recorrencia_antes: cal(ev(mudado), ev(semanal)),
  escapes: um(String.raw`SUMMARY:a\, b\; c\\ d\n e`, "DTSTART:20260803T140000Z"),
  summary_parametro: um("SUMMARY;LANGUAGE=pt-BR:Com parametro", "DTSTART:20260803T140000Z"),
  sem_summary: um("DTSTART:20260803T140000Z"),
  linha_dobrada: um("SUMMARY:Linha mui", " to longa", "DTSTART:20260803T140000Z"),
  fim_da_janela: um("SUMMARY:Fim", "DTSTART:20260901T025930Z"),
  uid_numerico: cal(ev(["SUMMARY:texto", "DTSTART:20260803T140000Z"], "z@t"), ev(["SUMMARY:dez", "DTSTART:20260803T140000Z"], "10"), ev(["SUMMARY:dois", "DTSTART:20260803T140000Z"], "2")),
  uid_repetido: cal(ev(["SUMMARY:um", "DTSTART:20260803T140000Z"]), ev(["SUMMARY:outro", "DTSTART:20260804T140000Z"])),
  recorrencia_cancelada: cal(ev(semanal), ev([...mudado, "STATUS:CANCELLED"])),
  cancelado_simples: cal(ev([...base, "STATUS:CANCELLED"], "x@t"), ev(["SUMMARY:vivo", "DTSTART:20260804T140000Z"], "v@t")),
  cancelado_serie: um(...semanal, "STATUS:CANCELLED"),
  cancelado_uid_repetido: cal(ev(base), ev([...base, "STATUS:CANCELLED"])),
  data_quebrada: cal(ev(base, "1@t"), ev(["SUMMARY:ruim", "DTSTART:abc"], "r@t"), ev(["SUMMARY:bom", "DTSTART:20260804T140000Z"], "b@t")),
  regra_quebrada: cal(ev(base, "1@t"), ev(["SUMMARY:ruim", "DTSTART:20260803T140000Z", "RRULE:FREQ=XYZ"], "r@t"), ev(["SUMMARY:bom", "DTSTART:20260804T140000Z"], "b@t")),
};
for (const [nome, texto] of Object.entries(casos)) writeFileSync(new URL(`./casos/${nome}.ics`, import.meta.url), texto);
console.log(Object.keys(casos).length, "casos");
