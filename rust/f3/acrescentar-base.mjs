// Projeto Rust, F3: acrescenta ao base.db FICTÍCIO as linhas que as rotas
// portadas precisam para ter cobertura no `app record`. Aditivo e idempotente
// (ids fixos, INSERT OR IGNORE): NÃO troca os ids do semear-banco.ts, então os
// cenários da F2 e os casos já gravados continuam valendo. Depois de recriar o
// base.db pelo semeador, rode este script e grave de novo.
//
// Datas em 2099: `listAlertasNaoResolvidos` olha os últimos 2 dias a partir de
// agora; linhas no futuro ficam sempre dentro da janela, e a gravação não
// envelhece.
import { DatabaseSync } from "node:sqlite";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const db = new DatabaseSync(path.join(aqui, "..", "f0", "base.db"));
const ms = (iso) => Date.parse(iso);

// JobRun: cada job exercita um ramo de listAlertasNaoResolvidos.
const jobRuns = [
  // digest: erro superado por um ok posterior -> sem alerta.
  ["cjobficticio0000000000001", "digest", "2099-01-01", "2099-01-01T10:00:00.000Z", "2099-01-01T10:01:00.000Z", "error", "falha fictícia do digest"],
  ["cjobficticio0000000000002", "digest", "2099-01-01", "2099-01-01T11:00:00.000Z", "2099-01-01T11:01:00.000Z", "ok", null],
  // backstop: ok antes, erro depois -> alerta (detail com aspas e acento).
  ["cjobficticio0000000000003", "backstop", "2099-01-01", "2099-01-01T09:00:00.000Z", null, "ok", null],
  ["cjobficticio0000000000004", "backstop", "2099-01-01", "2099-01-01T12:00:00.000Z", "2099-01-01T12:00:05.000Z", "error", "ntfy \"fora\" do ar — fictício"],
  // verificacao: dois erros e um skipped_stale -> alerta com o erro MAIS RECENTE, detail nulo.
  ["cjobficticio0000000000005", "verificacao", "2099-01-02", "2099-01-02T08:00:00.000Z", null, "error", "primeiro erro fictício"],
  ["cjobficticio0000000000006", "verificacao", "2099-01-02", "2099-01-02T09:00:00.000Z", null, "error", null],
  ["cjobficticio0000000000007", "verificacao", "2099-01-02", "2099-01-02T10:00:00.000Z", null, "skipped_stale", null],
  // timer-cutoff: erro antigo (fora da janela) e ok recente -> sem alerta.
  ["cjobficticio0000000000008", "timer-cutoff", "2020-01-01", "2020-01-01T10:00:00.000Z", null, "error", "erro antigo fictício"],
  ["cjobficticio0000000000009", "timer-cutoff", "2099-01-03", "2099-01-03T10:00:00.000Z", null, "ok", null],
];
const ins = db.prepare(
  `INSERT OR IGNORE INTO "JobRun" ("id","jobName","scheduledFor","startedAt","finishedAt","status","detail") VALUES (?,?,?,?,?,?,?)`,
);
let novos = 0;
for (const [id, job, dia, ini, fim, status, detail] of jobRuns) {
  novos += Number(ins.run(id, job, dia, ms(ini), fim ? ms(fim) : null, status, detail).changes);
}
// WorkLog (fatia 3): um 2º turno, mais novo, da sessão fictícia 1. O agrupamento
// de listWorkLogsBySession segue a ordem createdAt desc: a sessão 1 passa a vir
// primeiro, com 2 turnos (o mais novo antes), e a sessão 2 depois.
const insLog = db.prepare(
  `INSERT OR IGNORE INTO "WorkLog" ("id","sessionId","promptId","cwd","workspace","summary","source","createdAt","promotedTaskId") VALUES (?,?,?,?,?,?,?,?,?)`,
);
let logs = 0;
logs += Number(insLog.run("clogficticio0000000000001", "00000000-0000-4000-8000-000000000001", "prompt-ficticio-1",
  "E:\\exemplo\\produtos", "produtos", "Turno fictício \"mais novo\" — com acento", "stop-hook", ms("2099-01-01T10:00:00.000Z"), null).changes);

