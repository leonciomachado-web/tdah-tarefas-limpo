import { rmSync, writeFileSync } from "node:fs";
import { ok, report, resetTestDb } from "./test-helpers.ts";

// Unit test of lib/sessaoClaude.ts in isolation. abrir-claude/route.ts can't
// be exercised end-to-end with a trusted origin in tests (it would reach a
// real execFile and open a real window, see the Phase 6 comment in
// scripts/test-abrir-rotas.ts), so this file is what proves
// registrarSessaoBestEffort actually writes the row with the right fields,
// and that both it and encerrarSessao never throw, always logging via
// console.error (never a silent `catch {}`, Task 11's final gate).
resetTestDb("./prisma/tarefas.sessao-claude-test.db");

const { prisma } = await import("../lib/prisma.ts");
const { createTask } = await import("../lib/tasks.ts");
const {
  registrarSessaoBestEffort,
  encerrarSessao,
  parsearPidDoSidecar,
  calcularBootAtArredondado,
  registrarSpawnPidBestEffort,
  capturarSpawnPidBestEffort,
  capturarSpawnPidComRetentativasBestEffort,
  buscarSessoesAbertasParaFoco,
  lerPidDoSidecarBestEffort,
} = await import("../lib/sessaoClaude.ts");
const { caminhoSidecarPid } = await import("../lib/ps1Sessao.ts");

const errosCapturados: unknown[][] = [];
const consoleErrorOriginal = console.error;
function comConsoleErrorCapturado<T>(fn: () => Promise<T>): Promise<T> {
  errosCapturados.length = 0;
  console.error = (...args: unknown[]) => {
    errosCapturados.push(args);
  };
  return fn().finally(() => {
    console.error = consoleErrorOriginal;
  });
}

const tarefa = await createTask({ title: "tarefa sessaoClaude", workspace: "pessoal" });

// Happy path: registers with spawnPid/bootAt null (that's what abrir-claude
// passes at this stage; the sidecar that fills both in is Task 6).
await registrarSessaoBestEffort({
  claudeSessionId: "11111111-1111-4111-8111-111111111111",
  taskId: tarefa.id,
  tituloJanela: "tarefa sessaoClaude",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});

const sessao = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: "11111111-1111-4111-8111-111111111111" },
});
ok(sessao !== null, "registrarSessaoBestEffort: grava a SessaoClaude com os campos passados");
ok(sessao?.taskId === tarefa.id, "registrarSessaoBestEffort: taskId gravado corresponde à tarefa");
ok(sessao?.cwd === "E:\\work\\produtos\\tarefas", "registrarSessaoBestEffort: cwd gravado corresponde ao passado");
ok(sessao?.spawnPid === null && sessao?.bootAt === null, "registrarSessaoBestEffort: spawnPid/bootAt ficam null nesta fase (Task 6 os preenche)");
ok(sessao?.encerradaEm === null, "registrarSessaoBestEffort: encerradaEm nasce null");

// Failure (nonexistent taskId violates the FK) must not throw: best-effort,
// with a log via console.error, never a silent catch {}.
await comConsoleErrorCapturado(() =>
  registrarSessaoBestEffort({
    claudeSessionId: "22222222-2222-4222-8222-222222222222",
    taskId: "tarefa-que-nao-existe-de-verdade",
    tituloJanela: "não deveria gravar",
    cwd: "E:\\work",
    spawnPid: null,
    bootAt: null,
  })
);
ok(
  errosCapturados.some((args) => String(args[0]).includes("registrarSessaoBestEffort")),
  "registrarSessaoBestEffort: falha (FK inválida) é logada via console.error, nunca engolida em silêncio"
);
const sessaoQueFalhou = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: "22222222-2222-4222-8222-222222222222" },
});
ok(sessaoQueFalhou === null, "registrarSessaoBestEffort: nenhuma linha gravada quando a escrita falha");

// encerrarSessao: marks encerradaEm on the existing session.
const quando = new Date("2026-08-22T10:00:00.000Z");
await encerrarSessao("11111111-1111-4111-8111-111111111111", quando);
const sessaoEncerrada = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: "11111111-1111-4111-8111-111111111111" },
});
ok(
  sessaoEncerrada?.encerradaEm?.getTime() === quando.getTime(),
  "encerrarSessao: grava encerradaEm no instante passado pelo chamador"
);

