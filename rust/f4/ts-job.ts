// Projeto Rust, F4: o lado TS da conferência. Roda o job com o relógio fixo
// (agora_ms) e imprime a mesma linha do scripts/job-<nome>.ts.
//   ts-job.ts timer-cutoff <agora_ms>
//   ts-job.ts backstop <agora_ms> <raiz_projects>
//   ts-job.ts verificar-digest <agora_ms>
//   ts-job.ts sessoes-varredura <agora_ms>
//   ts-job.ts vigia-waiting <agora_ms>
//   ts-job.ts checkin-manha-envio|checkin-manha-leitura <agora_ms>
//   ts-job.ts checkin-noite-envio|checkin-noite-fechamento <agora_ms>
//   ts-job.ts digest <agora_ms>
//   ts-job.ts verificar-schema <agora_ms>
import { runJobTimerCutoff } from "../../lib/jobTimerCutoff.ts";
import { runJobBackstop } from "../../lib/jobBackstop.ts";
import { runJobVerificarDigest } from "../../lib/jobVerificarDigest.ts";
import { runJobSessoesVarredura } from "../../lib/jobSessoesVarredura.ts";
import { runJobVigiaWaiting } from "../../lib/jobVigiaWaiting.ts";
import { runJobCheckinManhaEnvio } from "../../lib/jobCheckinManhaEnvio.ts";
import { runJobCheckinManhaLeitura } from "../../lib/jobCheckinManhaLeitura.ts";
import { runJobCheckinNoiteEnvio } from "../../lib/jobCheckinNoiteEnvio.ts";
import { runJobCheckinNoiteFechamento } from "../../lib/jobCheckinNoiteFechamento.ts";
import { runJobDigest } from "../../lib/jobDigest.ts";
import { runJobVerificarSchema } from "../../lib/jobVerificarSchema.ts";

const [nome, agoraTxt, raizProjects] = process.argv.slice(2);
const agora = Number(agoraTxt);
if (!Number.isFinite(agora)) {
  console.error("uso: ts-job.ts timer-cutoff|backstop|verificar-digest|sessoes-varredura|vigia-waiting|checkin-manha-envio|checkin-manha-leitura|checkin-noite-envio|checkin-noite-fechamento <agora_ms> [raiz_projects]");
  process.exit(2);
}
if (nome === "timer-cutoff") {
  const r = await runJobTimerCutoff(agora);
  console.log(`job-timer-cutoff: ${r.status} (${r.entradasCortadas} entrada(s) cortada(s))`);
  process.exit(r.status === "error" ? 1 : 0);
} else if (nome === "backstop" && raizProjects) {
  const r = await runJobBackstop(raizProjects, agora);
  console.log(`job-backstop: ${r.status} (${r.stubsGravados} stub(s))`);
  process.exit(r.status === "error" ? 1 : 0);
} else if (nome === "verificar-digest") {
  const r = await runJobVerificarDigest(new Date(agora));
  console.log(`job-verificar-digest: ${r.status}`);
  process.exit(r.status === "alerta_falhou" ? 1 : 0);
} else if (nome === "verificar-schema") {
  const r = await runJobVerificarSchema(new Date(agora));
  console.log(`job-verificar-schema: ${r.status}`);
  process.exit(r.status === "alerta_falhou" ? 1 : 0);
} else if (nome === "vigia-waiting") {
  const r = await runJobVigiaWaiting(new Date(agora));
  console.log(`job-vigia-waiting: ${r.status} (${r.reagendadas} reagendada(s))`);
  process.exit(r.status === "alerta_falhou" ? 1 : 0);
} else if (nome === "checkin-manha-envio" || nome === "checkin-manha-leitura") {
  const job = nome === "checkin-manha-envio" ? runJobCheckinManhaEnvio : runJobCheckinManhaLeitura;
  const r = await job(new Date(agora));
  console.log(`job-${nome}: ${r.status}`);
  process.exit(r.status === "error" ? 1 : 0);
} else if (nome === "checkin-noite-envio" || nome === "checkin-noite-fechamento") {
  const job = nome === "checkin-noite-envio" ? runJobCheckinNoiteEnvio : runJobCheckinNoiteFechamento;
  const r = await job(new Date(agora));
  console.log(`job-${nome}: ${r.status}`);
  process.exit(r.status === "error" ? 1 : 0);
} else if (nome === "digest") {
  const r = await runJobDigest(new Date(agora));
  console.log(`job-digest: ${r.status}`);
  process.exit(r.status === "error" ? 1 : 0);
} else if (nome === "sessoes-varredura") {
  const r = await runJobSessoesVarredura(new Date(agora));
  console.log(`job-sessoes-varredura: ${r.status} (${r.avisadas} aviso(s))`);
  process.exit(r.status === "alerta_falhou" ? 1 : 0);
} else {
  console.error("uso: ts-job.ts timer-cutoff|backstop|verificar-digest|sessoes-varredura|vigia-waiting|checkin-manha-envio|checkin-manha-leitura|checkin-noite-envio|checkin-noite-fechamento <agora_ms> [raiz_projects]");
  process.exit(2);
}
