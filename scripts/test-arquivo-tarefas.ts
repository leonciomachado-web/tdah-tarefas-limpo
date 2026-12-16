// Arquivamento de concluídas antigas e WorkLog antigo (lib/arquivoTarefas.ts) num banco de teste.
// O banco de teste nasce do schema ATIVO (já com a coluna do contador, aplicada em 26/11/2026). O teste derruba a coluna
// para simular um banco sem a migration e a recria com o mesmo SQL de 20261126080100_add_goal_concluidas_arquivadas.
import { ok, report, resetTestDb } from "./test-helpers.ts";
import { mkdtempSync, mkdirSync, writeFileSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

resetTestDb("./prisma/tarefas.arquivo-test.db");

const lib = await import("../lib/arquivoTarefas.ts");
const { prisma } = await import("../lib/prisma.ts");
const { montarArvoreGoals } = await import("../lib/goals.ts");
const { runJobBackstop } = await import("../lib/jobBackstop.ts");

const DIA = 24 * 60 * 60 * 1000;
const agora = Date.UTC(2026, 10, 26, 22, 0, 0);
const ha = (dias: number) => new Date(agora - dias * DIA);
const dir = mkdtempSync(path.join(tmpdir(), "tarefas-arquivo-"));
const caminhoArquivo = path.join(dir, "arquivo-teste.db");

const goal = await prisma.goal.create({ data: { title: "Objetivo de teste" } });
const novaTask = (id: string, extra: Record<string, unknown> = {}) =>
  prisma.task.create({ data: { id, title: `tarefa ${id}`, workspace: "produtos", ...extra } as never });

// --- dados ---
await novaTask("T1", { status: "done", completedAt: ha(20), goalId: goal.id });
await prisma.taskEvento.createMany({ data: [{ taskId: "T1", campo: "status", valorAntigo: "todo", valorNovo: "done" }, { taskId: "T1", campo: "title", valorNovo: "x" }] });
await prisma.timeEntry.create({ data: { taskId: "T1", startedAt: ha(21), endedAt: ha(21), endReason: "executada" } });
await prisma.suggestion.create({ data: { taskId: "T1", kind: "priority", value: "alta", rationale: "r", status: "accepted", decidedAt: ha(21) } });
await novaTask("T2", { status: "done", completedAt: ha(10) });
await prisma.sessaoClaude.create({ data: { claudeSessionId: "sess-ligada-T2", taskId: "T2", tituloJanela: "j", cwd: "c" } });
await novaTask("T3", { status: "done", completedAt: ha(3) }); // recente
await novaTask("T4", { status: "todo", plannedFor: "2027-06-30", deadline: "2027-07-15" }); // aberta, futuro distante
await novaTask("T5", { status: "done", completedAt: ha(30) }); // pai de filha aberta
await novaTask("T6", { status: "todo", parentId: "T5" });
await novaTask("T7", { status: "done", completedAt: ha(30) }); // pai de filha concluída antiga
await novaTask("T8", { status: "done", completedAt: ha(25), parentId: "T7", goalId: goal.id });
await novaTask("T9", { status: "done", completedAt: ha(30) }); // tem dependente aberto
await novaTask("T10", { status: "todo", dependsOnId: "T9" });
await novaTask("T11", { status: "done", completedAt: ha(30) });
await prisma.suggestion.create({ data: { taskId: "T11", kind: "priority", value: "alta", rationale: "r", status: "pending" } });
await novaTask("T12", { status: "done", completedAt: ha(30) });
await prisma.timeEntry.create({ data: { taskId: "T12", startedAt: ha(1) } }); // timer aberto
await novaTask("T13", { status: "done", completedAt: ha(30), frequency: "daily", everyX: 1, startDate: "2026-01-01" }); // recorrente

await prisma.workLog.createMany({
  data: [
    { sessionId: "sess-velha-1", cwd: "c", summary: "velho 1", createdAt: ha(20), promptId: "p1" },
    { sessionId: "sess-velha-1", cwd: "c", summary: "velho 2", createdAt: ha(15) },
    { sessionId: "sess-velha-2", cwd: "c", summary: "velho 3", createdAt: ha(9) },
    { sessionId: "sess-nova", cwd: "c", summary: "novo 1", createdAt: ha(2) },
    { sessionId: "sess-nova", cwd: "c", summary: "novo 2", createdAt: ha(0.1) },
  ],
});

const contar = async () => ({ tasks: await prisma.task.count(), logs: await prisma.workLog.count() });
const antes = await contar();
const contadorDe = async (id: string) => Number(((await prisma.$queryRawUnsafe('SELECT "concluidasArquivadas" AS c FROM "Goal" WHERE id = ?', id)) as Array<{ c: number }>)[0].c);

// Desde 26/11/2026 a migration do contador está em prisma/migrations, então o banco de teste já nasce com a coluna.
// Para exercitar o caminho "banco sem a migration", derruba a coluna aqui (só neste banco de teste temporário).
if (await lib.temColunaContador()) {
  await prisma.$executeRawUnsafe('ALTER TABLE "Goal" DROP COLUMN "concluidasArquivadas"');
}
console.log("\n[sem a coluna do contador]");
ok(!(await lib.temColunaContador()), "banco sem a migration: temColunaContador é falso");
const plano0 = await lib.rodarArquivamento({ caminhoArquivo, agoraMs: agora, executar: false });
ok(plano0.executou === false && (await contar()).tasks === antes.tasks, "plano (sem --executar) não altera nada");
let recusou = false;
try {
  await lib.rodarArquivamento({ caminhoArquivo, agoraMs: agora, executar: true });
} catch (e) {
  recusou = e instanceof Error && e.message.includes("concluidasArquivadas");
}
ok(recusou && (await contar()).tasks === antes.tasks, "sem a coluna, executar recusa e não apaga nada");

// aplica a migration do contador (mesmo SQL do arquivo da migration)
await prisma.$executeRawUnsafe('ALTER TABLE "Goal" ADD COLUMN "concluidasArquivadas" INTEGER NOT NULL DEFAULT 0');
ok(await lib.temColunaContador(), "depois da migration: temColunaContador é verdadeiro");

console.log("\n[plano]");
const plano = await lib.planejar(agora);
const esperadas = ["T1", "T2", "T7", "T8"];
ok(JSON.stringify([...plano.taskIds].sort()) === JSON.stringify(esperadas), `candidatas = ${esperadas.join(",")} (recebido: ${[...plano.taskIds].sort().join(",")})`);
const motivo = (id: string) => plano.puladas.find((p) => p.id === id)?.motivo ?? "";
ok(motivo("T5").includes("T6"), "T5 (concluída, com filha aberta) fica: vínculo fora do lote");
ok(motivo("T9").includes("T10"), "T9 (concluída, com dependente aberto) fica");
ok(motivo("T11").includes("sugestão pendente"), "T11 (sugestão pendente) fica");
ok(motivo("T12").includes("timer aberto"), "T12 (timer aberto) fica");
ok(!plano.taskIds.includes("T3") && !plano.taskIds.includes("T4") && !plano.taskIds.includes("T13"), "recente, aberta (futuro distante) e recorrente não entram");
ok(plano.workLogs === 3, "3 WorkLog com mais de 7 dias");

console.log("\n[progresso do objetivo antes]");
const progresso = async (extraArq: number) => {
  const tarefas = await prisma.task.findMany({ where: { goalId: { not: null } }, select: { id: true, title: true, status: true, workspace: true } });
  const g = await prisma.goal.findUnique({ where: { id: goal.id } });
  const arv = montarArvoreGoals([{ ...g!, concluidasArquivadas: extraArq }], new Map([[goal.id, tarefas.map((t) => ({ ...t, criadaPorRotina: false }))]]));
  return { total: arv[0].totalTasks, feitas: arv[0].tasksConcluidas };
};
const antesProg = await progresso(0);
ok(antesProg.total === 2 && antesProg.feitas === 2, "antes: objetivo com 2 de 2 (T1 e T8, ambas concluídas)");

console.log("\n[execução]");
const rel = await lib.rodarArquivamento({ caminhoArquivo, agoraMs: agora, executar: true });
ok(rel.arquivadas === 4 && rel.mudaramDuranteARodada === 0, "4 tarefas arquivadas");
ok(rel.contadoresSomados === 2 && (await contadorDe(goal.id)) === 2, "contador do objetivo = 2 (T1 e T8 tinham objetivo)");
ok(rel.workLogsArquivados === 3, "3 WorkLog arquivados");
const depois = await contar();
ok(depois.tasks === antes.tasks - 4 && depois.logs === antes.logs - 3, "banco de execução perdeu exatamente 4 tarefas e 3 WorkLog");
const vivas = new Set((await prisma.task.findMany({ select: { id: true } })).map((t) => t.id));
ok(["T3", "T4", "T5", "T6", "T9", "T10", "T11", "T12", "T13"].every((i) => vivas.has(i)), "recentes, abertas, presas por vínculo e recorrentes continuam no banco de execução");
ok(!vivas.has("T1") && !vivas.has("T2") && !vivas.has("T7") && !vivas.has("T8"), "as 4 arquivadas saíram do banco de execução");
ok((await prisma.taskEvento.count({ where: { taskId: "T1" } })) === 0 && (await prisma.timeEntry.count({ where: { taskId: "T1" } })) === 0, "eventos e timers de T1 saíram junto (cascata)");
const aposProg = await progresso(await contadorDe(goal.id));
ok(aposProg.total === antesProg.total && aposProg.feitas === antesProg.feitas, `progresso do objetivo igual antes e depois (${aposProg.feitas} de ${aposProg.total})`);
const sessao = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: "sess-ligada-T2" } });
ok(sessao !== null && sessao.taskId === null, "a sessão ligada à T2 ficou sem tarefa (SetNull), sem erro");

