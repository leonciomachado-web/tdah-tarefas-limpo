import { ok, report, resetTestDb } from "./test-helpers.ts";
import { mkdtempSync, writeFileSync, existsSync, readdirSync, unlinkSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

resetTestDb("./prisma/tarefas.job-despejo-voz-test.db");

const { runJobDespejoVoz } = await import("../lib/jobDespejoVoz.ts");
const { listObservacoes } = await import("../lib/perfilTdah.ts");
const { resolverPastas } = await import("../lib/despejoVoz.ts");

// Scenario 1: no DESPEJO_VOZ_PASTA_BASE configured -> status error.
delete process.env.DESPEJO_VOZ_PASTA_BASE;
const r1 = await runJobDespejoVoz(new Date());
ok(r1.status === "error", "sem DESPEJO_VOZ_PASTA_BASE configurada, status error");

// Scenario 2: empty folder -> ok, 0/0/0, no observation.
const base1 = mkdtempSync(path.join(tmpdir(), "tarefas-test-job-despejo-voz-"));
process.env.DESPEJO_VOZ_PASTA_BASE = base1;
const executorFake = () => "texto de teste transcrito";
const r2 = await runJobDespejoVoz(new Date(), executorFake);
ok(r2.status === "ok" && r2.transcritos === 0 && r2.falharam === 0, "pasta vazia, status ok sem nada transcrito");
const obs2 = await listObservacoes({ origem: "despejo-voz" });
ok(obs2.length === 0, "pasta vazia, nenhuma observação registrada");

// Scenario 3: two audio files, successful transcription for both.
const pastas3 = resolverPastas(base1);
writeFileSync(path.join(pastas3.entrada, "memo1.m4a"), "");
writeFileSync(path.join(pastas3.entrada, "memo2.mp3"), "");
const r3 = await runJobDespejoVoz(new Date(), executorFake);
ok(r3.status === "ok" && r3.transcritos === 2 && r3.falharam === 0, "dois áudios, os dois transcritos com sucesso");
ok(
  existsSync(path.join(pastas3.pendentes, "memo1.txt")) && existsSync(path.join(pastas3.pendentes, "memo2.txt")),
  "escreve o .txt de cada transcrição em pendentes"
);
ok(
  existsSync(path.join(pastas3.processadosAudio, "memo1.m4a")) &&
    existsSync(path.join(pastas3.processadosAudio, "memo2.mp3")),
  "move os dois áudios pra processados-audio"
);
ok(readdirSync(pastas3.entrada).length === 0, "entrada fica vazia depois de processar (idempotência: nada sobra pra reprocessar)");
const obs3 = await listObservacoes({ origem: "despejo-voz" });
ok(
  obs3.some((o) => o.texto === "despejo de voz: 2 áudio(s) transcrito(s)"),
  "observação registra a contagem de transcritos, nunca o conteúdo"
);

// Scenario 4: one audio file fails transcription, the other succeeds.
writeFileSync(path.join(pastas3.entrada, "memo3.wav"), "");
writeFileSync(path.join(pastas3.entrada, "memo4.ogg"), "");
const executorParcial = (caminho: string) => {
  if (caminho.includes("memo3")) throw new Error("áudio corrompido");
  return "texto ok do memo4";
};
const r4 = await runJobDespejoVoz(new Date(), executorParcial);
ok(
  r4.status === "ok" && r4.transcritos === 1 && r4.falharam === 1,
  "falha isolada não trava o job inteiro (outro áudio ainda processa)"
);
ok(existsSync(path.join(pastas3.falhou, "memo3.wav")), "áudio que falhou vai pra pasta falhou");
ok(existsSync(path.join(pastas3.processadosAudio, "memo4.ogg")), "áudio que teve sucesso vai pra processados-audio");

// Scenario 5 (final review finding): active lock -> skips this pass with no error,
// processes nothing, and the audio stays in the inbox for the next attempt.
const lockPath = path.join(base1, ".despejo-voz.lock");
writeFileSync(lockPath, "outro-processo");
writeFileSync(path.join(pastas3.entrada, "memo5.m4a"), "");
const r5 = await runJobDespejoVoz(new Date(), executorFake);
ok(r5.status === "ok" && r5.transcritos === 0 && r5.falharam === 0, "lock ativo: pula a passada sem processar nada e sem erro");
ok(existsSync(path.join(pastas3.entrada, "memo5.m4a")), "com lock ativo, o áudio novo continua em entrada pra próxima tentativa");
unlinkSync(lockPath);
const r6 = await runJobDespejoVoz(new Date(), executorFake);
ok(r6.status === "ok" && r6.transcritos === 1, "depois do lock liberado, a próxima execução processa normalmente");

// Scenario 6 (final review finding): two audio files with the same base name (different
// extensions) don't overwrite each other; each transcription gets its own file.
writeFileSync(path.join(pastas3.entrada, "duplicado.wav"), "");
writeFileSync(path.join(pastas3.entrada, "duplicado.mp3"), "");
const r7 = await runJobDespejoVoz(new Date(), executorFake);
ok(r7.status === "ok" && r7.transcritos === 2, "dois áudios com o mesmo nome base, os dois transcritos");
ok(
  existsSync(path.join(pastas3.pendentes, "duplicado.txt")) &&
    existsSync(path.join(pastas3.pendentes, "duplicado-2.txt")),
  "nomes colidentes geram arquivos de transcrição separados, sem sobrescrever"
);

// Scenario 8 (fix review finding): the base folder doesn't exist on disk yet
// -> the job creates the whole tree and processes normally, without confusing ENOENT
// with "lock busy" (real bug: the lock was acquired before ensuring the
// folders existed, so a fresh base would report "ok" forever without processing anything).
const baseNova = path.join(
  mkdtempSync(path.join(tmpdir(), "tarefas-test-job-despejo-voz-nova-")),
  "ainda-nao-existe"
);
process.env.DESPEJO_VOZ_PASTA_BASE = baseNova;
const r8 = await runJobDespejoVoz(new Date(), executorFake);
ok(r8.status === "ok" && r8.transcritos === 0 && r8.falharam === 0, "pasta base nova: cria a árvore e processa normalmente (não confunde com lock ocupado)");
ok(existsSync(path.join(baseNova, "entrada")), "pasta base nova: subpastas foram criadas de verdade");

// Scenario 9 (fix review finding): a lock left by a dead process
// (old mtime) is considered abandoned and taken over, instead of locking the job
// up forever with a green log.
const pastasNova = resolverPastas(baseNova);
writeFileSync(path.join(pastasNova.entrada, "memo9.m4a"), "");
const lockPathNova = path.join(baseNova, ".despejo-voz.lock");
writeFileSync(lockPathNova, "processo-morto");
const umaHoraEMeiaAtras = new Date(Date.now() - 90 * 60 * 1000);
utimesSync(lockPathNova, umaHoraEMeiaAtras, umaHoraEMeiaAtras);
const r9 = await runJobDespejoVoz(new Date(), executorFake);
ok(r9.status === "ok" && r9.transcritos === 1, "lock velho (mais de 60min) é considerado abandonado e roubado, job processa normalmente");

report();
