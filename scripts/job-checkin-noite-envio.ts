import { runJobCheckinNoiteEnvio } from "../lib/jobCheckinNoiteEnvio.ts";

const resultado = await runJobCheckinNoiteEnvio(new Date());
console.log(`job-checkin-noite-envio: ${resultado.status}`);
process.exit(resultado.status === "error" ? 1 : 0);
