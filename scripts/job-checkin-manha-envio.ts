import { runJobCheckinManhaEnvio } from "../lib/jobCheckinManhaEnvio.ts";

const resultado = await runJobCheckinManhaEnvio(new Date());
console.log(`job-checkin-manha-envio: ${resultado.status}`);
process.exit(resultado.status === "error" ? 1 : 0);