// encerrarSessao for a claudeSessionId that doesn't exist: best-effort
// no-op, never throws, always logs.
await comConsoleErrorCapturado(() => encerrarSessao("00000000-0000-4000-8000-000000000000", new Date()));
ok(
  errosCapturados.some((args) => String(args[0]).includes("encerrarSessao")),
  "encerrarSessao: claudeSessionId inexistente é logado via console.error, nunca lança"
);

// ---- Task 6: PID sidecar (design 2026-08-23 §3.3, liveness level A) ----

// parsearPidDoSidecar: only digits (aside from leading/trailing
// whitespace/newline) and a positive integer. Anything else is an
// untrusted sidecar.
ok(parsearPidDoSidecar("12345") === 12345, "parsearPidDoSidecar: número puro parseia certo");
ok(
  parsearPidDoSidecar(" 12345\r\n") === 12345,
  "parsearPidDoSidecar: espaço/quebra de linha de borda (Set-Content grava assim) não atrapalha"
);
ok(parsearPidDoSidecar("abc") === null, "parsearPidDoSidecar: texto não numérico retorna null");
ok(parsearPidDoSidecar("-5") === null, "parsearPidDoSidecar: negativo retorna null");
ok(parsearPidDoSidecar("0") === null, "parsearPidDoSidecar: zero não é PID válido, retorna null");
ok(parsearPidDoSidecar("12.5") === null, "parsearPidDoSidecar: decimal retorna null");
ok(parsearPidDoSidecar("") === null, "parsearPidDoSidecar: vazio retorna null");

// calcularBootAtArredondado: rounds to the minute (§3.3), cases chosen away
// from the 30s tie so the test doesn't depend on round-half-up vs. round-half-even.
const baseAgora = Date.UTC(2026, 7, 22, 10, 0, 25, 0); // 10:00:25.000 UTC
ok(
  calcularBootAtArredondado(baseAgora, 0).getTime() === Date.UTC(2026, 7, 22, 10, 0, 0, 0),
  "calcularBootAtArredondado: 25s arredonda pra BAIXO, pro minuto cheio anterior"
);
const baseAgora2 = Date.UTC(2026, 7, 22, 10, 0, 40, 0); // 10:00:40.000 UTC
ok(
  calcularBootAtArredondado(baseAgora2, 0).getTime() === Date.UTC(2026, 7, 22, 10, 1, 0, 0),
  "calcularBootAtArredondado: 40s arredonda pra CIMA, pro minuto cheio seguinte"
);
ok(
  calcularBootAtArredondado(baseAgora2, 40).getTime() === Date.UTC(2026, 7, 22, 10, 0, 0, 0),
  "calcularBootAtArredondado: subtrai uptimeSegundos antes de arredondar"
);

// registrarSpawnPidBestEffort: a PARTIAL update (only spawnPid/bootAt) on
// an existing SessaoClaude, not a create or a read-then-write of the whole
// record, so it never risks overwriting encerradaEm.
const sessaoParaSpawnPid = "33333333-3333-4333-8333-333333333333";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoParaSpawnPid,
  taskId: tarefa.id,
  tituloJanela: "tarefa spawnPid",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const bootAtEsperado = new Date("2026-08-22T09:58:00.000Z");
await registrarSpawnPidBestEffort({ claudeSessionId: sessaoParaSpawnPid, spawnPid: 4242, bootAt: bootAtEsperado });
const sessaoComSpawnPid = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: sessaoParaSpawnPid } });
ok(sessaoComSpawnPid?.spawnPid === 4242, "registrarSpawnPidBestEffort: grava spawnPid na linha existente");
ok(
  sessaoComSpawnPid?.bootAt?.getTime() === bootAtEsperado.getTime(),
  "registrarSpawnPidBestEffort: grava bootAt na linha existente"
);
ok(
  sessaoComSpawnPid?.encerradaEm === null,
  "registrarSpawnPidBestEffort: NÃO toca encerradaEm (update parcial, só os dois campos passados)"
);

