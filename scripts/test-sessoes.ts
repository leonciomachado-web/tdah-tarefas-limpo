import { mkdtempSync, writeFileSync, mkdirSync, utimesSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { ok, report, resetTestDb } from "./test-helpers.ts";
import type { SessaoDashboard } from "../lib/sessoes.ts";

// Unit test of lib/sessoes.ts: correlation, liveness and consumption
// windows (Phase 6, design 2026-08-23, Task 7). Isolated test database
// (resetTestDb) + temporary transcript roots (never touches the real
// ~/.claude/projects).
resetTestDb("./prisma/tarefas.sessoes-test.db");

const { prisma } = await import("../lib/prisma.ts");
const {
  classificarEstado,
  listarSessoes,
  janelasDeConsumo,
  confirmarIdentidadeProcessos,
  avaliarIdentidadeProcesso,
  avaliarPreFiltroPid,
  anotarRessalvaClear,
  RESSALVA_POSSIVEL_CLEAR,
  LIMIAR_TRANSCRIPT_PARADO_MS,
  FORA_DOS_WORKSPACES,
  avaliarAguardandoAprovacao,
  lerSidecarAprovacaoBestEffort,
  listarPendentesAprovacao,
} = await import("../lib/sessoes.ts");
const { uptime: osUptime } = await import("node:os");
const { caminhoSidecarPid } = await import("../lib/ps1Sessao.ts");
const { limparCacheDescobertaTranscripts } = await import("../lib/transcripts.ts");

function novaRaizTemp(): string {
  return mkdtempSync(path.join(tmpdir(), "tarefas-sessoes-"));
}

let contadorMsg = 0;
function linhaAssistant(opts: {
  sessionId: string;
  cwd: string;
  timestamp: string;
  model: string;
  inputTokens: number;
  // Important B (Task 7 review): default "standard" preserves every
  // existing caller; a test that needs a NON-standard service_tier passes
  // this explicitly.
  serviceTier?: string;
}): string {
  contadorMsg++;
  return JSON.stringify({
    type: "assistant",
    sessionId: opts.sessionId,
    cwd: opts.cwd,
    timestamp: opts.timestamp,
    message: {
      id: `msg-sessoes-${contadorMsg}`,
      model: opts.model,
      usage: {
        input_tokens: opts.inputTokens,
        output_tokens: 0,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
        service_tier: opts.serviceTier ?? "standard",
      },
    },
  });
}

function escreverTranscript(raiz: string, sessionId: string, linhas: string[]): void {
  const pastaProjeto = path.join(raiz, "E--qualquer-projeto");
  mkdirSync(pastaProjeto, { recursive: true });
  writeFileSync(path.join(pastaProjeto, `${sessionId}.jsonl`), linhas.join("\n") + "\n");
  // indice de descoberta (TTL 30 s) nao ve arquivo novo antes do refresco: invalida, como pede transcripts.ts
  limparCacheDescobertaTranscripts();
}

// ---------------------------------------------------------------------------
// Step 1/2: classificarEstado -- pure and synchronous, identity not just
// existence (design SS3.3, v2 review fix). Exact order from the brief.
// ---------------------------------------------------------------------------

const agora = new Date("2026-08-20T12:00:00.000Z");
const bootAtualFixo = new Date("2026-08-20T08:00:00.000Z");
const bootAntigo = new Date("2026-08-10T00:00:00.000Z"); // different from current -- reboot in between

const ag = { mtimeMaisRecenteMs: agora.getTime() - 5 * 60 * 1000 }; // 5 min ago: recent
const agParado = { mtimeMaisRecenteMs: agora.getTime() - 3 * 60 * 60 * 1000 }; // 3h ago: stalled

const comPidVivo = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: bootAtualFixo,
  bootAtual: bootAtualFixo,
  identidade: "confirmada" as const,
};
const pidRecicladoOutroNome = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: bootAtualFixo,
  bootAtual: bootAtualFixo,
  identidade: "negada" as const,
};
const pidRecicladoOutroCreationDate = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: bootAtualFixo,
  bootAtual: bootAtualFixo,
  identidade: "negada" as const,
};
const comPidMorto = {
  encerradaEm: null,
  spawnPid: 9999,
  bootAt: bootAtualFixo,
  bootAtual: bootAtualFixo,
  identidade: "negada" as const,
};
const pidAntesDoBoot = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: bootAntigo,
  bootAtual: bootAtualFixo,
  identidade: null,
};
const semPid = {
  encerradaEm: null,
  spawnPid: null,
  bootAt: null,
  bootAtual: bootAtualFixo,
  identidade: null,
};

ok(classificarEstado(comPidVivo, ag, agora).estado === "aberta", "PID vivo e sem reboot: aberta");
ok(
  classificarEstado(comPidVivo, ag, agora).motivo === "identidade_confirmada_mtime_recente",
  "motivo (Important 2): identidade confirmada + mtime recente tem motivo proprio, distinto de mtime ausente"
);

// v2 REVIEW: existence isn't enough, identity has to match.
ok(
  classificarEstado(pidRecicladoOutroNome, ag, agora).estado === "encerrada",
  "PID existe mas Name != powershell.exe: encerrada, NUNCA aberta"
);
ok(
  classificarEstado(pidRecicladoOutroCreationDate, ag, agora).estado === "encerrada",
  "PID existe, nome bate, mas CreationDate nao bate com spawnedAt: encerrada"
);
ok(
  classificarEstado(comPidVivo, agParado, agora).estado === "aberta_parada",
  "PID vivo mas transcript parado ha horas: aberta_parada (a janela esquecida)"
);
ok(classificarEstado(comPidMorto, ag, agora).estado === "encerrada", "PID sumiu: encerrada");
ok(
  classificarEstado(pidAntesDoBoot, ag, agora).estado === "indeterminada",
  "reboot depois do spawn invalida o PID: indeterminada, NUNCA 'encerrada'"
);
ok(
  classificarEstado(pidAntesDoBoot, ag, agora).motivo === "reboot_invalidou_pid",
  "motivo: reboot_invalidou_pid distinto de sem_spawn_pid_registrado"
);
ok(classificarEstado(semPid, ag, agora).estado === "indeterminada", "sessao anterior a esta fase: indeterminada");
ok(
  classificarEstado(semPid, ag, agora).motivo === "sem_spawn_pid_registrado",
  "motivo: sem_spawn_pid_registrado (sessao anterior a fase, ou sidecar nunca capturou PID)"
);

// "erro" identity (Get-CimInstance unavailable/timeout): indeterminate,
// never open out of optimism nor closed out of pessimism (Global Constraints).
const comErroDeIdentidade = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: bootAtualFixo,
  bootAtual: bootAtualFixo,
  identidade: "erro" as const,
};
ok(
  classificarEstado(comErroDeIdentidade, ag, agora).estado === "indeterminada",
  "chamada de identidade falhou (erro): indeterminada, nunca aberta nem encerrada"
);
ok(
  classificarEstado(comErroDeIdentidade, ag, agora).motivo === "identidade_falhou_ferramenta",
  "motivo: identidade_falhou_ferramenta -- e o que torna 'erro contado no payload' possivel"
);

// Absent mtime (new session, no transcript written yet) with confirmed
// identity: open, not open_stalled (it's not the forgotten window, it's the
// one that just opened).
ok(
  classificarEstado(comPidVivo, { mtimeMaisRecenteMs: null }, agora).estado === "aberta",
  "identidade confirmada mas ainda sem transcript nenhum: aberta (sessao nova, nao esquecida)"
);
ok(
  classificarEstado(comPidVivo, { mtimeMaisRecenteMs: null }, agora).motivo === "identidade_confirmada_mtime_ausente",
  "motivo: mtime ausente tem motivo PROPRIO, distinto de mtime recente -- e a distincao que a Task 9 precisa pra escrever frases diferentes"
);

// ---------------------------------------------------------------------------
// Important 3: bootAt comparison uses TOLERANCE, not strict "!==" -- without
// this, rounding jitter between two measurements of the SAME boot (spawn
// vs. current poll) makes a genuinely open session flap between "open" and
// "indeterminate" on every poll (same bug class as commit 44fb094).
// ---------------------------------------------------------------------------

// bootAt 30s "after" bootAtual (rounding jitter, not a real reboot): within
// the 60s tolerance -- NOT "earlier", so branch (c) doesn't trigger. Would
// proceed to identity normally.
const bootDepoisPorJitter = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: new Date(bootAtualFixo.getTime() + 30_000),
  bootAtual: bootAtualFixo,
  identidade: "confirmada" as const,
};
ok(
  classificarEstado(bootDepoisPorJitter, ag, agora).estado === "aberta",
  "bootAt levemente DEPOIS do bootAtual (jitter): nao e tratado como reboot, identidade normal decide"
);

