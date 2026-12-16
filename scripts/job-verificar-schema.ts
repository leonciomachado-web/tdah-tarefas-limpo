import { runJobVerificarSchema } from "../lib/jobVerificarSchema.ts";

const resultado = await runJobVerificarSchema(new Date());
console.log(`job-verificar-schema: ${resultado.status}`);
process.exit(resultado.status === "alerta_falhou" ? 1 : 0);