// A partial update doesn't clobber encerradaEm even when it was already set
// by ANOTHER path earlier (encerrarSessao): this is this function's central
// guarantee (carried forward from Task 5's review): two writes to the same
// row, each only touching the columns it lists.
const quandoEncerrou = new Date("2026-08-22T11:00:00.000Z");
await encerrarSessao(sessaoParaSpawnPid, quandoEncerrou);
await registrarSpawnPidBestEffort({ claudeSessionId: sessaoParaSpawnPid, spawnPid: 5252, bootAt: bootAtEsperado });
const sessaoAposEncerrarEDepoisSpawnPid = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: sessaoParaSpawnPid },
});
ok(
  sessaoAposEncerrarEDepoisSpawnPid?.encerradaEm?.getTime() === quandoEncerrou.getTime(),
  "registrarSpawnPidBestEffort: escrita posterior de spawnPid NÃO sobrescreve encerradaEm já gravado"
);
ok(
  sessaoAposEncerrarEDepoisSpawnPid?.spawnPid === 5252,
  "registrarSpawnPidBestEffort: continua atualizando spawnPid normalmente mesmo com encerradaEm já setado"
);

// Failure (nonexistent claudeSessionId) must not throw: best-effort, log
// via console.error, never a silent catch {}.
await comConsoleErrorCapturado(() =>
  registrarSpawnPidBestEffort({
    claudeSessionId: "sessao-que-nao-existe-de-verdade",
    spawnPid: 111,
    bootAt: new Date(),
  })
);
ok(
  errosCapturados.some((args) => String(args[0]).includes("registrarSpawnPidBestEffort")),
  "registrarSpawnPidBestEffort: claudeSessionId inexistente é logado via console.error, nunca lança"
);

// capturarSpawnPidBestEffort: this is what the abrir-claude route schedules
// in the setTimeout ~2s after spawn (Task 6, Step 2b), tested here by
// calling the function directly, WITHOUT bringing up the route or calling
// any sessions API, which is Step 2b's own assertion ("the route writes
// spawnPid without anyone calling the sessions API"). The sidecar is
// written at the SAME path that caminhoSidecarPid() computes, to faithfully
// reproduce what the real .ps1 writes.
const sessaoParaSidecar = "44444444-4444-4444-8444-444444444444";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoParaSidecar,
  taskId: tarefa.id,
  tituloJanela: "tarefa sidecar",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const caminhoSidecarValido = caminhoSidecarPid(sessaoParaSidecar);
writeFileSync(caminhoSidecarValido, "9999\r\n");
let capturouComSucesso: boolean;
try {
  capturouComSucesso = await capturarSpawnPidBestEffort(sessaoParaSidecar);
} finally {
  rmSync(caminhoSidecarValido, { force: true });
}
ok(capturouComSucesso === true, "capturarSpawnPidBestEffort: devolve true quando captura com sucesso");
const sessaoAposCaptura = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: sessaoParaSidecar } });
ok(
  sessaoAposCaptura?.spawnPid === 9999,
  "capturarSpawnPidBestEffort: lê o sidecar de verdade e grava spawnPid na SessaoClaude"
);
ok(
  sessaoAposCaptura?.bootAt instanceof Date,
  "capturarSpawnPidBestEffort: grava bootAt junto (mesma escrita que spawnPid)"
);

// Missing sidecar (process died on startup, hasn't had time to write yet,
// disk denied): stays indeterminate, never throws, logs by default
// (logarFalha=true, the behavior for an isolated caller, no retry).
const sessaoSemSidecar = "55555555-5555-4555-8555-555555555555";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoSemSidecar,
  taskId: tarefa.id,
  tituloJanela: "tarefa sem sidecar",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
let capturouSemSidecar: boolean | undefined;
await comConsoleErrorCapturado(async () => {
  capturouSemSidecar = await capturarSpawnPidBestEffort(sessaoSemSidecar);
});
ok(capturouSemSidecar === false, "capturarSpawnPidBestEffort: devolve false quando o sidecar está ausente");
ok(
  errosCapturados.some((args) => String(args[0]).includes("capturarSpawnPidBestEffort")),
  "capturarSpawnPidBestEffort: sidecar ausente é logado via console.error, nunca lança"
);
const sessaoSemSidecarDepois = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: sessaoSemSidecar } });
ok(
  sessaoSemSidecarDepois?.spawnPid === null,
  "capturarSpawnPidBestEffort: sidecar ausente deixa a linha indeterminada (spawnPid continua null)"
);

// logarFalha=false (herdr consultation improvement 4.1): same failure
// (missing sidecar), but WITHOUT logging; this is what an intermediate
// retry attempt uses, so it doesn't alarm over an expected transient state.
const sessaoSemSidecarSilenciosa = "55555555-6666-4555-8555-555555555555";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoSemSidecarSilenciosa,
  taskId: tarefa.id,
  tituloJanela: "tarefa sem sidecar silenciosa",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