// EmailDigestItem (fatia 3): o GET lista só "pendente", createdAt desc.
const insEmail = db.prepare(
  `INSERT OR IGNORE INTO "EmailDigestItem" ("id","account","messageId","remetente","assunto","recebidoEm","classificacao","resumo","rascunhoId","status","createdAt") VALUES (?,?,?,?,?,?,?,?,?,?,?)`,
);
const emails = [
  ["cmailficticio000000000001", "trabalho", "msg-ficticia-1", "Remetente Fictício <a@exemplo.invalid>", "Assunto fictício 1", "2099-01-01T08:00:00.000Z", "responder", "Resumo fictício 1", "rascunho-ficticio-1", "pendente", "2099-01-01T09:00:00.000Z"],
  ["cmailficticio000000000002", "pessoal", "msg-ficticia-2", "Outro Fictício <b@exemplo.invalid>", "Assunto \"fictício\" 2", "2099-01-02T08:00:00.000Z", "ignorar", "Resumo fictício 2", null, "pendente", "2099-01-02T09:00:00.000Z"],
  ["cmailficticio000000000003", "trabalho", "msg-ficticia-3", "Revisado Fictício <c@exemplo.invalid>", "Assunto fictício 3", "2099-01-03T08:00:00.000Z", "responder", "Resumo fictício 3", null, "revisado", "2099-01-03T09:00:00.000Z"],
];
let novosEmails = 0;
for (const [id, conta, msg, rem, ass, rec, cls, res, rasc, st, cri] of emails) {
  novosEmails += Number(insEmail.run(id, conta, msg, rem, ass, ms(rec), cls, res, rasc, st, ms(cri)).changes);
}

// Suggestion (fatia 4): um ramo de listSuggestions por linha. A tarefa de referência é a 1ª
// do semeador (id fixo); a obsoleta tem createdAt ANTES do updatedAt dela.
const tarefaRef = "cmx3cbynj0007mkiohrvk2x8l";
const insSug = db.prepare(
  `INSERT OR IGNORE INTO "Suggestion" ("id","taskId","kind","value","rationale","batchId","status","createdAt","decidedAt") VALUES (?,?,?,?,?,?,?,?,?)`,
);
const sugestoes = [
  // pendente obsoleta: a tarefa mudou depois -> fora da lista de pendentes.
  ["csugficticio0000000000001", tarefaRef, "plannedFor", "{\"plannedFor\":\"2099-01-05\"}", "Obsoleta fictícia", null, "pending", "2000-01-01T00:00:00.000Z", null],
  // pendente válida, com aspas e acento no texto.
  ["csugficticio0000000000002", tarefaRef, "deadline", "{\"deadline\":\"2099-02-01\"}", "Prazo \"fictício\" — com acento", "lote-ficticio-1", "pending", "2099-01-01T00:00:00.000Z", null],
  ["csugficticio0000000000003", tarefaRef, "parent", "{\"parentId\":null}", "Aceita fictícia", null, "accepted", "2099-01-02T00:00:00.000Z", "2099-01-03T00:00:00.000Z"],
  ["csugficticio0000000000004", null, "newTask", "{\"title\":\"Nova fictícia\"}", "Rejeitada fictícia", null, "rejected", "2099-01-04T00:00:00.000Z", "2099-01-05T00:00:00.000Z"],
  ["csugficticio0000000000005", tarefaRef, "deadline", "{\"deadline\":\"2099-03-01\"}", "Rejeitada da tarefa", null, "rejected", "2099-01-06T00:00:00.000Z", "2099-01-07T00:00:00.000Z"],
];
let novasSug = 0;
for (const [id, task, kind, value, rat, lote, st, cri, dec] of sugestoes) {
  novasSug += Number(insSug.run(id, task, kind, value, rat, lote, st, ms(cri), dec ? ms(dec) : null).changes);
}

// Task (fatia 5, objetivos/[raizId]): uma árvore fictícia. A filha A é MAIS VELHA que a
// raiz (a ordenação por createdAt põe A antes da raiz); a filha B e a neta C têm o MESMO
// createdAt (o sort estável mantém B, nível 1, antes de C, nível 2). X e Y apontam uma
// para a outra (ciclo de parentId): a guarda de visitadas encerra a busca com [X, Y].
const insTask = db.prepare(
  `INSERT OR IGNORE INTO "Task" ("id","title","workspace","status","order","createdAt","updatedAt","parentId") VALUES (?,?,?,?,?,?,?,?)`,
);
const casoR = "ccasoficticio000000000001";
const casoA = "ccasoficticio000000000002";
const casoX = "ccasoficticio000000000005";
const casoY = "ccasoficticio000000000006";
const tarefasCaso = [
  [casoR, "Caso fictício \"raiz\" — com acento", "financas", "todo", "2099-01-10T00:00:00.000Z", null],
  [casoA, "Etapa fictícia A (mais velha que a raiz)", "financas", "done", "2099-01-05T00:00:00.000Z", casoR],
  ["ccasoficticio000000000003", "Etapa fictícia B", "financas", "todo", "2099-01-12T00:00:00.000Z", casoR],
  ["ccasoficticio000000000004", "Neta fictícia C (empate com B)", "financas", "todo", "2099-01-12T00:00:00.000Z", casoA],
  [casoX, "Ciclo fictício X", "pessoal", "todo", "2099-01-20T00:00:00.000Z", null],
  [casoY, "Ciclo fictício Y", "pessoal", "todo", "2099-01-21T00:00:00.000Z", casoX],
];
let novasTasks = 0;
for (const [id, titulo, ws, st, cri, pai] of tarefasCaso) {
  novasTasks += Number(insTask.run(id, titulo, ws, st, 0, ms(cri), ms(cri), pai).changes);
}
// A chave estrangeira não deixa X nascer apontando para Y, que ainda não existe: fecha o ciclo depois.
db.prepare(`UPDATE "Task" SET "parentId" = ? WHERE "id" = ?`).run(casoY, casoX);