// bootAt 30s BEFORE bootAtual: within the 60s tolerance -- still the SAME
// boot (jitter), doesn't trigger indeterminate.
const bootAntesDentroDaTolerancia = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: new Date(bootAtualFixo.getTime() - 30_000),
  bootAtual: bootAtualFixo,
  identidade: "confirmada" as const,
};
ok(
  classificarEstado(bootAntesDentroDaTolerancia, ag, agora).estado === "aberta",
  "bootAt levemente ANTES do bootAtual, dentro de 60s: jitter, NAO reboot -- nao pode flapar pra indeterminada"
);

// bootAt 2 min BEFORE bootAtual: outside the tolerance -- a real reboot,
// triggers indeterminate.
const bootAntesForaDaTolerancia = {
  encerradaEm: null,
  spawnPid: 1234,
  bootAt: new Date(bootAtualFixo.getTime() - 2 * 60_000),
  bootAtual: bootAtualFixo,
  identidade: "confirmada" as const,
};
ok(
  classificarEstado(bootAntesForaDaTolerancia, ag, agora).estado === "indeterminada" &&
    classificarEstado(bootAntesForaDaTolerancia, ag, agora).motivo === "reboot_invalidou_pid",
  "bootAt genuinamente ANTES (fora da tolerancia): reboot de verdade, indeterminada"
);

// ---------------------------------------------------------------------------
// Important 4: extracting avaliarIdentidadeProcesso -- "raw Get-CimInstance
// response -> verdict" is now pure and testable with fixtures, without
// depending on powershell.exe or spawning a real process. Directly covers
// the NEW format (ISO, post-Critical) and a regression fixture with the
// OLD broken format ("/Date(...)/ "), to guarantee that if the command ever
// goes back to depending on the default serializer, the result is "erro"
// (measurement failure), NEVER "negada" or "confirmada" by accident.
// ---------------------------------------------------------------------------

const spawnedAtFixture = new Date("2026-08-20T10:00:00.000Z");

ok(
  avaliarIdentidadeProcesso(
    { ProcessId: 1234, Name: "powershell.exe", CreationDate: "2026-08-20T10:00:30.000Z" },
    spawnedAtFixture
  ) === "confirmada",
  "avaliarIdentidadeProcesso: formato NOVO (ISO, pos-fix do comando), dentro da tolerancia -> confirmada"
);

ok(
  avaliarIdentidadeProcesso(
    { ProcessId: 1234, Name: "powershell.exe", CreationDate: "/Date(1787232724026)/" },
    spawnedAtFixture
  ) === "erro",
  "REGRESSAO CRITICAL: formato ANTIGO quebrado (/Date(...)/, o que o ConvertTo-Json do PS 5.1 gera por default) -- " +
    "Date.parse da NaN, tem que virar 'erro' (falha de medicao), NUNCA 'negada' (que apagaria a sessao de verdade)"
);

ok(
  avaliarIdentidadeProcesso({ ProcessId: 1234, Name: "powershell.exe" }, spawnedAtFixture) === "erro",
  "avaliarIdentidadeProcesso: CreationDate AUSENTE -> erro, nao negada (falha de medicao, nao evidencia de morte)"
);

ok(
  avaliarIdentidadeProcesso(
    { ProcessId: 1234, Name: "outro-processo.exe", CreationDate: "2026-08-20T10:00:30.000Z" },
    spawnedAtFixture
  ) === "negada",
  "avaliarIdentidadeProcesso: Name != powershell.exe -> negada (evidencia POSITIVA do contrario)"
);

ok(
  avaliarIdentidadeProcesso(
    { ProcessId: 1234, Name: "powershell.exe", CreationDate: "2026-08-20T10:10:00.000Z" },
    spawnedAtFixture
  ) === "negada",
  "avaliarIdentidadeProcesso: CreationDate parseavel mas fora da tolerancia -> negada (reciclagem)"
);

ok(
  avaliarIdentidadeProcesso(undefined, spawnedAtFixture) === "negada",
  "avaliarIdentidadeProcesso: PID nao apareceu na resposta em lote -> negada"
);

// ---------------------------------------------------------------------------
// Important 1: avaliarPreFiltroPid -- EPERM (process exists, no permission
// to signal it) must NOT be treated as ESRCH (process doesn't exist).
// ---------------------------------------------------------------------------

ok(
  avaliarPreFiltroPid(999_999_999) === "negada",
  "avaliarPreFiltroPid: PID que obviamente nao existe -> ESRCH -> negada"
);
ok(
  avaliarPreFiltroPid(4) === "vivo",
  "avaliarPreFiltroPid: PID 4 (System no Windows) sem elevacao -> EPERM (existe, sem permissao) -> 'vivo', NUNCA negada"
);

ok(LIMIAR_TRANSCRIPT_PARADO_MS === 30 * 60 * 1000, "limiar de parado e 30 min, distinto das 6h de TOLERANCIA_TIMER_MS");

// ---------------------------------------------------------------------------
// confirmarIdentidadeProcessos: a REAL integration test (actually spawns
// powershell.exe), no mock -- exercises parsing/filtering/batching against
// this very test script's own process (real, alive PID), which will never
// match Name="powershell.exe" (it's node.exe), so the correct answer is
// "negada" via the identity path (not the process.kill pre-filter, which
// only kills a dead PID).
// ---------------------------------------------------------------------------
const meuPid = process.pid;
const meuSpawnedAt = new Date(Date.now() - osUptime() * 1000); // approximate, just needs to be "in the past"
const identidadesReais = await confirmarIdentidadeProcessos([
  { claudeSessionId: "processo-de-teste", pid: meuPid, spawnedAt: meuSpawnedAt },
]);
ok(
  identidadesReais.get("processo-de-teste") === "negada",
  "confirmarIdentidadeProcessos (chamada real): PID vivo mas Name != powershell.exe -> negada"
);

// Obviously dead PID (absurd number): the cheap pre-filter (process.kill)
// catches it before needing PowerShell.
const identidadesPidMorto = await confirmarIdentidadeProcessos([
  { claudeSessionId: "pid-morto-de-teste", pid: 999_999_999, spawnedAt: agora },
]);
ok(
  identidadesPidMorto.get("pid-morto-de-teste") === "negada",
  "confirmarIdentidadeProcessos: PID que nao existe e barrado no pre-filtro (process.kill), sem custo de PowerShell"
);

// ---------------------------------------------------------------------------
// Step 4/4b: listarSessoes -- SessaoClaude + WorkLog + transcript
// correlation, workspace with fallback (WorkLog.workspace ->
// resolveWorkspaceFromCwd -> "outside the workspaces"), honest turns/cost
// (null, never a silent 0).
// ---------------------------------------------------------------------------

const raizListarSessoes = novaRaizTemp();

const idSessaoSemWorkLog = "aaaaaaaa-1111-4111-8111-111111111111";
const idSessaoComWorkspaceDoWorkLog = "bbbbbbbb-2222-4222-8222-222222222222";
const idSessaoOrfa = "cccccccc-3333-4333-8333-333333333333";

