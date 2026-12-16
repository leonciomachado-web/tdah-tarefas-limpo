import { runJobCheckinNoiteFechamento } from "../lib/jobCheckinNoiteFechamento.ts";

const resultado = await runJobCheckinNoiteFechamento(new Date());
console.log(`job-checkin-noite-fechamento: ${resultado.status}`);
process.exit(resultado.status === "error" ? 1 : 0);