// Fatia 6 (metricas): casos com cadeia dependsOnId. P (título no padrão do radar) tem a
// cadeia P -> P1 -> P2, toda concluída: entregueAt = completedAt de P2; TimeEntry fechada
// em P1 e aberta em P2 (o tempo ativo soma só a fechada; comecouAnalise = a menor). Q tem
// cadeia mais curta (tempo decorrido menor: vem depois de P). W tem ciclo de dependsOnId
// (W -> W1 -> W): a busca para em W, que está concluída.
const insTask2 = db.prepare(
  `INSERT OR IGNORE INTO "Task" ("id","title","workspace","status","order","createdAt","updatedAt","completedAt","parentId","dependsOnId") VALUES (?,?,?,?,?,?,?,?,?,?)`,
);
const casosMetricas = [
  ["ccasoficticio000000000007", "Entrada — revisar pedido: OS 123/2099 (Cliente Fictício)", "done", "2099-02-01T00:00:00.000Z", "2099-02-01T05:00:00.000Z", null, null],
  ["ccasoficticio000000000008", "Analisar fictício P1", "done", "2099-02-02T00:00:00.000Z", "2099-02-03T00:00:00.000Z", "ccasoficticio000000000007", "ccasoficticio000000000007"],
  ["ccasoficticio000000000009", "Entregar fictício P2", "done", "2099-02-04T00:00:00.000Z", "2099-02-10T12:00:00.000Z", "ccasoficticio000000000007", "ccasoficticio000000000008"],
  ["ccasoficticio000000000010", "Caso fictício Q: sem parênteses", "todo", "2099-03-01T00:00:00.000Z", null, null, null],
  ["ccasoficticio000000000011", "Entregar fictício Q1", "done", "2099-03-02T00:00:00.000Z", "2099-03-03T00:00:00.000Z", "ccasoficticio000000000010", "ccasoficticio000000000010"],
  ["ccasoficticio000000000012", "Caso fictício W: ciclo  (dependsOn)", "done", "2099-04-01T00:00:00.000Z", "2099-04-05T00:00:00.000Z", null, null],
  ["ccasoficticio000000000013", "Etapa fictícia W1", "todo", "2099-04-02T00:00:00.000Z", null, "ccasoficticio000000000012", "ccasoficticio000000000012"],
  // V: raiz concluída, filha ligada só por parentId (sem sucessor por dependsOnId): cadeia
  // desconhecida, entregueAt continua nulo mesmo com a raiz concluída.
  ["ccasoficticio000000000014", "Caso fictício V: raiz concluída sem sucessor", "done", "2099-05-01T00:00:00.000Z", "2099-05-02T00:00:00.000Z", null, null],
  ["ccasoficticio000000000015", "Etapa fictícia V1", "todo", "2099-05-03T00:00:00.000Z", null, "ccasoficticio000000000014", null],
];
for (const [id, titulo, st, cri, fim, pai, dep] of casosMetricas) {
  novasTasks += Number(insTask2.run(id, titulo, "financas", st, 0, ms(cri), ms(cri), fim ? ms(fim) : null, pai, dep).changes);
}
// Fecha o ciclo de dependsOnId depois (a chave estrangeira não deixa W nascer apontando para W1).
db.prepare(`UPDATE "Task" SET "dependsOnId" = ? WHERE "id" = ?`).run("ccasoficticio000000000013", "ccasoficticio000000000012");
const insTempo = db.prepare(
  `INSERT OR IGNORE INTO "TimeEntry" ("id","taskId","startedAt","endedAt","endReason") VALUES (?,?,?,?,?)`,
);
let tempos = 0;
tempos += Number(insTempo.run("ctempoficticio00000000001", "ccasoficticio000000000008", ms("2099-02-02T10:00:00.000Z"), ms("2099-02-02T11:30:00.000Z"), "manual").changes);
tempos += Number(insTempo.run("ctempoficticio00000000002", "ccasoficticio000000000009", ms("2099-02-01T09:00:00.000Z"), null, null).changes);

