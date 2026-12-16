import { runJobDespejoVoz } from "../lib/jobDespejoVoz.ts";

const resultado = await runJobDespejoVoz(new Date());
console.log(
  `job-despejo-voz: ${resultado.status} (${resultado.transcritos} transcrito(s), ${resultado.falharam} falharam)`
);
process.exit(resultado.status === "error" ? 1 : 0);
