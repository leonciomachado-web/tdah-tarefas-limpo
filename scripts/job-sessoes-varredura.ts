import { runJobSessoesVarredura } from "../lib/jobSessoesVarredura.ts";

const resultado = await runJobSessoesVarredura(new Date());
console.log(`job-sessoes-varredura: ${resultado.status} (${resultado.avisadas} aviso(s))`);
process.exit(resultado.status === "alerta_falhou" ? 1 : 0);
