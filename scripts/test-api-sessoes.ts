import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { ok, report, resetTestDb } from "./test-helpers.ts";

// TAREFAS_CLAUDE_PROJECTS_DIR (lib/transcripts.ts) is a MODULE-level const,
// resolved once on import, and needs to be set BEFORE any import (static or
// dynamic) that touches lib/transcripts.ts (directly or via
// lib/sessoes.ts). Points to a real, temporary folder (never the real
// ~/.claude/projects), where this file writes a fixture transcript for the
// "with real data" step below.
const raizTranscripts = mkdtempSync(path.join(tmpdir(), "tarefas-test-api-sessoes-"));
process.env.TAREFAS_CLAUDE_PROJECTS_DIR = raizTranscripts;

resetTestDb("./prisma/tarefas.api-sessoes-test.db");

const { NextRequest } = await import("next/server");
const { GET: getSessoes } = await import("../app/api/sessoes/route.ts");
const { GET: getMetas, PATCH: patchMetas } = await import("../app/api/settings/metas/route.ts");
const { prisma } = await import("../lib/prisma.ts");
const { PORTA_SERVIDOR } = await import("../lib/originGuard.ts");
const { listarSessoes, janelasDeConsumo } = await import("../lib/sessoes.ts");

const ORIGEM_VALIDA = `http://localhost:${PORTA_SERVIDOR}`;

// ---------------------------------------------------------------------------
// GET /api/sessoes with real data: a known session (SessaoClaude) already
// closed (avoids any call to powershell.exe/identity) + a real transcript
// written to the fixture root, to prove the route returns computed
// tokens/cost AND that the porModelo Map (lib/sessoes.ts) survives the
// JSON.stringify -> NextResponse.json -> .json() round trip (a Map with no
// toJSON would silently become "{}" if the route didn't convert it to an
// object before responding).
// ---------------------------------------------------------------------------

const SESSION_ID_COM_DADO = "11111111-1111-4111-8111-111111111111";
const agoraFixo = new Date();

function linhaAssistant(sessionId: string, cwd: string, timestamp: string): string {
  return JSON.stringify({
    type: "assistant",
    sessionId,
    cwd,
    timestamp,
    message: {
      id: `msg-api-sessoes-${sessionId}`,
      model: "claude-sonnet-5",
      usage: {
        input_tokens: 1000,
        output_tokens: 500,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
        service_tier: "standard",
      },
    },
  });
}

const pastaProjeto = path.join(raizTranscripts, "E--projeto-teste");
mkdirSync(pastaProjeto, { recursive: true });
writeFileSync(
  path.join(pastaProjeto, `${SESSION_ID_COM_DADO}.jsonl`),
  linhaAssistant(SESSION_ID_COM_DADO, "E:\\projeto-teste", agoraFixo.toISOString()) + "\n"
);

await prisma.sessaoClaude.create({
  data: {
    claudeSessionId: SESSION_ID_COM_DADO,
    tituloJanela: "Sessão de teste (api-sessoes)",
    cwd: "E:\\projeto-teste",
    spawnPid: null,
    bootAt: null,
    encerradaEm: agoraFixo, // already closed: never triggers confirmarIdentidadeProcessos (no powershell.exe in the test)
  },
});

const resSessoes = await getSessoes(new Request("http://localhost/api/sessoes"));
ok(resSessoes.status === 200, "GET /api/sessoes retorna 200 com dado real presente");
const bodySessoes = await resSessoes.json();

ok(Array.isArray(bodySessoes.sessoes), "resposta tem 'sessoes' (array)");
ok(bodySessoes.diagnostico !== undefined && typeof bodySessoes.diagnostico === "object", "resposta tem 'diagnostico'");
ok(
  bodySessoes.diagnostico.anomaliasTranscript !== undefined,
  "diagnostico tem 'anomaliasTranscript' (agregado de lib/transcripts.ts)"
);
ok(bodySessoes.janelas !== undefined, "resposta tem 'janelas'");
ok(bodySessoes.janelas.parcial === true, "janelas.parcial é sempre true (rodapé 'só esta máquina')");
ok(typeof bodySessoes.janelas.dataTabelaPrecos === "string", "janelas tem dataTabelaPrecos");

