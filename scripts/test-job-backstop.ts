import { ok, report, resetTestDb } from "./test-helpers.ts";
import { mkdtempSync, mkdirSync, writeFileSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

resetTestDb("./prisma/tarefas.job-backstop-test.db");

const raiz = mkdtempSync(path.join(tmpdir(), "tarefas-backstop-"));
const projetoA = path.join(raiz, "E--work-produtos-tarefas");
mkdirSync(projetoA, { recursive: true });

// Old session (mtime > 6h) with no extractable cwd; should become a stub with cwd null.
const arquivoAntigoSemCwd = path.join(projetoA, "sessao-antiga-sem-cwd.jsonl");
writeFileSync(arquivoAntigoSemCwd, "linha sem json válido\n");
const seteHorasAtras = Date.now() - 7 * 60 * 60 * 1000;
utimesSync(arquivoAntigoSemCwd, seteHorasAtras / 1000, seteHorasAtras / 1000);

// Old session WITH cwd, but NOT on the first line, replicating the real
// format of a Claude Code transcript (confirmed against real transcripts on
// this machine): the first lines are "queue-operation" (enqueue/dequeue,
// no cwd) and/or a SessionStart hook "attachment"; top-level `cwd` only
// shows up from the 3rd line onward. A fixture with cwd on line 0 wouldn't
// catch a regression to "only reads line 0".
const arquivoAntigoComCwd = path.join(projetoA, "sessao-antiga-com-cwd.jsonl");
const linhasReplicandoFormatoReal = [
  JSON.stringify({ type: "queue-operation", operation: "enqueue", sessionId: "sessao-antiga-com-cwd" }),
  JSON.stringify({ type: "queue-operation", operation: "dequeue", sessionId: "sessao-antiga-com-cwd" }),
  JSON.stringify({ type: "attachment", cwd: "E:\\work\\produtos\\tarefas" }),
].join("\n") + "\n";
writeFileSync(arquivoAntigoComCwd, linhasReplicandoFormatoReal);
utimesSync(arquivoAntigoComCwd, seteHorasAtras / 1000, seteHorasAtras / 1000);

// Recent session (mtime < 6h); should not become a stub.
const arquivoRecente = path.join(projetoA, "sessao-recente.jsonl");
writeFileSync(arquivoRecente, JSON.stringify({ type: "user", cwd: "E:\\work\\produtos\\tarefas" }) + "\n");

const { runJobBackstop } = await import("../lib/jobBackstop.ts");
const agora = Date.now();
const r1 = await runJobBackstop(raiz, agora);
ok(r1.status === "ok", "runJobBackstop termina ok");
ok(r1.stubsGravados === 2, "grava stub só pras 2 sessões antigas (não a recente)");

const { prisma } = await import("../lib/prisma.ts");
const stubs = await prisma.workLog.findMany({ where: { source: "backstop" } });
ok(stubs.length === 2, "2 linhas com source=backstop no WorkLog");
ok(stubs.every((s) => s.summary === null), "stub nunca inventa summary — fica null");
const comCwd = stubs.find((s) => s.sessionId === "sessao-antiga-com-cwd");
ok(comCwd !== undefined && comCwd.cwd === "E:\\work\\produtos\\tarefas", "cwd extraído mesmo não estando na primeira linha (formato real: aparece só a partir da 3ª)");
const semCwd = stubs.find((s) => s.sessionId === "sessao-antiga-sem-cwd");
ok(semCwd !== undefined && semCwd.cwd === "", "sem cwd extraível dentro do prefixo, grava string vazia (nunca inventa um caminho)");

// Running again doesn't duplicate already-recorded stubs (idempotent by sessionId).
const r2 = await runJobBackstop(raiz, agora);
ok(r2.stubsGravados === 0, "rodar de novo não regrava sessões já cobertas");

report();