// SessaoOrfa (no transcript, OLDEST spawnedAt -- ends up later in the
// desc-by-spawnedAt ordering) plus a WorkLog with an explicit workspace:
// proves the workspace comes from WorkLog when the app's env isn't set
// (TAREFAS_WORKSPACE_ROOT deliberately ABSENT from this test's environment,
// which is the real condition -- design SS6, v2 review fix).
await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoComWorkspaceDoWorkLog,
    taskId: null,
    tituloJanela: "tarefa com workspace do WorkLog",
    cwd: "E:\\qualquer\\coisa",
    spawnedAt: new Date("2026-08-19T10:00:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});
await prisma.workLog.create({
  data: {
    sessionId: idSessaoComWorkspaceDoWorkLog,
    cwd: "E:\\qualquer\\coisa",
    workspace: "financas",
    summary: "resumo do turno B",
  },
});

// SessaoSemWorkLog: NO WorkLog (turnos should be null), WITH a transcript
// using a model outside the price table (custoUsd null, tokens != null).
// MOST RECENT spawnedAt -- ends up at [0] in the desc ordering.
await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoSemWorkLog,
    taskId: null,
    tituloJanela: "tarefa sem worklog",
    cwd: "E:\\qualquer\\coisa\\projeto",
    spawnedAt: new Date("2026-08-20T10:00:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});
escreverTranscript(raizListarSessoes, idSessaoSemWorkLog, [
  linhaAssistant({
    sessionId: idSessaoSemWorkLog,
    cwd: "E:\\qualquer\\coisa\\projeto",
    timestamp: "2026-08-20T09:00:00.000Z",
    model: "claude-modelo-desconhecido-99",
    inputTokens: 321,
  }),
]);

// Orphan session: appears in the transcript, with NO corresponding
// SessaoClaude. No WorkLog and no workspace env: falls into "outside the workspaces".
escreverTranscript(raizListarSessoes, idSessaoOrfa, [
  linhaAssistant({
    sessionId: idSessaoOrfa,
    cwd: "Z:\\pasta\\que\\nao\\e\\workspace\\nenhum",
    timestamp: "2026-08-20T09:30:00.000Z",
    model: "claude-sonnet-5",
    inputTokens: 50,
  }),
]);

const { sessoes, diagnostico: diagnosticoListarSessoes } = await listarSessoes({
  agora,
  raizTranscripts: raizListarSessoes,
});

ok(
  diagnosticoListarSessoes.identidadeErro === 0 &&
    diagnosticoListarSessoes.identidadeRejeitada === 0 &&
    diagnosticoListarSessoes.semSpawnPidRegistrado === 2 &&
    diagnosticoListarSessoes.rebootInvalidouPid === 0,
  "listarSessoes: diagnostico conta as 2 sessoes sem spawnPid/bootAt desta chamada (Important 2, 'erro contado no payload')"
);

const s = sessoes[0];
ok(s.claudeSessionId === idSessaoSemWorkLog, "listarSessoes: ordenado por spawnedAt desc, a mais recente vem primeiro");
ok(s.turnos === null, "sessao sem WorkLog: turnos e null, nao 0 (o hook Stop so roda no fim do turno)");
ok(s.custoUsd === null && s.tokens !== null, "modelo fora da tabela: tokens sim, custo null");
ok(
  s.modelosNaoTabelados.includes("claude-modelo-desconhecido-99"),
  "modelo fora da tabela fica exposto pelo id, nao escondido"
);

// ---------------------------------------------------------------------------
// Important B: a NON-standard service_tier (design 4.2) must force custoUsd
// null even when the MODEL is in the price table -- `somarUso`
// (lib/transcripts.ts) discards `serviceTier` when combining lines, so
// without explicitly reading `leitura.temServiceTierNaoStandard` this
// module would calculate a tabled price normally, WRONGLY, for a line that
// should never have an estimated cost. Root/SessaoClaude ISOLATED for this
// specific assertion so it doesn't touch the semSpawnPidRegistrado==2 count
// verified above.
// ---------------------------------------------------------------------------

const raizServiceTier = novaRaizTemp();
const idSessaoServiceTierNaoStandard = "44444444-0000-4000-8000-000000000000";

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoServiceTierNaoStandard,
    taskId: null,
    tituloJanela: "tarefa com service_tier nao-standard",
    cwd: "E:\\qualquer\\coisa\\service-tier",
    spawnedAt: new Date("2026-08-20T09:00:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});
escreverTranscript(raizServiceTier, idSessaoServiceTierNaoStandard, [
  linhaAssistant({
    sessionId: idSessaoServiceTierNaoStandard,
    cwd: "E:\\qualquer\\coisa\\service-tier",
    timestamp: "2026-08-20T08:30:00.000Z",
    model: "claude-sonnet-5", // TABLED on purpose -- proves the null comes from the tier, not from another unknown model
    inputTokens: 100,
    serviceTier: "batch",
  }),
]);

const { sessoes: sessoesServiceTier } = await listarSessoes({
  agora,
  raizTranscripts: raizServiceTier,
});
const sessaoServiceTier = sessoesServiceTier.find((x) => x.claudeSessionId === idSessaoServiceTierNaoStandard);

ok(
  (sessaoServiceTier?.tokens ?? 0) > 0,
  "Important B: sessao com service_tier nao-standard ainda soma tokens normalmente (nunca perde a contagem)"
);
ok(
  sessaoServiceTier?.custoUsd === null,
  "Important B: service_tier nao-standard forca custoUsd null, mesmo com modelo TABELADO -- nunca um numero calculado no preco errado"
);
ok(
  sessaoServiceTier?.modelosNaoTabelados.length === 0,
  "Important B: custo null aqui vem do service_tier, nao de mais um 'modelo fora da tabela' (modelosNaoTabelados fica vazio)"
);

const sessaoComWorkspace = sessoes.find((x) => x.claudeSessionId === idSessaoComWorkspaceDoWorkLog);
ok(
  sessaoComWorkspace?.workspace === "financas",
  "workspace vem do WorkLog quando a env do app nao esta setada (TAREFAS_WORKSPACE_ROOT ausente, condicao real)"
);

const sessaoOrfa = sessoes.find((x) => x.claudeSessionId === idSessaoOrfa);
ok(sessaoOrfa !== undefined, "sessao presente no transcript sem SessaoClaude aparece no grupo 'nao abertas pelo Tarefas'");
ok(sessaoOrfa?.origemApp === false, "sessao orfa: origemApp false");
ok(sessaoOrfa?.taskId === null && sessaoOrfa?.tituloJanela === null && sessaoOrfa?.estado === null,
   "sessao orfa: sem tarefa, sem titulo, sem estado de janela (design SS6)");
ok(
  sessaoOrfa?.workspace === FORA_DOS_WORKSPACES,
  "sessao orfa sem WorkLog e sem env de workspace: 'fora dos workspaces' explicito, nunca string vazia"
);
ok(
  s.motivo === "sem_spawn_pid_registrado" && sessaoOrfa?.motivo === null,
  "motivo: preenchido pra sessao conhecida (mesmo sem PID), null pra sessao orfa (nunca passa por classificarEstado)"
);
ok(s.ressalva === null && sessaoOrfa?.ressalva === null, "ressalva do /clear: null quando nao se aplica");

// ---------------------------------------------------------------------------
// Important C: lib/transcripts.ts's anomaly counters (invalid line, line
// with no dedup key, cache gap with no breakdown, subagent with a divergent
// sessionId) must cross this module's boundary and show up aggregated in
// DiagnosticoSessoes.anomaliasTranscript -- design SS5.3: "if this number
// grows, the parser is broken and the user sees it"; a counter that stays
// trapped inside lib/transcripts.ts doesn't fulfill that promise.
// ---------------------------------------------------------------------------

const raizAnomalias = novaRaizTemp();
const idSessaoAnomalias = "55555555-0000-4000-8000-000000000000";

// Normal valid line.
const linhaAnomaliaValida = linhaAssistant({
  sessionId: idSessaoAnomalias,
  cwd: "E:\\qualquer\\anomalias",
  timestamp: "2026-08-20T09:00:00.000Z",
  model: "claude-sonnet-5",
  inputTokens: 10,
});

// Assistant line with usage but NO message.id and no requestId: linhasSemChave.
const linhaAnomaliaSemChave = JSON.stringify({
  type: "assistant",
  sessionId: idSessaoAnomalias,
  cwd: "E:\\qualquer\\anomalias",
  timestamp: "2026-08-20T09:05:00.000Z",
  message: {
    model: "claude-sonnet-5",
    usage: {
      input_tokens: 20,
      output_tokens: 0,
      cache_read_input_tokens: 0,
      cache_creation_input_tokens: 0,
      cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
      service_tier: "standard",
    },
  },
});

// Line with cache_creation_input_tokens aggregate > 0 but WITHOUT the 5m/1h
// breakdown: linhasSemQuebraDeCache + tokensCacheSemQuebra (exact value: 77).
const linhaAnomaliaSemQuebraDeCache = JSON.stringify({
  type: "assistant",
  sessionId: idSessaoAnomalias,
  cwd: "E:\\qualquer\\anomalias",
  timestamp: "2026-08-20T09:10:00.000Z",
  message: {
    id: "msg-anomalias-quebra",
    model: "claude-sonnet-5",
    usage: {
      input_tokens: 5,
      output_tokens: 0,
      cache_read_input_tokens: 0,
      cache_creation_input_tokens: 77,
      service_tier: "standard",
    },
  },
});

// Invalid JSON: linhasDescartadas.
const linhaAnomaliaInvalida = "{isto nao e json valido";

escreverTranscript(raizAnomalias, idSessaoAnomalias, [
  linhaAnomaliaValida,
  linhaAnomaliaSemChave,
  linhaAnomaliaSemQuebraDeCache,
  linhaAnomaliaInvalida,
]);

// Subagent with a sessionId DIVERGENT from the parent (the folder name is
// just a candidate, design SS5.1): divergenciasSessionId.
const pastaSubagentesAnomalias = path.join(raizAnomalias, "E--qualquer-projeto", idSessaoAnomalias, "subagents");
mkdirSync(pastaSubagentesAnomalias, { recursive: true });
writeFileSync(
  path.join(pastaSubagentesAnomalias, "agent-divergente.jsonl"),
  JSON.stringify({
    type: "assistant",
    sessionId: "sessao-pai-errada-de-proposito",
    isSidechain: true,
    timestamp: "2026-08-20T09:15:00.000Z",
    message: {
      id: "msg-anomalias-subagente",
      model: "claude-sonnet-5",
      usage: {
        input_tokens: 1,
        output_tokens: 0,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
        service_tier: "standard",
      },
    },
  }) + "\n"
);

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoAnomalias,
    taskId: null,
    tituloJanela: "tarefa com anomalias de parser",
    cwd: "E:\\qualquer\\anomalias",
    spawnedAt: new Date("2026-08-20T08:00:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});

const { diagnostico: diagnosticoAnomalias } = await listarSessoes({
  agora: new Date("2026-08-20T12:00:00.000Z"),
  raizTranscripts: raizAnomalias,
});

ok(
  diagnosticoAnomalias.anomaliasTranscript.linhasSemChave === 1,
  "Important C: linhasSemChave do transcript atravessa a borda deste modulo e aparece no diagnostico agregado"
);
ok(
  diagnosticoAnomalias.anomaliasTranscript.linhasDescartadas === 1,
  "Important C: linha JSON invalida conta em linhasDescartadas no diagnostico agregado"
);
ok(
  diagnosticoAnomalias.anomaliasTranscript.linhasSemQuebraDeCache === 1 &&
    diagnosticoAnomalias.anomaliasTranscript.tokensCacheSemQuebra === 77,
  "Important C: gap de cache sem quebra 5m/1h conta e soma os tokens exatos no diagnostico agregado"
);
ok(
  diagnosticoAnomalias.anomaliasTranscript.divergenciasSessionId === 1,
  "Important C: subagente com sessionId divergente do pai conta no diagnostico agregado"
);

// ---------------------------------------------------------------------------
// Step 3 + carry-forward resolution: encerrarSessao has no "only if still
// null" guard -- the filter lives in listarSessoes, calling encerrarSessao
// only when the database row still had encerradaEm===null. Proof: the 1st
// detection writes encerradaEm; the 2nd call (same "negada" confirmarIdentidade
// injected, now with an `agora` MUCH later) does NOT advance the recorded instant.
// ---------------------------------------------------------------------------

const idSessaoParaEncerrar = "dddddddd-4444-4444-8444-444444444444";
const pidParaEncerrar = 424242;
// Important 3 (Task 7 review): bootAtual is now INJECTABLE into
// listarSessoes, so this test switches to a FIXED value (no longer a real
// measured calcularBootAtArredondado(Date.now(), osUptime())); it stops
// being coupled to the real clock/uptime of the machine running the test,
// the same lesson from commit 44fb094 applied at the injection point too.
const bootAtualDeTeste = new Date("2026-08-20T08:00:00.000Z");

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoParaEncerrar,
    taskId: null,
    tituloJanela: "tarefa a encerrar",
    cwd: "E:\\qualquer\\coisa",
    spawnedAt: new Date("2026-08-18T00:00:00.000Z"),
    spawnPid: pidParaEncerrar,
    bootAt: bootAtualDeTeste,
  },
});

const confirmarIdentidadeFalsaNegada = async () => new Map([[idSessaoParaEncerrar, "negada" as const]]);

const primeiraDeteccao = new Date("2026-08-21T00:00:00.000Z");
const { sessoes: sessoesPrimeiraLeitura } = await listarSessoes({
  agora: primeiraDeteccao,
  raizTranscripts: raizListarSessoes,
  confirmarIdentidade: confirmarIdentidadeFalsaNegada,
  bootAtual: bootAtualDeTeste,
});
const sessaoEncerradaAgora = sessoesPrimeiraLeitura.find((x) => x.claudeSessionId === idSessaoParaEncerrar);
ok(sessaoEncerradaAgora?.estado === "encerrada", "identidade negada com PID/boot presentes: encerrada");
ok(sessaoEncerradaAgora?.motivo === "identidade_rejeitada", "motivo: identidade_rejeitada quando o veredito e 'negada'");
ok(
  sessaoEncerradaAgora?.encerradaEm?.getTime() === primeiraDeteccao.getTime(),
  "1a deteccao: encerradaEm gravado com o instante de deteccao (agora), nao um instante real desconhecido"
);

const linhaAposPrimeiraDeteccao = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: idSessaoParaEncerrar },
});
ok(
  linhaAposPrimeiraDeteccao?.encerradaEm?.getTime() === primeiraDeteccao.getTime(),
  "encerrarSessao foi de fato chamado: encerradaEm gravado no banco"
);

