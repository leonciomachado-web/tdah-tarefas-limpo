import { runJobVerificarDigest } from "../lib/jobVerificarDigest.ts";

const resultado = await runJobVerificarDigest(new Date());
console.log(`job-verificar-digest: ${resultado.status}`);
process.exit(resultado.status === "alerta_falhou" ? 1 : 0);
