import { runJobCheckinManhaLeitura } from "../lib/jobCheckinManhaLeitura.ts";

const resultado = await runJobCheckinManhaLeitura(new Date());
console.log(`job-checkin-manha-leitura: ${resultado.status}`);
process.exit(resultado.status === "error" ? 1 : 0);