const linhaFixture = bodySessoes.sessoes.find((s: any) => s.claudeSessionId === SESSION_ID_COM_DADO);
ok(linhaFixture !== undefined, "sessao da fixture aparece no array");
ok(linhaFixture.origemApp === true, "sessao da fixture tem origemApp true (tem SessaoClaude)");
ok(linhaFixture.estado === "encerrada", "sessao da fixture está encerrada (encerradaEm preenchido)");
ok(linhaFixture.tokens === 1500, "sessao da fixture soma tokens do transcript real (1000 input + 500 output)");
ok(linhaFixture.custoUsd !== null && linhaFixture.custoUsd > 0, "sessao da fixture tem custoUsd calculado (modelo tabelado)");

// Live proof that the porModelo Map didn't silently become "{}": cincoHoras
// is the window that contains "now" by construction (the transcript was
// written with timestamp = agoraFixo).
const porModelo5h = bodySessoes.janelas.cincoHoras.porModelo;
ok(
  typeof porModelo5h === "object" && !Array.isArray(porModelo5h),
  "janelas.cincoHoras.porModelo é um objeto plano (Map serializado), não um array nem undefined"
);
ok(
  porModelo5h["claude-sonnet-5"] !== undefined && porModelo5h["claude-sonnet-5"].input === 1000,
  "janelas.cincoHoras.porModelo['claude-sonnet-5'] preserva os tokens reais (Map -> objeto não perdeu dado)"
);

// ---------------------------------------------------------------------------
// Graceful degradation: a NONEXISTENT transcript root never throws, always
// returns "no data" (never a 500). TAREFAS_CLAUDE_PROJECTS_DIR was already
// resolved (module-level const) to the fixture root above, so this test
// calls listarSessoes/janelasDeConsumo DIRECTLY with an explicit
// raizTranscripts override (the same test injection lib/sessoes.ts already
// exposes); it's the same code path the route uses underneath, just
// without needing to restart the process to reassign the module const.
// Proves the guarantee that the route (with no try/catch at all, see
// app/api/sessoes/route.ts) never has to handle an exception from here:
// the base layer already doesn't throw.
// ---------------------------------------------------------------------------

const raizInexistente = path.join(tmpdir(), `tarefas-nao-existe-${Date.now()}`);

let lancouListar = false;
let resultadoListarComRaizRuim: Awaited<ReturnType<typeof listarSessoes>> | undefined;
try {
  resultadoListarComRaizRuim = await listarSessoes({ agora: agoraFixo, raizTranscripts: raizInexistente });
} catch {
  lancouListar = true;
}
ok(!lancouListar, "listarSessoes com raizTranscripts inexistente nunca lança (base da garantia 'nunca 500' da rota)");
ok(
  resultadoListarComRaizRuim !== undefined && Array.isArray(resultadoListarComRaizRuim.sessoes),
  "listarSessoes com raiz inexistente ainda devolve o formato esperado (sessoes é array)"
);

let lancouJanelas = false;
try {
  await janelasDeConsumo(agoraFixo, { raizTranscripts: raizInexistente });
} catch {
  lancouJanelas = true;
}
ok(!lancouJanelas, "janelasDeConsumo com raizTranscripts inexistente nunca lança");

// The route itself, called again (uses the real fixture root resolved on
// import, not the nonexistent one above, which is only tested directly
// against the lib): still 200, proves a second call doesn't regress.
const resSessoes2 = await getSessoes(new Request("http://localhost/api/sessoes"));
ok(resSessoes2.status === 200, "GET /api/sessoes: segunda chamada continua 200");

// ---------------------------------------------------------------------------
// GET/PATCH /api/settings/metas
// ---------------------------------------------------------------------------

const resMetasInicial = await getMetas();
ok(resMetasInicial.status === 200, "GET /api/settings/metas retorna 200");
const bodyMetasInicial = await resMetasInicial.json();
ok(bodyMetasInicial.metaCusto5hUsd === null, "meta5h começa null (default)");
ok(bodyMetasInicial.metaCusto7dUsd === null, "meta7d começa null (default)");
ok(bodyMetasInicial.metaTokens5h === null, "metaTokens5h começa null (default)");

// Malformed JSON -> 400, never 500.
const resPatchMalformado = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: "{invalido",
  })
);
ok(resPatchMalformado.status === 400, "PATCH com JSON malformado retorna 400");

// A negative goal -> 400 (a binding rule from the brief), even with a valid origin.
const resPatchNegativo = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaCusto5hUsd: -5 }),
  })
);
ok(resPatchNegativo.status === 400, "PATCH com meta negativa retorna 400");

