import { runJobVigiaWaiting } from "../lib/jobVigiaWaiting.ts";

const resultado = await runJobVigiaWaiting(new Date());
console.log(`job-vigia-waiting: ${resultado.status} (${resultado.reagendadas} reagendada(s))`);
process.exit(resultado.status === "alerta_falhou" ? 1 : 0);