console.log("\n[arquivo]");
const arq = lib.abrirArquivo(caminhoArquivo);
ok(lib.listarArquivadas(arq).length === 4, "o arquivo tem 4 tarefas");
ok(lib.listarArquivadas(arq, { busca: "T1" }).some((t) => t.id === "T1"), "busca por título acha a T1 no arquivo");
const nWl = Number((arq.prepare("SELECT COUNT(*) AS n FROM WorkLogArquivado").get() as { n: number }).n);
ok(nWl === 3, "o arquivo tem 3 WorkLog");

console.log("\n[repetir é seguro]");
const rel2 = await lib.rodarArquivamento({ caminhoArquivo, agoraMs: agora, executar: true });
ok(rel2.arquivadas === 0 && rel2.workLogsArquivados === 0 && (await contadorDe(goal.id)) === 2, "segunda rodada não arquiva nada nem mexe no contador");

console.log("\n[tarefa mudou durante a rodada]");
await novaTask("T14", { status: "done", completedAt: ha(40) });
await prisma.task.update({ where: { id: "T14" }, data: { status: "todo", completedAt: null } }); // reaberta
const r14 = await lib.arquivarTarefa(arq, "T14", agora);
ok(r14 === "mudou-durante-a-rodada" && (await prisma.task.findUnique({ where: { id: "T14" } })) !== null, "tarefa reaberta não é arquivada");
ok(lib.listarArquivadas(arq, { busca: "T14" }).length === 0, "e não deixa cópia no arquivo");