const segundaDeteccaoBemMaisTarde = new Date("2026-08-25T00:00:00.000Z");
const { sessoes: sessoesSegundaLeitura } = await listarSessoes({
  agora: segundaDeteccaoBemMaisTarde,
  raizTranscripts: raizListarSessoes,
  confirmarIdentidade: confirmarIdentidadeFalsaNegada,
  bootAtual: bootAtualDeTeste,
});
const sessaoAposSegundaLeitura = sessoesSegundaLeitura.find((x) => x.claudeSessionId === idSessaoParaEncerrar);
ok(
  sessaoAposSegundaLeitura?.encerradaEm?.getTime() === primeiraDeteccao.getTime(),
  "carry-forward resolvido: 2a leitura NAO avanca encerradaEm (filtro 'so se ainda null' antes de chamar encerrarSessao)"
);

// ---------------------------------------------------------------------------
// Feature approved 2026-08-22: /clear caveat (design SS3.5). A RECENT orphan
// session with the SAME cwd as a SessaoClaude with "confirmada" identity
// gets the mark on the OLD row, and its state moves from aberta_parada to
// aberta (activity continues, only the sessionId changed).
// ---------------------------------------------------------------------------

const raizClear = novaRaizTemp();
const idSessaoAntigaClear = "ffffffff-6666-4666-8666-666666666666";
const idSessaoOrfaClear = "11111111-7777-4777-8777-777777777777";
const idSessaoOrfaClearNormalizacao = "22222222-8888-4888-8888-888888888888";
const idSessaoAntigaClearNormalizacao = "33333333-9999-4999-8999-999999999999";
const pidSessaoAntigaClear = 555555;
const cwdSessaoAntigaClear = "E:\\qualquer\\clear-teste";

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoAntigaClear,
    taskId: null,
    tituloJanela: "janela antes do /clear",
    cwd: cwdSessaoAntigaClear,
    spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
    spawnPid: pidSessaoAntigaClear,
    bootAt: bootAtualDeTeste,
  },
});
const agoraClear = new Date("2026-08-20T12:00:00.000Z");

// listarSessoesRecentes uses the file's REAL mtime on disk (fs.stat), not
// the "timestamp" field inside the JSONL -- that's why the two lines below
// forge the mtime explicitly via utimesSync (the same idiom already used
// in scripts/test-transcripts.ts), instead of just writing a content
// timestamp that would have no effect on level-B classification.
function caminhoTranscriptDeTeste(raiz: string, sessionId: string): string {
  return path.join(raiz, "E--qualquer-projeto", `${sessionId}.jsonl`);
}

// Old session's transcript: VERY old mtime (6h before agoraClear) --
// without the caveat, this would classify as aberta_parada.
escreverTranscript(raizClear, idSessaoAntigaClear, [
  linhaAssistant({
    sessionId: idSessaoAntigaClear,
    cwd: cwdSessaoAntigaClear,
    timestamp: "2026-08-20T06:00:00.000Z",
    model: "claude-sonnet-5",
    inputTokens: 10,
  }),
]);
const mtimeAntigo = new Date(agoraClear.getTime() - 6 * 60 * 60 * 1000);
utimesSync(caminhoTranscriptDeTeste(raizClear, idSessaoAntigaClear), mtimeAntigo, mtimeAntigo);

// Orphan session: NO SessaoClaude, same cwd, RECENT mtime (agoraClear-2min)
// -- this is the exact /clear symptom (design SS3.5): activity continued,
// only the sessionId changed.
escreverTranscript(raizClear, idSessaoOrfaClear, [
  linhaAssistant({
    sessionId: idSessaoOrfaClear,
    cwd: cwdSessaoAntigaClear,
    timestamp: "2026-08-20T11:58:00.000Z",
    model: "claude-sonnet-5",
    inputTokens: 20,
  }),
]);
const mtimeRecente = new Date(agoraClear.getTime() - 2 * 60 * 1000);
utimesSync(caminhoTranscriptDeTeste(raizClear, idSessaoOrfaClear), mtimeRecente, mtimeRecente);
const confirmarIdentidadeConfirmada = async () => new Map([[idSessaoAntigaClear, "confirmada" as const]]);

const { sessoes: sessoesClear } = await listarSessoes({
  agora: agoraClear,
  raizTranscripts: raizClear,
  confirmarIdentidade: confirmarIdentidadeConfirmada,
  bootAtual: bootAtualDeTeste,
});

const antigaAposClear = sessoesClear.find((x) => x.claudeSessionId === idSessaoAntigaClear);
ok(
  antigaAposClear?.estado === "aberta",
  "/clear: linha antiga com identidade confirmada e orfa recente do mesmo cwd -- promovida de aberta_parada pra aberta"
);
ok(
  antigaAposClear?.ressalva === RESSALVA_POSSIVEL_CLEAR,
  "/clear: linha antiga ganha a ressalva 'possivelmente a mesma janela apos /clear'"
);
ok(
  antigaAposClear?.motivo === "identidade_confirmada_mtime_antigo",
  "/clear: a ressalva ajusta o estado exibido, mas o motivo continua registrando a evidencia ORIGINAL (mtime da propria sessao estava velho)"
);