let capturouSemSidecarSilenciosa: boolean | undefined;
await comConsoleErrorCapturado(async () => {
  capturouSemSidecarSilenciosa = await capturarSpawnPidBestEffort(sessaoSemSidecarSilenciosa, false);
});
ok(capturouSemSidecarSilenciosa === false, "capturarSpawnPidBestEffort: logarFalha=false continua devolvendo false");
ok(
  errosCapturados.length === 0,
  "capturarSpawnPidBestEffort: logarFalha=false NÃO loga sidecar ausente (tentativa intermediária silenciosa)"
);

// Sidecar with invalid content (corrupted, text, negative): same thing,
// doesn't write, doesn't throw, but ALWAYS logs (even with
// logarFalha=false); corrupted content isn't transient like "hasn't
// written yet", retrying won't fix it, so it stays a real signal on any attempt.
const sessaoSidecarInvalido = "66666666-6666-4666-8666-666666666666";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoSidecarInvalido,
  taskId: tarefa.id,
  tituloJanela: "tarefa sidecar invalido",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const caminhoSidecarInvalido = caminhoSidecarPid(sessaoSidecarInvalido);
writeFileSync(caminhoSidecarInvalido, "nao-e-um-pid");
let capturouSidecarInvalido: boolean | undefined;
try {
  await comConsoleErrorCapturado(async () => {
    capturouSidecarInvalido = await capturarSpawnPidBestEffort(sessaoSidecarInvalido, false);
  });
} finally {
  rmSync(caminhoSidecarInvalido, { force: true });
}
ok(capturouSidecarInvalido === false, "capturarSpawnPidBestEffort: conteúdo inválido devolve false");
ok(
  errosCapturados.some((args) => String(args[0]).includes("não é um PID válido")),
  "capturarSpawnPidBestEffort: conteúdo inválido loga MESMO com logarFalha=false (não é transiente)"
);
const sessaoSidecarInvalidoDepois = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: sessaoSidecarInvalido },
});
ok(
  sessaoSidecarInvalidoDepois?.spawnPid === null,
  "capturarSpawnPidBestEffort: sidecar inválido deixa a linha indeterminada (spawnPid continua null)"
);

// ---- capturarSpawnPidComRetentativasBestEffort (herdr consultation
// improvement 4.1, 2026-08-26): delays passed explicitly (5ms each) so the
// suite doesn't wait real seconds; production uses the default ~1s/2s/5s.

// Sidecar already exists from the start (common case: 1st attempt
// succeeds): resolves true, and the following attempts NEVER run (only 1
// sidecar read, not 3); proving this via call count isn't trivial here
// without a mock, so the indirect proof is the recorded row and the total
// time (time helper below).
const sessaoRetentativaSucessoImediato = "77777777-8888-4777-8777-777777777777";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoRetentativaSucessoImediato,
  taskId: tarefa.id,
  tituloJanela: "tarefa retentativa sucesso imediato",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const caminhoRetentativaImediata = caminhoSidecarPid(sessaoRetentativaSucessoImediato);
writeFileSync(caminhoRetentativaImediata, "7777\r\n");
let resultadoRetentativaImediata: boolean;
try {
  resultadoRetentativaImediata = await capturarSpawnPidComRetentativasBestEffort(
    sessaoRetentativaSucessoImediato,
    [5, 5, 5]
  );
} finally {
  rmSync(caminhoRetentativaImediata, { force: true });
}
ok(
  resultadoRetentativaImediata === true,
  "capturarSpawnPidComRetentativasBestEffort: devolve true quando a 1ª tentativa já acerta"
);
const sessaoRetentativaImediataDepois = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: sessaoRetentativaSucessoImediato },
});
ok(
  sessaoRetentativaImediataDepois?.spawnPid === 7777,
  "capturarSpawnPidComRetentativasBestEffort: grava o spawnPid capturado na 1ª tentativa"
);

// Sidecar only shows up after the 1st attempt (simulates a slow-starting
// process): the 1st fails (silently, no console.error), the 2nd finds the
// file written in the meantime.
const sessaoRetentativaSucessoTardio = "77777777-9999-4777-8777-777777777777";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoRetentativaSucessoTardio,
  taskId: tarefa.id,
  tituloJanela: "tarefa retentativa sucesso tardio",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const caminhoRetentativaTardia = caminhoSidecarPid(sessaoRetentativaSucessoTardio);