console.log("\n[restaurar]");
const r1 = await lib.restaurarTarefa(arq, "T1");
ok(r1.restaurada && (await prisma.task.findUnique({ where: { id: "T1" } })) !== null, "T1 voltou ao banco de execução");
ok((await prisma.taskEvento.count({ where: { taskId: "T1" } })) === 2 && (await prisma.timeEntry.count({ where: { taskId: "T1" } })) === 1 && (await prisma.suggestion.count({ where: { taskId: "T1" } })) === 1, "eventos, timer e sugestão de T1 voltaram");
ok((await prisma.task.findUnique({ where: { id: "T1" } }))!.completedAt?.getTime() === ha(20).getTime(), "datas voltam como datas (completedAt igual)");
ok((await contadorDe(goal.id)) === 1, "restaurar tira 1 do contador");
ok(lib.listarArquivadas(arq, { busca: "tarefa T1" }).every((t) => t.id !== "T1"), "T1 saiu do arquivo");
await lib.restaurarTarefa(arq, "T2");
const s2 = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: "sess-ligada-T2" } });
ok(s2?.taskId === "T2", "restaurar religa a sessão da T2");
ok((await contadorDe(goal.id)) === 1, "T2 não tinha objetivo: contador não muda");
const r8 = await lib.restaurarTarefa(arq, "T8");
ok(r8.vinculosLimpos.some((v) => v.startsWith("parentId=T7")) && (await prisma.task.findUnique({ where: { id: "T8" } }))!.parentId === null, "T8 volta sem o pai T7 (que segue arquivado): vínculo limpo, sem erro");
ok((await contadorDe(goal.id)) === 0, "contador volta a 0 depois de restaurar T1 e T8");
let erroRestaurada = false;
try {
  await lib.restaurarTarefa(arq, "T8");
} catch {
  erroRestaurada = true;
}
ok(erroRestaurada, "restaurar o que já foi restaurado dá erro claro");
let erroInexistente = false;
try {
  await lib.restaurarTarefa(arq, "nao-existe");
} catch {
  erroInexistente = true;
}
ok(erroInexistente, "restaurar id que não está no arquivo dá erro claro");

console.log("\n[backstop com WorkLog arquivado]");
const raiz = mkdtempSync(path.join(tmpdir(), "tarefas-backstop-arq-"));
const projeto = path.join(raiz, "E--work-teste");
mkdirSync(projeto, { recursive: true });
const velho = path.join(projeto, "sess-velha-1.jsonl");
writeFileSync(velho, JSON.stringify({ type: "user", cwd: "E:/work" }) + "\n");
const seteHoras = (agora - 7 * 60 * 60 * 1000) / 1000;
utimesSync(velho, seteHoras, seteHoras);
process.env.TAREFAS_ARQUIVO_DB = caminhoArquivo;
const b1 = await runJobBackstop(raiz, agora);
ok(b1.status === "ok" && b1.stubsGravados === 0, "sessão cujo WorkLog foi arquivado não ganha stub novo");
delete process.env.TAREFAS_ARQUIVO_DB;
const b2 = await runJobBackstop(raiz, agora + 60_000);
ok(b2.status === "ok" && b2.stubsGravados === 1, "sem o arquivo configurado, o comportamento antigo continua (1 stub)");

arq.close();
await prisma.$disconnect();
report();
