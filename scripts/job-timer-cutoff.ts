import { runJobTimerCutoff } from "../lib/jobTimerCutoff.ts";

const resultado = await runJobTimerCutoff(Date.now());
console.log(`job-timer-cutoff: ${resultado.status} (${resultado.entradasCortadas} entrada(s) cortada(s))`);
process.exit(resultado.status === "error" ? 1 : 0);
