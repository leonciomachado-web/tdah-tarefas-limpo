import { ok, report } from "./test-helpers.ts";
import { gerarFeedIcs } from "../lib/icsFeed.ts";

const texto = gerarFeedIcs([
  { id: "t1", title: "Enviar relatório", workspace: "financas", deadline: "2026-08-10", deadlineTime: null },
  { id: "t2", title: "Reunião; com vírgula, teste", workspace: "musica", deadline: "2026-08-12", deadlineTime: "14:30" },
  { id: "t3", title: "sem deadline (não deveria aparecer)", workspace: "pessoal", deadline: null, deadlineTime: null },
]);

ok(texto.startsWith("BEGIN:VCALENDAR"), "começa com BEGIN:VCALENDAR");
ok(texto.trim().endsWith("END:VCALENDAR"), "termina com END:VCALENDAR");
ok(texto.includes("UID:t1@tarefas.local"), "UID usa o id real da Task — idempotente por construção");
ok(texto.includes("DTSTART;VALUE=DATE:20260810"), "tarefa sem deadlineTime vira evento de dia inteiro");
ok(texto.includes("DTSTART:20260812T143000"), "tarefa com deadlineTime vira evento com hora");
ok(texto.includes("SUMMARY:[financas] Enviar relatório"), "SUMMARY inclui o workspace entre colchetes");
ok(texto.includes("SUMMARY:[musica] Reunião\\; com vírgula\\, teste"), "escapa ; e , conforme RFC 5545");
ok(!texto.includes("t3"), "tarefa sem deadline não vira VEVENT");

report();