const orfaClear = sessoesClear.find((x) => x.claudeSessionId === idSessaoOrfaClear);
ok(
  orfaClear?.ressalva === null,
  "/clear: a ressalva fica na linha ANTIGA (identidade confirmada), a sessao orfa em si nao ganha ressalva"
);

// Normalization case (explicit request from review): old session's cwd
// with backslashes and uppercase, orphan's cwd with forward slashes and
// lowercase -- same physical path, must still match (same normalization as
// resolveWorkspaceFromCwd in lib/worklog.ts).
const cwdAntigaMaiusculo = "E:\\Qualquer\\Clear-Teste-Norm";
const cwdOrfaBarraNormal = "e:/qualquer/clear-teste-norm";

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoAntigaClearNormalizacao,
    taskId: null,
    tituloJanela: "janela antes do /clear (normalizacao)",
    cwd: cwdAntigaMaiusculo,
    spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
    spawnPid: pidSessaoAntigaClear + 1,
    bootAt: bootAtualDeTeste,
  },
});
escreverTranscript(raizClear, idSessaoAntigaClearNormalizacao, [
  linhaAssistant({
    sessionId: idSessaoAntigaClearNormalizacao,
    cwd: cwdAntigaMaiusculo,
    timestamp: "2026-08-20T06:00:00.000Z",
    model: "claude-sonnet-5",
    inputTokens: 10,
  }),
]);
utimesSync(caminhoTranscriptDeTeste(raizClear, idSessaoAntigaClearNormalizacao), mtimeAntigo, mtimeAntigo);
escreverTranscript(raizClear, idSessaoOrfaClearNormalizacao, [
  linhaAssistant({
    sessionId: idSessaoOrfaClearNormalizacao,
    cwd: cwdOrfaBarraNormal,
    timestamp: "2026-08-20T11:58:00.000Z",
    model: "claude-sonnet-5",
    inputTokens: 20,
  }),
]);
utimesSync(caminhoTranscriptDeTeste(raizClear, idSessaoOrfaClearNormalizacao), mtimeRecente, mtimeRecente);

const confirmarIdentidadeConfirmadaAmbas = async () =>
  new Map([
    [idSessaoAntigaClear, "confirmada" as const],
    [idSessaoAntigaClearNormalizacao, "confirmada" as const],
  ]);

const { sessoes: sessoesClearNorm } = await listarSessoes({
  agora: agoraClear,
  raizTranscripts: raizClear,
  confirmarIdentidade: confirmarIdentidadeConfirmadaAmbas,
  bootAtual: bootAtualDeTeste,
});
const antigaNormAposClear = sessoesClearNorm.find((x) => x.claudeSessionId === idSessaoAntigaClearNormalizacao);
ok(
  antigaNormAposClear?.ressalva === RESSALVA_POSSIVEL_CLEAR && antigaNormAposClear?.estado === "aberta",
  "/clear: cwd bate mesmo com diferenca de barra (/ vs \\) e maiusculas/minusculas -- normalizacao consistente com resolveWorkspaceFromCwd"
);

// ---------------------------------------------------------------------------
// anotarRessalvaClear: direct test of the extracted pure function, with
// minimal fixtures (without going through the whole listarSessoes) --
// includes design SS3.5's accepted and UNRESOLVED case (two windows with
// the SAME cwd: doesn't block, doesn't try to disambiguate, just marks
// both) and, after the Task 7 review (Important A), the orphan's own
// recency boundary and the orphan-after-spawn chronological order, plus
// the Minor of only applying to `aberta_parada` lines.
// ---------------------------------------------------------------------------

function sessaoDashboardFixture(overrides: Partial<SessaoDashboard>): SessaoDashboard {
  return {
    claudeSessionId: "fixture",
    origemApp: true,
    taskId: null,
    tituloJanela: null,
    cwd: null,
    workspace: FORA_DOS_WORKSPACES,
    spawnedAt: null,
    encerradaEm: null,
    estado: null,
    motivo: null,
    ressalva: null,
    aguardandoAprovacao: null,
    ultimoTurnoEm: null,
    turnos: null,
    ultimoTurnoResumo: null,
    tokens: null,
    tokensSubagentes: null,
    custoUsd: null,
    modelosNaoTabelados: [],
    ...overrides,
  };
}

const agoraFixtureClear = new Date("2026-08-20T12:00:00.000Z");
const recenteDeProposito = new Date(agoraFixtureClear.getTime() - 2 * 60 * 1000); // 2 min ago

const fixtureConhecidaConfirmada = sessaoDashboardFixture({
  claudeSessionId: "conhecida-1",
  origemApp: true,
  cwd: "E:\\projeto\\x",
  estado: "aberta_parada",
  spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
});
const fixtureOrfaMesmoCwd = sessaoDashboardFixture({
  claudeSessionId: "orfa-1",
  origemApp: false,
  cwd: "e:/projeto/x",
  ultimoTurnoEm: recenteDeProposito,
});
const fixturesUmMatch = [fixtureConhecidaConfirmada, fixtureOrfaMesmoCwd];
anotarRessalvaClear(fixturesUmMatch, new Map([["conhecida-1", "confirmada"]]), agoraFixtureClear);
ok(
  fixtureConhecidaConfirmada.ressalva === RESSALVA_POSSIVEL_CLEAR && fixtureConhecidaConfirmada.estado === "aberta",
  "anotarRessalvaClear (fixture direta): promove aberta_parada -> aberta e anota a ressalva quando a orfa e recente e posterior ao spawn"
);

// Important A (core of the review): a STALE orphan (mtime from hours ago,
// still within listarSessoesRecentes' 8-day scope, but outside the
// "stalled" threshold) must NOT confirm a /clear with stale evidence --
// without this, the original function would turn off the forgotten-window
// alarm using a signal that doesn't even prove any continuity.
const fixtureConhecidaStale = sessaoDashboardFixture({
  claudeSessionId: "conhecida-stale",
  origemApp: true,
  cwd: "E:\\projeto\\stale",
  estado: "aberta_parada",
  spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
});
const fixtureOrfaStale = sessaoDashboardFixture({
  claudeSessionId: "orfa-stale",
  origemApp: false,
  cwd: "E:\\projeto\\stale",
  ultimoTurnoEm: new Date(agoraFixtureClear.getTime() - 6 * 60 * 60 * 1000), // 6h ago: well outside the 30-min threshold
});
anotarRessalvaClear(
  [fixtureConhecidaStale, fixtureOrfaStale],
  new Map([["conhecida-stale", "confirmada"]]),
  agoraFixtureClear
);
ok(
  fixtureConhecidaStale.ressalva === null && fixtureConhecidaStale.estado === "aberta_parada",
  "Important A: orfa STALE (mtime de horas atras) nao aciona a ressalva nem promove aberta_parada -> aberta"
);

// Important A (second criterion): an orphan with a RECENT mtime but earlier
// than the old row's spawnedAt -- not a plausible continuation of a window
// that hadn't even opened yet, so it doesn't promote either.
const fixtureConhecidaFutura = sessaoDashboardFixture({
  claudeSessionId: "conhecida-futura",
  origemApp: true,
  cwd: "E:\\projeto\\antes-do-spawn",
  estado: "aberta_parada",
  spawnedAt: new Date("2026-08-20T11:59:00.000Z"), // 1 min BEFORE agoraFixtureClear
});
const fixtureOrfaAntesDoSpawn = sessaoDashboardFixture({
  claudeSessionId: "orfa-antes-spawn",
  origemApp: false,
  cwd: "E:\\projeto\\antes-do-spawn",
  ultimoTurnoEm: new Date("2026-08-20T11:58:00.000Z"), // recent, but BEFORE the spawnedAt above
});
anotarRessalvaClear(
  [fixtureConhecidaFutura, fixtureOrfaAntesDoSpawn],
  new Map([["conhecida-futura", "confirmada"]]),
  agoraFixtureClear
);
ok(
  fixtureConhecidaFutura.ressalva === null && fixtureConhecidaFutura.estado === "aberta_parada",
  "Important A: orfa recente mas com ultimoTurnoEm ANTERIOR ao spawnedAt da linha antiga nao promove (nao e continuacao plausivel)"
);

// Minor (Task 7 review): a line already "aberta" doesn't get the caveat --
// /clear only makes sense as an explanation for "aberta_parada"; applying
// it there would be noise that trains the user to ignore the panel.
const fixtureConhecidaJaAberta = sessaoDashboardFixture({
  claudeSessionId: "conhecida-ja-aberta",
  origemApp: true,
  cwd: "E:\\projeto\\ja-aberta",
  estado: "aberta",
  spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
});
const fixtureOrfaJaAberta = sessaoDashboardFixture({
  claudeSessionId: "orfa-ja-aberta",
  origemApp: false,
  cwd: "E:\\projeto\\ja-aberta",
  ultimoTurnoEm: recenteDeProposito,
});
anotarRessalvaClear(
  [fixtureConhecidaJaAberta, fixtureOrfaJaAberta],
  new Map([["conhecida-ja-aberta", "confirmada"]]),
  agoraFixtureClear
);
ok(
  fixtureConhecidaJaAberta.ressalva === null,
  "Minor: linha ja 'aberta' nao ganha a ressalva do /clear (so aplica a aberta_parada)"
);