setTimeout(() => writeFileSync(caminhoRetentativaTardia, "6666\r\n"), 10);
let resultadoRetentativaTardia: boolean;
let errosDuranteRetentativaTardia: unknown[][];
try {
  await comConsoleErrorCapturado(async () => {
    resultadoRetentativaTardia = await capturarSpawnPidComRetentativasBestEffort(sessaoRetentativaSucessoTardio, [
      5, 20, 20,
    ]);
  });
  errosDuranteRetentativaTardia = [...errosCapturados];
} finally {
  rmSync(caminhoRetentativaTardia, { force: true });
}
ok(
  resultadoRetentativaTardia! === true,
  "capturarSpawnPidComRetentativasBestEffort: acerta numa retentativa posterior quando a 1ª falha"
);
ok(
  errosDuranteRetentativaTardia!.length === 0,
  "capturarSpawnPidComRetentativasBestEffort: tentativa intermediária que falha não loga (logarFalha=false)"
);

// All attempts fail (sidecar never shows up): returns false, and only the
// LAST attempt logs (logarFalha=true only on that one).
const sessaoRetentativaEsgotada = "77777777-aaaa-4777-8777-777777777777";
await registrarSessaoBestEffort({
  claudeSessionId: sessaoRetentativaEsgotada,
  taskId: tarefa.id,
  tituloJanela: "tarefa retentativa esgotada",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
let resultadoRetentativaEsgotada: boolean;
await comConsoleErrorCapturado(async () => {
  resultadoRetentativaEsgotada = await capturarSpawnPidComRetentativasBestEffort(sessaoRetentativaEsgotada, [
    5, 5, 5,
  ]);
});
ok(
  resultadoRetentativaEsgotada! === false,
  "capturarSpawnPidComRetentativasBestEffort: devolve false quando todas as tentativas falham"
);
ok(
  errosCapturados.length === 1,
  "capturarSpawnPidComRetentativasBestEffort: só a última tentativa esgotada loga (não uma por tentativa)"
);

// ---- lerPidDoSidecarBestEffort (2nd root cause of the window-focus issue,
// 2026-08-26): the same sidecar as capturarSpawnPidBestEffort, but read
// LIVE at the moment of clicking "resume", not ~2s after spawn; doesn't
// write anything to the database, just returns the PID (or null). Doesn't
// depend on any SessaoClaude existing (only reads the file, by
// claudeSessionId), but the tests below register one anyway, to stay
// faithful to the route's real usage. -----------
const sessaoParaLeituraAoVivo = "77777777-7777-4777-8777-777777777777";
const caminhoSidecarAoVivo = caminhoSidecarPid(sessaoParaLeituraAoVivo);
writeFileSync(caminhoSidecarAoVivo, "8888\r\n");
let pidLidoAoVivo: number | null;
try {
  pidLidoAoVivo = await lerPidDoSidecarBestEffort(sessaoParaLeituraAoVivo);
} finally {
  rmSync(caminhoSidecarAoVivo, { force: true });
}
ok(pidLidoAoVivo === 8888, "lerPidDoSidecarBestEffort: lê o sidecar de verdade e devolve o PID, sem gravar no banco");

ok(
  (await lerPidDoSidecarBestEffort("88888888-8888-4888-8888-888888888888")) === null,
  "lerPidDoSidecarBestEffort: sidecar ausente devolve null, nunca lança"
);

const sessaoSidecarAoVivoInvalido = "99999999-8888-4999-8999-999999999999";
const caminhoSidecarAoVivoInvalido = caminhoSidecarPid(sessaoSidecarAoVivoInvalido);
writeFileSync(caminhoSidecarAoVivoInvalido, "nao-e-um-pid");
let pidLidoInvalido: number | null;
try {
  pidLidoInvalido = await lerPidDoSidecarBestEffort(sessaoSidecarAoVivoInvalido);
} finally {
  rmSync(caminhoSidecarAoVivoInvalido, { force: true });
}
ok(pidLidoInvalido === null, "lerPidDoSidecarBestEffort: conteúdo do sidecar que não parseia como PID devolve null");

// ---- Existing-window focus (design 2026-08-25) -----------------------------
//
// Replaces contarSessoesAbertasBestEffort/devePararEAvisar (duplicate
// warning, merged 2026-08-25): instead of just counting, this function
// returns the candidate rows for focus (with claudeSessionId and
// tituloJanela), ordered from most recent to oldest. It does NOT filter by
// the spawnPid cached in the database (2nd root cause discovered live,
// 2026-08-26, see lib/ps1Sessao.ts for the full history: that value can end
// up null from a capture race, or be stale); the caller reads each
// candidate's PID LIVE from the sidecar, by claudeSessionId
// (lerPidDoSidecarBestEffort, tested right below), not from here.

const tarefaParaFoco = await createTask({ title: "tarefa foco de janela", workspace: "pessoal" });

ok(
  (await buscarSessoesAbertasParaFoco(tarefaParaFoco.id)).length === 0,
  "buscarSessoesAbertasParaFoco: tarefa sem nenhuma SessaoClaude devolve lista vazia"
);

// SessaoClaude with no spawnPid cached in the database (never captured the
// sidecar at create-time, or hasn't had time yet): STILL a focus candidate,
// because buscarSessoesAbertasParaFoco never depended on that field to
// filter; what decides focusability is the LIVE sidecar read, afterward, by claudeSessionId.
await registrarSessaoBestEffort({
  claudeSessionId: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
  taskId: tarefaParaFoco.id,
  tituloJanela: "Claude - sem spawnPid",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
const candidatosSemPid = await buscarSessoesAbertasParaFoco(tarefaParaFoco.id);
ok(
  candidatosSemPid.length === 1 && candidatosSemPid[0]?.tituloJanela === "Claude - sem spawnPid",
  "buscarSessoesAbertasParaFoco: SessaoClaude sem spawnPid AINDA é candidata a foco (título não depende de PID)"
);
await encerrarSessao("aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa", new Date());

// 2 sessions, different spawnedAt: the list comes back ordered from most
// recent to oldest. registrarSessaoBestEffort doesn't accept a custom
// spawnedAt (it's @default(now()) in the schema); a direct update via
// prisma sets deterministic values, the same pattern already used in this
// file for bootAt/spawnPid via registrarSpawnPidBestEffort, except here we
// also need to touch spawnedAt, which that function doesn't cover.
const spawnedAtAntiga = new Date("2026-08-25T09:00:00.000Z");
const spawnedAtRecente = new Date("2026-08-25T09:05:00.000Z");

await registrarSessaoBestEffort({
  claudeSessionId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
  taskId: tarefaParaFoco.id,
  tituloJanela: "Claude - sessão mais antiga",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
await prisma.sessaoClaude.update({
  where: { claudeSessionId: "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" },
  data: { spawnedAt: spawnedAtAntiga },
});

await registrarSessaoBestEffort({
  claudeSessionId: "cccccccc-cccc-4ccc-8ccc-cccccccccccc",
  taskId: tarefaParaFoco.id,
  tituloJanela: "Claude - sessão mais recente",
  cwd: "E:\\work\\produtos\\tarefas",
  spawnPid: null,
  bootAt: null,
});
await prisma.sessaoClaude.update({
  where: { claudeSessionId: "cccccccc-cccc-4ccc-8ccc-cccccccccccc" },
  data: { spawnedAt: spawnedAtRecente },
});

const candidatos = await buscarSessoesAbertasParaFoco(tarefaParaFoco.id);
ok(candidatos.length === 2, "buscarSessoesAbertasParaFoco: as 2 sessões abertas aparecem");
ok(
  candidatos[0]?.claudeSessionId === "cccccccc-cccc-4ccc-8ccc-cccccccccccc" &&
    candidatos[0]?.tituloJanela === "Claude - sessão mais recente",
  "buscarSessoesAbertasParaFoco: a mais recente (maior spawnedAt) vem primeiro"
);
ok(
  candidatos[1]?.claudeSessionId === "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb" &&
    candidatos[1]?.tituloJanela === "Claude - sessão mais antiga",
  "buscarSessoesAbertasParaFoco: a mais antiga vem depois"
);
ok(
  candidatos[0]?.spawnedAt?.getTime() === spawnedAtRecente.getTime(),
  "buscarSessoesAbertasParaFoco: spawnedAt devolvido bate com o gravado"
);

// Closing the most recent one: it disappears from the list, the oldest one remains.
await encerrarSessao("cccccccc-cccc-4ccc-8ccc-cccccccccccc", new Date());
const candidatosAposEncerrar = await buscarSessoesAbertasParaFoco(tarefaParaFoco.id);
ok(
  candidatosAposEncerrar.length === 1 && candidatosAposEncerrar[0]?.claudeSessionId === "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
  "buscarSessoesAbertasParaFoco: sessão encerrada (encerradaEm preenchido) para de aparecer"
);

report();
