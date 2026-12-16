import { runJobDigest } from "../lib/jobDigest.ts";

const resultado = await runJobDigest(new Date());
console.log(`job-digest: ${resultado.status}`);
process.exit(resultado.status === "error" ? 1 : 0);