// Two aberta_parada windows with the SAME cwd (accepted, unresolved case):
// both get the caveat, without blocking or throwing.
const fixtureConhecidaB = sessaoDashboardFixture({
  claudeSessionId: "conhecida-2",
  origemApp: true,
  cwd: "E:\\projeto\\compartilhado",
  estado: "aberta_parada",
  spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
});
const fixtureConhecidaC = sessaoDashboardFixture({
  claudeSessionId: "conhecida-3",
  origemApp: true,
  cwd: "E:\\projeto\\compartilhado",
  estado: "aberta_parada",
  spawnedAt: new Date("2026-08-19T00:00:00.000Z"),
});
const fixtureOrfaCompartilhada = sessaoDashboardFixture({
  claudeSessionId: "orfa-2",
  origemApp: false,
  cwd: "E:\\projeto\\compartilhado",
  ultimoTurnoEm: recenteDeProposito,
});
const fixturesDoisMatches = [fixtureConhecidaB, fixtureConhecidaC, fixtureOrfaCompartilhada];
anotarRessalvaClear(
  fixturesDoisMatches,
  new Map([
    ["conhecida-2", "confirmada"],
    ["conhecida-3", "confirmada"],
  ]),
  agoraFixtureClear
);
ok(
  fixtureConhecidaB.ressalva === RESSALVA_POSSIVEL_CLEAR && fixtureConhecidaC.ressalva === RESSALVA_POSSIVEL_CLEAR,
  "anotarRessalvaClear: 2 janelas aberta_parada com o MESMO cwd (caso aceito, nao resolvido) -- marca as duas, nao trava"
);

// No confirmed session with that cwd: annotates nothing (no relevant entry
// in confirmadasPorCwd).
const fixtureOrfaSemMatch = sessaoDashboardFixture({
  claudeSessionId: "orfa-3",
  origemApp: false,
  cwd: "Z:\\nao\\bate\\com\\nada",
});
anotarRessalvaClear([fixtureOrfaSemMatch], new Map(), agoraFixtureClear);
ok(fixtureOrfaSemMatch.ressalva === null, "anotarRessalvaClear: sem match nenhum, nao anota nada");

// ---------------------------------------------------------------------------
// Step 5/6: janelasDeConsumo -- 5h/7d sliding windows anchored on full civil
// hours/days (design SS5.4), breakdown by model, always partial, a null
// target comes back null.
// ---------------------------------------------------------------------------

const raizJanelas = novaRaizTemp();
const idSessaoJanelas = "eeeeeeee-5555-4555-8555-555555555555";

escreverTranscript(raizJanelas, idSessaoJanelas, [
  // Within the 5h window (agora=19:00, buckets 14h-19h): 200 (sonnet, 14h)
  // + 300 (opus, 16h) + 400 (sonnet, 17h) = 900, 2 models.
  linhaAssistant({ sessionId: idSessaoJanelas, cwd: "E:\\qualquer", timestamp: "2026-08-15T14:05:00.000Z", model: "claude-sonnet-5", inputTokens: 200 }),
  linhaAssistant({ sessionId: idSessaoJanelas, cwd: "E:\\qualquer", timestamp: "2026-08-15T16:10:00.000Z", model: "claude-opus-5", inputTokens: 300 }),
  linhaAssistant({ sessionId: idSessaoJanelas, cwd: "E:\\qualquer", timestamp: "2026-08-15T17:20:00.000Z", model: "claude-sonnet-5", inputTokens: 400 }),
  // Outside the 5h window (08h, same civil day) but within 7 days: +500.
  linhaAssistant({ sessionId: idSessaoJanelas, cwd: "E:\\qualquer", timestamp: "2026-08-15T08:00:00.000Z", model: "claude-sonnet-5", inputTokens: 500 }),
  // 3 days earlier, still within 7 civil days: +1000.
  linhaAssistant({ sessionId: idSessaoJanelas, cwd: "E:\\qualquer", timestamp: "2026-08-12T10:00:00.000Z", model: "claude-opus-5", inputTokens: 1000 }),
]);

const agoraJanelas = new Date("2026-08-15T19:00:00.000Z");
const j = await janelasDeConsumo(agoraJanelas, { raizTranscripts: raizJanelas });

ok(j.cincoHoras.tokens === 900, "janela de 5h soma so os buckets dentro da janela");
ok(j.seteDias.tokens === 2400, "janela de 7 dias idem");
// Task 11 gate finding 4 (2026-09-08): the label's boundary must be the
// bucket BEFORE the "in progress" one (which the label already names
// explicitly), never the same bucket twice. agora=19:00Z=16:00 BRT.
ok(j.cincoHoras.rotulo === "11:00 as 15:00, mais a hora em curso",
   "rotulo de 5h nao repete a hora em curso como se fosse o extremo do intervalo");
ok(j.seteDias.rotulo === "2026-08-08 as 2026-08-14, mais o dia em curso (fuso America/Sao_Paulo)",
   "rotulo de 7 dias nao repete o dia em curso como se fosse o extremo do intervalo");
ok(j.cincoHoras.porModelo.size === 2, "quebra por modelo: sessao que trocou de modelo no meio conta em 2 linhas");
ok(j.parcial === true, "a resposta se declara parcial (so esta maquina)");
ok(j.meta5hUsd === null, "meta nula sai nula: a UI nao desenha barra de progresso");
ok(j.meta7dUsd === null && j.metaTokens5h === null, "as 3 metas nulas por default saem nulas");
ok(typeof j.dataTabelaPrecos === "string" && j.dataTabelaPrecos.length > 0, "data da tabela de precos vem junto (rodape honesto)");
ok(j.raizTranscriptsAcessivel === true, "raiz acessivel: campo diz true (raiz real, temp dir criado no teste)");

// ---------------------------------------------------------------------------
// Task 11 gate finding 3 (2026-09-08): an inaccessible root must be
// distinguishable from "root OK, actually 0 tokens" -- both cases produced
// the same payload (tokens: 0, custoUsd: 0) before this change.
// ---------------------------------------------------------------------------

const raizInexistente = path.join(raizJanelas, "isto-nao-existe-de-verdade");
const jSemRaiz = await janelasDeConsumo(agoraJanelas, { raizTranscripts: raizInexistente });
ok(jSemRaiz.raizTranscriptsAcessivel === false, "raiz inacessivel: janelasDeConsumo propaga raizTranscriptsAcessivel false");
ok(jSemRaiz.cincoHoras.tokens === 0 && jSemRaiz.seteDias.tokens === 0,
   "raiz inacessivel: tokens ainda saem 0 (nao inventa numero), mas agora com o sinalizador que diz que nao e medicao real");

const resultadoSemRaiz = await listarSessoes({ raizTranscripts: raizInexistente, agora: agoraJanelas });
ok(resultadoSemRaiz.diagnostico.raizTranscriptsAcessivel === false, "raiz inacessivel: listarSessoes tambem propaga raizTranscriptsAcessivel false");

// ---------------------------------------------------------------------------
// Important B (window): a NON-standard service_tier must also zero out
// custoUsd in the window aggregation, with PER-WINDOW granularity -- a
// session that only contributes a bucket inside the 7-day window (outside
// the 5h one) can only contaminate the 7-day cost, never the 5h one (5h is
// always a subset of today's civil day, so the reverse -- contaminating 5h
// without contaminating 7d -- is impossible by construction, hence untested).
// ---------------------------------------------------------------------------

const idSessaoJanelasServiceTier7d = "66666666-0000-4000-8000-000000000000";
escreverTranscript(raizJanelas, idSessaoJanelasServiceTier7d, [
  // 2026-08-14T10:00Z: within the 7 civil days (limit 2026-08-08..2026-08-15),
  // outside the 5h window (14h-19h on the 15th).
  linhaAssistant({
    sessionId: idSessaoJanelasServiceTier7d,
    cwd: "E:\\qualquer",
    timestamp: "2026-08-14T10:00:00.000Z",
    model: "claude-sonnet-5", // TABLED on purpose
    inputTokens: 50,
    serviceTier: "batch",
  }),
]);

const jComServiceTier = await janelasDeConsumo(agoraJanelas, { raizTranscripts: raizJanelas });
ok(
  jComServiceTier.cincoHoras.custoUsd !== null,
  "Important B (janela): sessao com service_tier nao-standard FORA da janela de 5h nao contamina o custo estimavel de 5h"
);
ok(
  jComServiceTier.seteDias.custoUsd === null,
  "Important B (janela): a mesma sessao, DENTRO da janela de 7 dias, forca custo nao estimavel so nela"
);
ok(
  jComServiceTier.seteDias.tokens === j.seteDias.tokens + 50,
  "Important B (janela): tokens da sessao com service_tier nao-standard ainda somam no total, mesmo com custo nao estimavel"
);