const resPatchNegativoTokens = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaTokens5h: -100 }),
  })
);
ok(resPatchNegativoTokens.status === 400, "PATCH com metaTokens5h negativo retorna 400");

// Wrong type (string instead of number) -> 400.
const resPatchTipoErrado = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaCusto5hUsd: "dez" }),
  })
);
ok(resPatchTipoErrado.status === 400, "PATCH com meta como string retorna 400");

// Cross-site origin -> 403, even with a valid body (mutable route, defense
// in depth just like abrir-claude/route.ts).
const resPatchOrigemHostil = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ metaCusto5hUsd: 10 }),
  })
);
ok(resPatchOrigemHostil.status === 403, "PATCH com Origin cross-site retorna 403");

// Valid PATCH: sets all 3 goals.
const resPatchValido = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaCusto5hUsd: 10.5, metaCusto7dUsd: 100, metaTokens5h: 500000 }),
  })
);
ok(resPatchValido.status === 200, "PATCH válido retorna 200");
const bodyPatchValido = await resPatchValido.json();
ok(bodyPatchValido.metaCusto5hUsd === 10.5, "PATCH válido persiste metaCusto5hUsd");
ok(bodyPatchValido.metaCusto7dUsd === 100, "PATCH válido persiste metaCusto7dUsd");
ok(bodyPatchValido.metaTokens5h === 500000, "PATCH válido persiste metaTokens5h");

// Partial update: only metaCusto5hUsd changes, the other two stay as they
// were left by the previous PATCH (a missing field is never treated as null).
const resPatchParcial = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaCusto5hUsd: 20 }),
  })
);
ok(resPatchParcial.status === 200, "PATCH parcial retorna 200");
const bodyPatchParcial = await resPatchParcial.json();
ok(bodyPatchParcial.metaCusto5hUsd === 20, "PATCH parcial atualiza só o campo enviado");
ok(bodyPatchParcial.metaCusto7dUsd === 100, "PATCH parcial não mexe em metaCusto7dUsd (campo ausente)");
ok(bodyPatchParcial.metaTokens5h === 500000, "PATCH parcial não mexe em metaTokens5h (campo ausente)");

// ?resumo=contagem (agenda): só o número do selo, sem a lista de ~1 MB.
const resResumo = await getSessoes(new Request("http://localhost/api/sessoes?resumo=contagem"));
const bodyResumo = await resResumo.json();
ok(resResumo.status === 200 && typeof bodyResumo.contagemAbertaParada === "number", "resumo=contagem devolve contagemAbertaParada numérico");
ok(Object.keys(bodyResumo).length === 1 && bodyResumo.sessoes === undefined, "resumo=contagem não devolve a lista de sessões nem janelas");
ok(JSON.stringify(bodyResumo).length < 100, "resumo=contagem é minúsculo");
const resCompleta = await getSessoes(new Request("http://localhost/api/sessoes"));
ok(Array.isArray((await resCompleta.json()).sessoes), "sem o parâmetro, a resposta completa continua igual");

// explicit null CLEARS the goal (design §7.3: it's how the user turns off the bar).
const resPatchNull = await patchMetas(
  new NextRequest("http://localhost/api/settings/metas", {
    method: "PATCH",
    headers: { origin: ORIGEM_VALIDA },
    body: JSON.stringify({ metaCusto5hUsd: null }),
  })
);
ok(resPatchNull.status === 200, "PATCH com null explícito retorna 200 (não é erro de validação)");
const bodyPatchNull = await resPatchNull.json();
ok(bodyPatchNull.metaCusto5hUsd === null, "PATCH com null explícito limpa a meta (nunca vira 0)");
ok(bodyPatchNull.metaCusto7dUsd === 100, "PATCH com null num campo não mexe nos outros");

// Checks that reading via GET reflects exactly what the PATCH persisted
// (the single source of truth is the database, not the body the PATCH returns).
const resMetasFinal = await getMetas();
const bodyMetasFinal = await resMetasFinal.json();
ok(bodyMetasFinal.metaCusto5hUsd === null, "GET após limpar reflete null");
ok(bodyMetasFinal.metaCusto7dUsd === 100, "GET reflete o valor persistido de metaCusto7dUsd");
ok(bodyMetasFinal.metaTokens5h === 500000, "GET reflete o valor persistido de metaTokens5h");

report();
