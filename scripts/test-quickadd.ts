import { ok, report } from "./test-helpers.ts";
import { parseQuickAdd } from "../lib/quickAdd.ts";

const HOJE = "2026-07-30"; // quinta

const r1 = parseQuickAdd("revisar contrato #financas @amanhã !04/08 ~90m", HOJE);
ok(r1.title === "revisar contrato", "título extraído sem os tokens");
ok(r1.workspace === "financas", "#workspace extraído");
ok(r1.plannedFor === "2026-07-31", "@amanhã resolvido para o dia seguinte");
ok(r1.deadline === "2026-08-04", "!04/08 interpretado como prazo fatal");
ok(r1.estimateMin === 90, "~90m interpretado como estimativa");

const r2 = parseQuickAdd("ligar pro cartório", HOJE);
ok(r2.title === "ligar pro cartório", "sem tokens, título é a frase inteira");
ok(r2.workspace === undefined, "sem #, workspace indefinido");

const r3 = parseQuickAdd("assinar procuração ~1h", HOJE);
ok(r3.estimateMin === 60, "~1h interpretado como 60 minutos");

const r4 = parseQuickAdd("ligar @segunda", HOJE);
ok(r4.plannedFor === "2026-08-03", "@segunda resolvido para próxima segunda-feira (forward)");

// Fix 7 (whole-branch review): "!DD/MM" always assumed `hoje`'s current
// year -- in December, "!05/01" resolved to ~11 months in the past instead
// of rolling over to the next year (same bug class that @quando already
// fixed with forwardDate).
const r5 = parseQuickAdd("entregar recurso !05/01", "2026-12-20");
ok(r5.deadline === "2027-01-05", "!05/01 com hoje=2026-12-20 rola para o próximo ano, não fica no passado");

// Common case (same year): the deadline hasn't passed yet within the
// current year, still resolves normally without rolling over.
const r6 = parseQuickAdd("entregar !04/08", HOJE);
ok(r6.deadline === "2026-08-04", "!04/08 com hoje=2026-07-30 (antes da data) permanece no ano corrente");

report();