// ---------------------------------------------------------------------------
// Important C (window): lib/transcripts.ts's same anomaly counters must
// also cross janelasDeConsumo -- the same lerSessao runs here, over a
// different universe of sessions than listarSessoes, and discarding the
// rest of the result there would discard it here too without this fix.
// ---------------------------------------------------------------------------

const raizJanelasAnomalias = novaRaizTemp();
const idSessaoJanelasAnomalias = "77777777-0000-4000-8000-000000000000";
const linhaJanelaSemChave = JSON.stringify({
  type: "assistant",
  sessionId: idSessaoJanelasAnomalias,
  cwd: "E:\\qualquer",
  timestamp: "2026-08-15T15:00:00.000Z",
  message: {
    model: "claude-sonnet-5",
    usage: {
      input_tokens: 30,
      output_tokens: 0,
      cache_read_input_tokens: 0,
      cache_creation_input_tokens: 0,
      cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
      service_tier: "standard",
    },
  },
});
escreverTranscript(raizJanelasAnomalias, idSessaoJanelasAnomalias, [linhaJanelaSemChave]);
const jAnomalias = await janelasDeConsumo(agoraJanelas, { raizTranscripts: raizJanelasAnomalias });
ok(
  jAnomalias.anomaliasTranscript.linhasSemChave === 1,
  "Important C (janela): janelasDeConsumo tambem expoe e agrega os contadores de anomalia de transcript"
);

// ---------------------------------------------------------------------------
// Task 11 gate finding 1 (2026-09-08): a model with ZERO tokens (e.g.,
// "<synthetic>") can't cost anything, so it can't singlehandedly knock the
// whole window's custoUsd down to null nor show up in modelosNaoTabelados.
// ---------------------------------------------------------------------------

const raizJanelasModeloZero = novaRaizTemp();
const idSessaoModeloZero = "99999999-0000-4000-8000-000000000000";
escreverTranscript(raizJanelasModeloZero, idSessaoModeloZero, [
  linhaAssistant({ sessionId: idSessaoModeloZero, cwd: "E:\\qualquer", timestamp: "2026-08-15T17:00:00.000Z", model: "claude-sonnet-5", inputTokens: 1_000_000 }),
  linhaAssistant({ sessionId: idSessaoModeloZero, cwd: "E:\\qualquer", timestamp: "2026-08-15T17:30:00.000Z", model: "<synthetic>", inputTokens: 0 }),
]);
const jModeloZero = await janelasDeConsumo(agoraJanelas, { raizTranscripts: raizJanelasModeloZero });
ok(
  jModeloZero.cincoHoras.custoUsd === 2,
  "modelo com zero token nao anula o custo estimavel da janela (so o sonnet, tabelado, conta)"
);
ok(
  jModeloZero.cincoHoras.modelosNaoTabelados.length === 0,
  "modelo com zero token nao entra na lista de modelos nao tabelados"
);

// ---------------------------------------------------------------------------
// spawnPid safety net (finding live, 2026-08-26): listarSessoes now tries
// to fill in spawnPid/bootAt via the sidecar when the row is presumed open
// and still has no PID -- not just classifying with what's already in the
// database. See the big comment in lib/sessoes.ts (start of listarSessoes)
// for the full account of the incident that motivated this.
// ---------------------------------------------------------------------------

const raizBackfillSpawnPid = novaRaizTemp();
const idSessaoBackfill = "88888888-0000-4000-8000-000000000000";
await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoBackfill,
    taskId: null,
    tituloJanela: "tarefa backfill spawnPid",
    cwd: "E:\\qualquer\\coisa\\backfill",
    spawnedAt: new Date("2026-08-20T10:00:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});
const caminhoSidecarBackfill = caminhoSidecarPid(idSessaoBackfill);
writeFileSync(caminhoSidecarBackfill, "54321\r\n");
let resultadoBackfill: Awaited<ReturnType<typeof listarSessoes>>;
try {
  resultadoBackfill = await listarSessoes({ agora, raizTranscripts: raizBackfillSpawnPid });
} finally {
  rmSync(caminhoSidecarBackfill, { force: true });
}
const sessaoBackfill = resultadoBackfill.sessoes.find((s) => s.claudeSessionId === idSessaoBackfill);
ok(
  sessaoBackfill?.motivo !== "sem_spawn_pid_registrado",
  "listarSessoes: sidecar existente preenche spawnPid NO MESMO poll (motivo deixa de ser 'sem_spawn_pid_registrado')"
);
const sessaoBackfillNoBanco = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: idSessaoBackfill } });
ok(
  sessaoBackfillNoBanco?.spawnPid === 54321,
  "listarSessoes: o backfill grava spawnPid de verdade no banco, nao so na memoria desta chamada"
);
ok(
  sessaoBackfillNoBanco?.bootAt instanceof Date,
  "listarSessoes: o backfill grava bootAt junto (mesma dupla que capturarSpawnPidBestEffort sempre grava)"
);

// Missing sidecar: stays without a PID, doesn't throw, doesn't change the
// diagnostic unexpectedly -- this is the "nothing to do" path (a session
// with no sidecar for any reason, including already genuinely closed).
const idSessaoSemBackfill = "88888888-1111-4000-8000-000000000000";
await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: idSessaoSemBackfill,
    taskId: null,
    tituloJanela: "tarefa sem sidecar pra backfill",
    cwd: "E:\\qualquer\\coisa\\sem-backfill",
    spawnedAt: new Date("2026-08-20T10:05:00.000Z"),
    spawnPid: null,
    bootAt: null,
  },
});
const resultadoSemBackfill = await listarSessoes({ agora, raizTranscripts: raizBackfillSpawnPid });
const sessaoSemBackfill = resultadoSemBackfill.sessoes.find((s) => s.claudeSessionId === idSessaoSemBackfill);
ok(
  sessaoSemBackfill?.motivo === "sem_spawn_pid_registrado",
  "listarSessoes: sem sidecar, continua indeterminada por falta de spawnPid, como antes"
);
const sessaoSemBackfillNoBanco = await prisma.sessaoClaude.findUnique({
  where: { claudeSessionId: idSessaoSemBackfill },
});
ok(sessaoSemBackfillNoBanco?.spawnPid === null, "listarSessoes: sem sidecar, spawnPid continua null no banco");

// ---------------------------------------------------------------------------
// Marco 1: "aguardando aprovacao" (sidecar do hook Notification). O estado
// some quando o mtime do transcript passa o do sidecar.
// ---------------------------------------------------------------------------

const sidecarBase = { desdeMs: 1_000_000, mtimeMs: 1_000_000, mensagem: "Claude precisa da sua permissao" };
const UM_DIA_MS = 24 * 60 * 60 * 1000;
const agoraPerto = sidecarBase.mtimeMs + 60_000; // sidecar de 1 minuto
ok(avaliarAguardandoAprovacao(null, 5_000_000, agoraPerto) === null, "aprovacao: sem sidecar -> nao aguarda");
ok(
  avaliarAguardandoAprovacao(sidecarBase, 999_000, agoraPerto)?.mensagem === "Claude precisa da sua permissao",
  "aprovacao: transcript mais velho que o sidecar -> aguarda"
);
ok(avaliarAguardandoAprovacao(sidecarBase, 1_000_000, agoraPerto) !== null, "aprovacao: mtimes iguais -> ainda aguarda (so some quando o transcript PASSA)");
ok(avaliarAguardandoAprovacao(sidecarBase, 1_000_001, agoraPerto) === null, "aprovacao: transcript escrito depois do sidecar -> estado some");
ok(avaliarAguardandoAprovacao(sidecarBase, null, agoraPerto) !== null, "aprovacao: sem transcript e sidecar recente (1 min) -> continua aguardando");
ok(
  avaliarAguardandoAprovacao(sidecarBase, null, sidecarBase.mtimeMs + UM_DIA_MS) !== null,
  "aprovacao: sem transcript e sidecar exatamente 24 h -> ainda aguarda (limite inclusivo)"
);
ok(
  avaliarAguardandoAprovacao(sidecarBase, null, sidecarBase.mtimeMs + UM_DIA_MS + 1) === null,
  "aprovacao: sem transcript e sidecar com mais de 24 h -> NAO aguarda (card fantasma)"
);
ok(
  avaliarAguardandoAprovacao(sidecarBase, 999_000, sidecarBase.mtimeMs + UM_DIA_MS * 3)?.mensagem === "Claude precisa da sua permissao",
  "aprovacao: transcript velho com sidecar de 3 dias -> continua aguardando (regra de 24 h so vale sem transcript)"
);
ok(
  avaliarAguardandoAprovacao(sidecarBase, 0, agoraPerto)?.desde.getTime() === 1_000_000,
  "aprovacao: `desde` vem do sidecar"
);

