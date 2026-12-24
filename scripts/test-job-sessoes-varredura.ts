import { ok, report, resetTestDb } from "./test-helpers.ts";
import type { PendenteAprovacao } from "../lib/sessoes.ts";

resetTestDb("./prisma/tarefas.job-sessoes-varredura-test.db");

const { runJobSessoesVarredura, chaveAprovacao } = await import("../lib/jobSessoesVarredura.ts");
const { prisma, initPrisma } = await import("../lib/prisma.ts");
await initPrisma();

process.env.NTFY_URL = "https://ntfy.example.com";
let chamadas = 0;
let falhar = false;
let ultimoCorpo = "";
globalThis.fetch = (async (_url: unknown, init?: RequestInit) => {
  chamadas++;
  ultimoCorpo = String(init?.body ?? "");
  return { ok: !falhar, status: falhar ? 503 : 200 } as Response;
}) as typeof fetch;

function sessao(id: string, desde: Date | null): PendenteAprovacao[] {
  return desde ? [{ claudeSessionId: id, desde, mensagem: "Claude precisa da sua permissao", cwd: "E:/x" }] : [];
}
const agora = new Date("2026-11-13T12:00:00Z");
const t1 = new Date("2026-11-13T11:55:00Z");
const t2 = new Date("2026-11-13T11:59:00Z");
let lista: PendenteAprovacao[] = [];
const deps = { listar: async () => lista };

lista = sessao("s1", null);
let r = await runJobSessoesVarredura(agora, deps);
ok(r.status === "ok" && chamadas === 0, "ninguem aguardando: sem ntfy");
ok((await prisma.jobRun.count()) === 0, "ninguem aguardando: nao grava JobRun (sem ruido por minuto)");

lista = sessao("s1", t1);
r = await runJobSessoesVarredura(agora, deps);
ok(r.status === "avisou" && r.avisadas === 1 && chamadas === 1, "entrou em aguardando: 1 ntfy");
ok(!ultimoCorpo.includes("E:/x") && !ultimoCorpo.includes("s1"), "push nao vaza pasta nem id da sessao (topico de leitura anonima)");
ok(JSON.parse(ultimoCorpo).topic === "tarefas-prazo-fatal" && JSON.parse(ultimoCorpo).priority === 4, "push vai ao topico do celular, prioridade 4 (nao dispara o alarme)");

r = await runJobSessoesVarredura(agora, deps);
ok(r.status === "ok" && chamadas === 1, "continua aguardando no minuto seguinte: nao repete o aviso");

lista = sessao("s1", t2);
r = await runJobSessoesVarredura(agora, deps);
ok(r.avisadas === 1 && chamadas === 2, "novo pedido de permissao (desde mudou): avisa de novo");

lista = [...sessao("s1", t2), ...sessao("s2", t1)];
r = await runJobSessoesVarredura(agora, deps);
ok(r.avisadas === 1 && chamadas === 3, "so a sessao nova entra no aviso");

falhar = true;
lista = sessao("s3", t1);
r = await runJobSessoesVarredura(agora, deps);
ok(r.status === "alerta_falhou", "ntfy falhou: alerta_falhou");
const erro = await prisma.jobRun.findFirst({ where: { jobName: "sessoes-varredura", status: "error" } });
ok(erro !== null, "ntfy falhou: JobRun error gravado");
falhar = false;
r = await runJobSessoesVarredura(agora, deps);
ok(r.avisadas === 1, "apos a falha, o proximo minuto tenta de novo (nao marcou como avisada)");

ok(chaveAprovacao({ claudeSessionId: "a", desde: t1 }) === `a@${t1.toISOString()}`, "chave = sessionId@desde");

report();