// SessaoClaude (sessoes, subfatia 1): só os ramos de classificação que não
// dependem do processo real. Transcripts e sidecars: rust/f3/gerar-sessoes.mjs.
// Sem linha "confirmada": isso pede powershell.exe com PID vivo (não provado).
const insSessao = db.prepare(
  `INSERT OR IGNORE INTO "SessaoClaude" ("id","claudeSessionId","taskId","tituloJanela","cwd","spawnedAt","spawnPid","bootAt","encerradaEm") VALUES (?,?,?,?,?,?,?,?,?)`,
);
const sessoesClaude = [
  // (a) encerrada no banco, com transcript e WorkLog (2 turnos).
  ["csessaoficticia0000000001", "00000000-0000-4000-8000-000000000001", casoR, "Janela \"fictícia\" 1 — produtos", "E:\\exemplo\\produtos", "2099-01-01T09:00:00.000Z", null, null, "2099-01-01T12:00:00.000Z"],
  // (b) sem PID; sem transcript na varredura; sidecar aponta transcript fora.
  ["csessaoficticia0000000002", "5e550000-0000-4000-8000-000000000002", null, "Janela fictícia 2", "E:\\exemplo\\financas\\caso", "2099-01-02T09:00:00.000Z", null, null, null],
  // (c) PID com bootAt antigo: reboot invalidou.
  ["csessaoficticia0000000003", "5e550000-0000-4000-8000-000000000003", casoA, "Janela fictícia 3", "E:\\exemplo\\financas\\caso-x", "2099-01-03T09:00:00.000Z", 4242, "2020-01-01T00:00:00.000Z", null],
  // (d) PID inexistente (ESRCH) com bootAt no futuro: negada; a rota grava encerradaEm.
  ["csessaoficticia0000000004", "5e550000-0000-4000-8000-000000000004", null, "Janela fictícia 4", "E:\\exemplo\\comercial", "2099-01-04T09:00:00.000Z", 2000000000, "2099-01-01T00:00:00.000Z", null],
  // (a) encerrada; transcript fora da varredura de 8 dias; cwd fora da raiz.
  ["csessaoficticia0000000005", "5e550000-0000-4000-8000-000000000005", casoX, "Janela fictícia 5", "D:\\fora\\pasta", "2098-12-31T09:00:00.000Z", null, null, "2098-12-31T10:00:00.000Z"],
  // (b) sem PID, sem transcript, sidecar de 30 h.
  ["csessaoficticia0000000006", "5e550000-0000-4000-8000-000000000006", null, "Janela fictícia 6", "E:\\exemplo\\pessoal", "2099-01-05T09:00:00.000Z", null, null, null],
  // (b) sem PID, sem transcript, sidecar de 2 h com mensagem vazia.
  ["csessaoficticia0000000007", "5e550000-0000-4000-8000-000000000007", null, "Janela fictícia 7", "e:/exemplo/produtos/sub", "2099-01-06T09:00:00.000Z", null, null, null],
];
let sessoesNovas = 0;
for (const [id, sid, task, titulo, cwd, spawn, pid, boot, fim] of sessoesClaude) {
  sessoesNovas += Number(insSessao.run(id, sid, task, titulo, cwd, ms(spawn), pid, boot ? ms(boot) : null, fim ? ms(fim) : null).changes);
}
// WorkLog das órfãs: O1 com workspace gravado; O2 sem workspace e com cwd (a
// órfã só de subagente pega o cwd daqui).
logs += Number(insLog.run("clogficticio0000000000002", "5e550000-0000-4000-8000-000000000011", "prompt-ficticio-o1",
  "E:\\exemplo\\financas", "financas", "Turno da órfã O1", "stop-hook", ms("2099-01-07T10:00:00.000Z"), null).changes);
logs += Number(insLog.run("clogficticio0000000000003", "5e550000-0000-4000-8000-000000000012", "prompt-ficticio-o2",
  "E:\\exemplo\\comercial", null, "Turno da órfã O2", "stop-hook", ms("2099-01-07T11:00:00.000Z"), null).changes);

db.exec("PRAGMA wal_checkpoint(TRUNCATE)");
db.close();
console.log(`JobRun: ${novos} novas de ${jobRuns.length}; WorkLog: ${logs} de 3; EmailDigestItem: ${novosEmails} de ${emails.length}; Suggestion: ${novasSug} de ${sugestoes.length}; Task: ${novasTasks} de ${tarefasCaso.length + casosMetricas.length}; TimeEntry: ${tempos} de 2; SessaoClaude: ${sessoesNovas} de ${sessoesClaude.length}`);