const dirAprovacao = novaRaizTemp();
const idAprovPendente = "aaaaaaaa-0000-4000-8000-000000000001";
const idAprovResolvida = "aaaaaaaa-0000-4000-8000-000000000002";
const idAprovSemSidecar = "aaaaaaaa-0000-4000-8000-000000000003";
const agoraAprov = new Date("2026-11-13T12:00:00.000Z");
const raizAprov = novaRaizTemp();
const cwdAprov = "E:\qualquer\aprovacao-teste";

function gravarSidecarAprov(id: string, at: string, mtime: Date): void {
  const f = path.join(dirAprovacao, `${id}.json`);
  writeFileSync(f, JSON.stringify({ session_id: id, at, message: "Claude precisa da sua permissao" }), "utf-8");
  utimesSync(f, mtime, mtime);
}
const mtimeSidecar = new Date(agoraAprov.getTime() - 10 * 60 * 1000);
gravarSidecarAprov(idAprovPendente, mtimeSidecar.toISOString(), mtimeSidecar);
gravarSidecarAprov(idAprovResolvida, mtimeSidecar.toISOString(), mtimeSidecar);

const lido = await lerSidecarAprovacaoBestEffort(idAprovPendente, dirAprovacao);
ok(lido?.mensagem === "Claude precisa da sua permissao" && lido.desdeMs === mtimeSidecar.getTime(), "aprovacao: leitor le `at` e `message` do JSON do hook");
ok((await lerSidecarAprovacaoBestEffort(idAprovSemSidecar, dirAprovacao)) === null, "aprovacao: sidecar ausente -> null, sem lancar");
ok((await lerSidecarAprovacaoBestEffort("../etc/passwd", dirAprovacao)) === null, "aprovacao: session id forjado e recusado");
writeFileSync(path.join(dirAprovacao, "aaaaaaaa-0000-4000-8000-0000000000ff.json"), "{nao e json", "utf-8");
ok((await lerSidecarAprovacaoBestEffort("aaaaaaaa-0000-4000-8000-0000000000ff", dirAprovacao)) === null, "aprovacao: JSON invalido -> null, sem lancar");

// Integracao via listarSessoes (sessoes orfas: so transcript, sem linha no banco).
for (const id of [idAprovPendente, idAprovResolvida, idAprovSemSidecar]) {
  escreverTranscript(raizAprov, id, [
    linhaAssistant({ sessionId: id, cwd: cwdAprov, timestamp: "2026-11-13T11:00:00.000Z", model: "claude-sonnet-5", inputTokens: 5 }),
  ]);
}
// pendente: transcript ANTES do sidecar; resolvida: transcript DEPOIS do sidecar.
const antesDoSidecar = new Date(mtimeSidecar.getTime() - 60 * 1000);
const depoisDoSidecar = new Date(mtimeSidecar.getTime() + 60 * 1000);
utimesSync(caminhoTranscriptDeTeste(raizAprov, idAprovPendente), antesDoSidecar, antesDoSidecar);
utimesSync(caminhoTranscriptDeTeste(raizAprov, idAprovResolvida), depoisDoSidecar, depoisDoSidecar);
utimesSync(caminhoTranscriptDeTeste(raizAprov, idAprovSemSidecar), antesDoSidecar, antesDoSidecar);

const { sessoes: sessoesAprov } = await listarSessoes({
  agora: agoraAprov,
  raizTranscripts: raizAprov,
  bootAtual: bootAtualDeTeste,
  diretorioAprovacao: dirAprovacao,
});
const porIdAprov = (id: string) => sessoesAprov.find((x) => x.claudeSessionId === id);
ok(porIdAprov(idAprovPendente)?.aguardandoAprovacao?.mensagem === "Claude precisa da sua permissao", "listarSessoes: sidecar mais novo que o transcript -> aguardandoAprovacao preenchido");
ok(porIdAprov(idAprovResolvida)?.aguardandoAprovacao === null, "listarSessoes: transcript passou o sidecar -> aguardandoAprovacao null");
ok(porIdAprov(idAprovSemSidecar)?.aguardandoAprovacao === null, "listarSessoes: sem sidecar -> aguardandoAprovacao null");

rmSync(dirAprovacao, { recursive: true, force: true });
rmSync(raizAprov, { recursive: true, force: true });

// listarPendentesAprovacao (varredura leve do job): usa o transcript_path do sidecar.
const dirPend = novaRaizTemp();
const idPendA = "bbbbbbbb-0000-4000-8000-00000000000a";
const idPendB = "bbbbbbbb-0000-4000-8000-00000000000b";
const tsA = path.join(dirPend, "a.jsonl");
const tsB = path.join(dirPend, "b.jsonl");
writeFileSync(tsA, "{}");
writeFileSync(tsB, "{}");
const mSide = new Date("2026-11-13T10:00:00.000Z");
utimesSync(tsA, new Date(mSide.getTime() - 60_000), new Date(mSide.getTime() - 60_000)); // antes: aguardando
utimesSync(tsB, new Date(mSide.getTime() + 60_000), new Date(mSide.getTime() + 60_000)); // depois: resolvida
for (const [id, tp] of [[idPendA, tsA], [idPendB, tsB]] as const) {
  const f = path.join(dirPend, `${id}.json`);
  writeFileSync(f, JSON.stringify({ session_id: id, at: mSide.toISOString(), transcript_path: tp, cwd: "E:/x", message: "m" }));
  utimesSync(f, mSide, mSide);
}
const pend = await listarPendentesAprovacao(dirPend);
ok(pend.length === 1 && pend[0].claudeSessionId === idPendA && pend[0].cwd === "E:/x", "varredura leve: so a sessao cujo transcript nao passou o sidecar");
ok((await listarPendentesAprovacao(path.join(dirPend, "inexistente"))).length === 0, "varredura leve: pasta ausente -> lista vazia");
rmSync(dirPend, { recursive: true, force: true });

// Sessao CONHECIDA (linha no banco) fora da janela de varredura de mtime: a API
// precisa usar o transcript_path do sidecar, como a varredura leve do job, senao o
// card fica preso em "aguardando" para sempre (achado de 25/11/2026: 3 de 12 cards).
const dirForaJanela = novaRaizTemp();
const raizForaJanela = novaRaizTemp(); // vazia: nenhum transcript na janela
const mSideFora = new Date("2026-11-11T14:00:00.000Z");
const agoraFora = new Date("2026-11-25T12:00:00.000Z");
const casosFora = [
  { id: "cccccccc-0000-4000-8000-00000000000a", transcript: "depois" as const, esperaAguardando: false, rotulo: "transcript do sidecar mais novo -> resolvida" },
  { id: "cccccccc-0000-4000-8000-00000000000b", transcript: "antes" as const, esperaAguardando: true, rotulo: "transcript do sidecar mais velho -> segue aguardando" },
  { id: "cccccccc-0000-4000-8000-00000000000c", transcript: "ausente" as const, esperaAguardando: false, rotulo: "transcript ausente e sidecar de 14 dias -> NAO aguarda (decisao do usuário: sidecar sem transcript com mais de 24 h)" },
  { id: "cccccccc-0000-4000-8000-00000000000d", transcript: "ausente" as const, mtimeSidecar: new Date(agoraFora.getTime() - 60 * 60 * 1000), esperaAguardando: true, rotulo: "transcript ausente e sidecar de 1 h -> segue aguardando" },
];
for (const c of casosFora) {
  const mSideCaso: Date = ("mtimeSidecar" in c ? c.mtimeSidecar : undefined) ?? mSideFora;
  await prisma.sessaoClaude.create({
    data: { claudeSessionId: c.id, taskId: null, tituloJanela: `fora da janela ${c.id.slice(-1)}`, cwd: "E:\\qualquer\\fora-janela", spawnedAt: new Date("2026-11-11T13:00:00.000Z"), spawnPid: null, bootAt: null },
  });
  const tp = path.join(dirForaJanela, `${c.id}.jsonl`);
  if (c.transcript !== "ausente") {
    writeFileSync(tp, "{}");
    const t = new Date(mSideCaso.getTime() + (c.transcript === "depois" ? 60_000 : -60_000));
    utimesSync(tp, t, t);
  }
  const f = path.join(dirForaJanela, `${c.id}.json`);
  writeFileSync(f, JSON.stringify({ session_id: c.id, at: mSideCaso.toISOString(), transcript_path: tp, cwd: "E:/x", message: "m" }));
  utimesSync(f, mSideCaso, mSideCaso);
}
const { sessoes: sessoesFora } = await listarSessoes({
  agora: agoraFora,
  raizTranscripts: raizForaJanela,
  bootAtual: bootAtualDeTeste,
  diretorioAprovacao: dirForaJanela,
});
for (const c of casosFora) {
  const s = sessoesFora.find((x) => x.claudeSessionId === c.id);
  ok((s?.aguardandoAprovacao !== null && s?.aguardandoAprovacao !== undefined) === c.esperaAguardando, `listarSessoes fora da janela: ${c.rotulo}`);
}
rmSync(dirForaJanela, { recursive: true, force: true });
rmSync(raizForaJanela, { recursive: true, force: true });

report();
