import { runJobBackstop } from "../lib/jobBackstop.ts";

const RAIZ_PROJECTS = process.env.TAREFAS_CLAUDE_PROJECTS_DIR || "E:\\work\\_sistema\\claude-home\\Projects";

const resultado = await runJobBackstop(RAIZ_PROJECTS, Date.now());
console.log(`job-backstop: ${resultado.status} (${resultado.stubsGravados} stub(s))`);
process.exit(resultado.status === "error" ? 1 : 0);
