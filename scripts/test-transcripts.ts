import path from "node:path";
import { fileURLToPath } from "node:url";
import { mkdtempSync, mkdirSync, writeFileSync, appendFileSync, truncateSync, statSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { ok, report } from "./test-helpers.ts";
import { parseTranscriptStream, lerSessao, listarSessoesRecentes, sessionIdValido, limparCacheDescobertaTranscripts } from "../lib/transcripts.ts";
import { somaTokens, custoUsd } from "../lib/custoTokens.ts";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const FIXTURES_DIR = path.join(__dirname, "fixtures", "transcripts");

async function parseTranscriptFixture(nomeRelativo: string) {
  return parseTranscriptStream(path.join(FIXTURES_DIR, nomeRelativo));
}

// Explicit exception from the brief's Step 2 (Task 3): MANUAL composition
// of two already-known fixture files, just for a single combined-total-per-
// session assertion. General discovery via glob of <sessionId>.jsonl plus
// <sessionId>/subagents/*.jsonl for ANY session is Task 4 (incremental
// cache + cross-file discovery), out of this function's scope.
async function lerSessaoCompleta(sessionIdPai: string, opts: { raiz: string }) {
  if (sessionIdPai !== "abc-123") {
    throw new Error("lerSessaoCompleta e um helper de teste hardcoded pra fixture abc-123");
  }
  const principal = await parseTranscriptStream(path.join(opts.raiz, "simples.jsonl"));
  const subagente = await parseTranscriptStream(path.join(opts.raiz, "subagents", "agent-abc.jsonl"));

  // `tokens` sums over the LIST of parsed files, never over two
  // pre-separated locals that also feed the assertion: if it did, the
  // test's comparison would reduce to "a+b === a+b" (never fails, not even
  // for a parser that zeroes everything out). The test compares `tokens`
  // against an expected value calculated by hand from the fixture itself (see main()).
  const arquivos = [principal, subagente];
  const tokens = arquivos.reduce((soma, ag) => soma + somaTokens(ag.total), 0);

  return {
    tokens,
    principal,
    subagente,
    // subagente.turnos is always 0 here: every line in agent-abc.jsonl has
    // isSidechain true, so it falls into subagente.subagentes, never into
    // subagente.turnos. Summing both fields then doesn't inflate the count:
    // it's the same guarantee Task 4 needs to not inflate the window.
    turnos: principal.turnos + subagente.turnos,
    turnosPrincipal: principal.turnos,
  };
}

// ---------------------------------------------------------------------------
// Task 4: discovery by sessionId (never by cwd) + incremental cache.
// ---------------------------------------------------------------------------

let contadorMsg = 0;

// Generates a minimal, valid assistant line for Task 4's synthetic test
// fixture (doesn't reuse Task 3's static fixtures: here the test NEEDS to
// control the file's writing/appending/truncation in real time).
function linhaAssistant(opts: {
  sessionId: string;
  msgId?: string;
  input?: number;
  output?: number;
  isSidechain?: boolean;
}): string {
  contadorMsg++;
  return JSON.stringify({
    type: "assistant",
    sessionId: opts.sessionId,
    cwd: opts.isSidechain ? "E:\\qualquer\\worktree" : "E:\\qualquer\\projeto",
    isSidechain: opts.isSidechain ?? undefined,
    timestamp: "2026-08-20T10:00:00.000Z",
    message: {
      id: opts.msgId ?? `msg-auto-${contadorMsg}`,
      model: "claude-sonnet-5",
      usage: {
        input_tokens: opts.input ?? 100,
        output_tokens: opts.output ?? 50,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        cache_creation: { ephemeral_5m_input_tokens: 0, ephemeral_1h_input_tokens: 0 },
        service_tier: "standard",
      },
    },
  });
}

function novaRaizTemp(): string {
  return mkdtempSync(path.join(tmpdir(), "tarefas-transcripts-"));
}

async function testDescobertaECacheIncremental() {
  const dir = novaRaizTemp();
  const sessionId = "abc12345-6789-4bcd-9ef0-123456789abc"; // valid format (36 chars), NOT "abc-123"
  const pastaProjeto = path.join(dir, "E--x-y"); // arbitrary folder name -- never derived from cwd
  mkdirSync(pastaProjeto, { recursive: true });
  const arquivo = path.join(pastaProjeto, `${sessionId}.jsonl`);

  // LINHAS_1: 2 distinct responses.
  writeFileSync(
    arquivo,
    [
      linhaAssistant({ sessionId, msgId: "msg-1", input: 100, output: 40 }),
      linhaAssistant({ sessionId, msgId: "msg-2", input: 120, output: 60 }),
    ].join("\n") + "\n"
  );
  const tamanhoAposLinhas1 = statSync(arquivo).size;

  const a1 = await lerSessao(sessionId, { raiz: dir });
  ok(a1 !== null && a1.turnos === 2, "primeira leitura: 2 respostas viram 2 turnos");

  // + LINHAS_2: 1 new response, appended (not rewritten).
  appendFileSync(arquivo, linhaAssistant({ sessionId, msgId: "msg-3", input: 90, output: 30 }) + "\n");
  const tamanhoTotal = statSync(arquivo).size;

  const a2 = await lerSessao(sessionId, { raiz: dir });
  ok(a2 !== null && a2.turnos === 3, "leitura incremental soma o delta (2 -> 3)");
  ok(
    a2 !== null && a2.bytesLidos > 0 && a2.bytesLidos < tamanhoTotal,
    "so a cauda foi lida na segunda vez (bytesLidos > 0 e bem menor que o arquivo inteiro)"
  );

  // Important 3 (review): no test until now called lerSessao twice WITHOUT
  // writing anything between calls; the cache's most cache-friendly branch
  // (unchanged file = zero bytes of I/O) had no dedicated assertion. Calls
  // again without touching the file and confirms bytesLidos === 0.
  const a2Repetido = await lerSessao(sessionId, { raiz: dir });
  ok(
    a2Repetido !== null && a2Repetido.bytesLidos === 0,
    "arquivo inalterado (mesmo size+mtime): segunda chamada sem escrita no meio le 0 bytes"
  );
  ok(
    a2Repetido !== null && a2Repetido.turnos === 3,
    "arquivo inalterado: cache devolve o mesmo agregado (3 turnos), nao perde nem duplica"
  );

  // Appends HALF a group: 2 lines with the SAME message.id (msg-4), like a
  // thinking+text block from the same response arriving in parts. Dedup
  // needs to collapse the two into just 1 new turn, even if the previous
  // read stopped exactly at the boundary before this group.
  appendFileSync(
    arquivo,
    [
      linhaAssistant({ sessionId, msgId: "msg-4", input: 200, output: 10 }),
      linhaAssistant({ sessionId, msgId: "msg-4", input: 200, output: 10 }),
    ].join("\n") + "\n"
  );

  const a3 = await lerSessao(sessionId, { raiz: dir });
  ok(
    a3 !== null && a3.turnos === 4,
    "grupo de message.id partido entre duas leituras conta 1 vez so (3 -> 4, nao 3 -> 5)"
  );

  // Shrinks the file back to its size after LINHAS_1 (simulates
  // compaction/rotation): cache must invalidate and re-read the whole
  // thing, never guess from the old offset (which now points past EOF).
  truncateSync(arquivo, tamanhoAposLinhas1);
  const a4 = await lerSessao(sessionId, { raiz: dir });
  ok(a4 !== null && a4.releituraCompleta === true, "arquivo que encolheu invalida o cache e rele inteiro");

  const semArquivo = await lerSessao("00000000-0000-4000-8000-000000000000", { raiz: dir });
  ok(semArquivo === null, "sessao sem arquivo devolve null, nao lanca");

  rmSync(dir, { recursive: true, force: true });
}

// Critical (review): reproduces the reviewer's finding -- a PRINCIPAL file
// (old format) with a normal line mixed with an inline `isSidechain: true`
// line. Before the fix, `lerSessao` decided principal-vs-subagent purely by
// the file's TYPE (candidato.tipo === "principal"), so the whole `ag.total`
// (which already includes the subagent slice) became `tokensPrincipal`,
// and the principal file's `ag.subagentes`/`ag.totalSubagentes` got thrown
// away. Exact repro from the reviewer: 1 normal line (10 output tokens) + 1
// inline-sidechain line (90 output tokens) in the SAME principal file.
// Expected: turnos=1, subagentes=1, tokensPrincipal.output=10,
// tokensSubagentes.output=90 (never 100/0).
async function testSplitPrincipalSubagenteDentroDoMesmoArquivo() {
  const dir = novaRaizTemp();
  const sessionId = "10101010-2020-4030-8040-505060607070";
  const pastaProjeto = path.join(dir, "projeto-inline-sidechain");
  mkdirSync(pastaProjeto, { recursive: true });
  const arquivo = path.join(pastaProjeto, `${sessionId}.jsonl`);

  writeFileSync(
    arquivo,
    [
      linhaAssistant({ sessionId, msgId: "msg-normal-1", input: 0, output: 10 }),
      linhaAssistant({ sessionId, msgId: "msg-sidechain-1", input: 0, output: 90, isSidechain: true }),
    ].join("\n") + "\n"
  );

  const resultado = await lerSessao(sessionId, { raiz: dir });
  ok(resultado !== null, "arquivo principal com linha inline-sidechain e encontrado");
  ok(resultado !== null && resultado.turnos === 1, "split inline: 1 turno principal (a linha normal, so ela)");
  ok(resultado !== null && resultado.subagentes === 1, "split inline: 1 turno de subagente (a linha isSidechain), nao 0");
  ok(
    resultado !== null && resultado.tokensPrincipal.output === 10,
    "split inline: tokensPrincipal.output = 10 (so a linha normal), nunca 100"
  );
  ok(
    resultado !== null && resultado.tokensSubagentes.output === 90,
    "split inline: tokensSubagentes.output = 90 (a linha isSidechain), nunca 0"
  );

  rmSync(dir, { recursive: true, force: true });
}

async function testValidacaoSessionId() {
  ok(sessionIdValido("abc12345-6789-4bcd-9ef0-123456789abc"), "36 chars hex+hifen: valido");
  ok(!sessionIdValido("abc-123"), "id curto (formato de exemplo do brief, nao id real): invalido");
  ok(!sessionIdValido("../../../../etc/passwd"), "tentativa de path traversal: invalido (nunca vira path)");

  // An invalid sessionId must return null BEFORE any disk access -- passes a
  // root that doesn't even exist, and it still must not throw.
  const resultado = await lerSessao("nao-existe", { raiz: "/caminho/que/nao/existe/nunca" });
  ok(resultado === null, "sessionId invalido devolve null sem tocar disco (raiz inexistente nao importa)");
}

async function testDescobertaDoisGlobsEDivergencia() {
  const dir = novaRaizTemp();
  const sessionId = "11111111-2222-4333-8444-555555555555";
  const outroSessionId = "99999999-8888-4777-8666-555555555555";
  const pastaProjeto = path.join(dir, "outro--projeto--qualquer");
  mkdirSync(pastaProjeto, { recursive: true });

  writeFileSync(
    path.join(pastaProjeto, `${sessionId}.jsonl`),
    linhaAssistant({ sessionId, msgId: "principal-1", input: 300, output: 100 }) + "\n"
  );

  const subagentsDir = path.join(pastaProjeto, sessionId, "subagents");
  mkdirSync(subagentsDir, { recursive: true });

  // Subagent whose sessionId field (from inside the line) MATCHES the
  // parent -- must go into the aggregate.
  writeFileSync(
    path.join(subagentsDir, "agent-ok.jsonl"),
    linhaAssistant({ sessionId, msgId: "sub-ok-1", input: 500, output: 200, isSidechain: true }) + "\n"
  );

  // Subagent whose DIRECTORY suggests it belongs to `sessionId`, but the
  // sessionId field inside the line is different. The directory name is
  // just a candidate (design SS5.1): the field is what decides, and the
  // divergence gets surfaced, not silenced.
  writeFileSync(
    path.join(subagentsDir, "agent-divergente.jsonl"),
    linhaAssistant({ sessionId: outroSessionId, msgId: "sub-div-1", input: 999, output: 999, isSidechain: true }) +
      "\n"
  );

  const resultado = await lerSessao(sessionId, { raiz: dir });
  ok(resultado !== null, "sessao com fio principal + subagentes e encontrada");
  ok(
    resultado !== null && somaTokens(resultado.tokensSubagentes) === 700,
    "so o subagente cujo campo sessionId bate entra no total de subagentes (500+200=700, nao soma o divergente)"
  );
  ok(
    resultado !== null && resultado.divergenciasSessionId === 1,
    "arquivo cujo campo sessionId diverge do diretorio conta no contador de divergencia, nao e engolido"
  );
  // Critical (review), case (b): a DEDICATED agent-*.jsonl (every line
  // isSidechain) must still contribute 0 principal turns of its own -- only
  // the principal file feeds `turnos`/`tokensPrincipal`, even with the new
  // logic (which now reads ag.turnos/ag.total-ag.totalSubagentes from EVERY
  // file, not just the one with type "principal").
  ok(resultado !== null && resultado.turnos === 1, "so a linha do arquivo principal conta como turno (1), nao 2 nem 3");
  ok(
    resultado !== null && somaTokens(resultado.tokensPrincipal) === 400,
    "tokensPrincipal vem so do arquivo principal (300+100=400); agent-*.jsonl dedicado contribui 0"
  );

  rmSync(dir, { recursive: true, force: true });
}

// Task 11 gate finding 2 (2026-09-08): the turn that dispatches a subagent
// is recorded on the principal thread (non-sidechain, which is correct) AND
// again as the 1st line of the subagent's `agent-*.jsonl` (there, sidechain
// -- the CLI rewrites the context). Same `message.id` in both files. Before
// the fix, each file deduped only against itself, so the same key counted
// twice: once correctly (principal) and once wrongly (subagent).
async function testDedupEntreArquivosDaMesmaSessao() {
  const dir = novaRaizTemp();
  const sessionId = "22222222-3333-4444-5555-666666666666";
  const pastaProjeto = path.join(dir, "projeto-dedup");
  mkdirSync(pastaProjeto, { recursive: true });

  writeFileSync(
    path.join(pastaProjeto, `${sessionId}.jsonl`),
    linhaAssistant({ sessionId, msgId: "principal-normal", input: 50, output: 20 }) +
      "\n" +
      linhaAssistant({ sessionId, msgId: "despacho-1", input: 300, output: 100 }) +
      "\n"
  );

  const subagentsDir = path.join(pastaProjeto, sessionId, "subagents");
  mkdirSync(subagentsDir, { recursive: true });
  writeFileSync(
    path.join(subagentsDir, "agent-x.jsonl"),
    // Same msgId "despacho-1" as the principal file, now isSidechain --
    // exactly the duplicate that finding 2 measured in production.
    linhaAssistant({ sessionId, msgId: "despacho-1", input: 300, output: 100, isSidechain: true }) +
      "\n" +
      linhaAssistant({ sessionId, msgId: "sub-real-1", input: 500, output: 200, isSidechain: true }) +
      "\n"
  );

  const resultado = await lerSessao(sessionId, { raiz: dir });
  ok(resultado !== null, "sessao com chave duplicada entre arquivos e encontrada");
  ok(
    resultado !== null && resultado.turnos === 2,
    "achado 2: turno de despacho conta 1 vez so (principal-normal + despacho-1 = 2 turnos, nao 2+1)"
  );
  ok(
    resultado !== null && somaTokens(resultado.tokensPrincipal) === 50 + 20 + 300 + 100,
    "achado 2: tokens do despacho vao pro principal (turno real do pai), nao ficam espalhados nos dois lados"
  );
  ok(
    resultado !== null && resultado.subagentes === 1,
    "achado 2: so sub-real-1 conta como subagente; despacho-1 duplicado nao conta 2x como subagente"
  );
  ok(
    resultado !== null && somaTokens(resultado.tokensSubagentes) === 500 + 200,
    "achado 2: tokensSubagentes tem so a fatia real do subagente (700), sem a contaminacao do despacho duplicado"
  );

  rmSync(dir, { recursive: true, force: true });
}

// Important 4 (review): the brief explicitly asks that Task 4 (not Task 3)
// test the two-part-read scenario for a line cut off in the middle --
// write in progress, no final newline yet. Tests that (a) the read with the
// partial line does NOT count that line (the offset backs up to the last
// complete `\n`, never past it), and (b) the next read, after the rest of
// the line + the newline arrive, counts the line exactly once -- without
// duplicating the chunk that had already been "seen" (but discarded) on the
// previous read, and without losing any of its tokens.
async function testLeituraDeLinhaParcialSemNewlineFinal() {
  const dir = novaRaizTemp();
  const sessionId = "abcdefab-1234-4abc-9abc-abcdefabcdef";
  const pastaProjeto = path.join(dir, "projeto-linha-parcial");
  mkdirSync(pastaProjeto, { recursive: true });
  const arquivo = path.join(pastaProjeto, `${sessionId}.jsonl`);

  // Complete initial line, with the newline at the end.
  writeFileSync(arquivo, linhaAssistant({ sessionId, msgId: "msg-completa-1", input: 10, output: 5 }) + "\n");

  const r1 = await lerSessao(sessionId, { raiz: dir });
  ok(r1 !== null && r1.turnos === 1, "linha parcial: leitura inicial conta so a linha completa (1 turno)");

  // Appends HALF of a new line, WITHOUT the final "\n" -- simulates Claude
  // Code's process in the middle of writing this line to disk.
  const linhaCompletaEventual = linhaAssistant({ sessionId, msgId: "msg-parcial-2", input: 700, output: 300 });
  const pontoDeCorte = Math.floor(linhaCompletaEventual.length / 2);
  const inicioDaLinha = linhaCompletaEventual.slice(0, pontoDeCorte);
  const restoDaLinha = linhaCompletaEventual.slice(pontoDeCorte);
  appendFileSync(arquivo, inicioDaLinha); // deliberately without a trailing newline

  const r2 = await lerSessao(sessionId, { raiz: dir });
  ok(
    r2 !== null && r2.turnos === 1,
    "linha cortada no meio (sem newline final): NAO e contada ainda -- turnos continua 1, nao 2"
  );
  ok(
    r2 !== null && somaTokens(r2.tokensPrincipal) === 15,
    "linha cortada no meio: tokens da linha parcial ficam de fora do total ate a linha fechar"
  );

  // Completes the line (the rest of the content + the missing newline) --
  // as if the process had finished writing this time.
  appendFileSync(arquivo, restoDaLinha + "\n");

  const r3 = await lerSessao(sessionId, { raiz: dir });
  ok(
    r3 !== null && r3.turnos === 2,
    "linha completada na escrita seguinte: agora conta (1 -> 2), sem duplicar a linha anterior"
  );
  ok(
    r3 !== null && somaTokens(r3.tokensPrincipal) === 15 + 700 + 300,
    "linha completada: soma os tokens da linha inteira exatamente 1 vez (sem perda nem duplicacao do pedaco que ja tinha chegado pela metade)"
  );

  rmSync(dir, { recursive: true, force: true });
}

async function testListarSessoesRecentesFiltraPorMtimeDeArquivo() {
  const dir = novaRaizTemp();
  const recente = "22222222-3333-4444-5555-666666666666";
  const antiga = "77777777-8888-4999-a000-111111111111";
  const pastaProjeto = path.join(dir, "projeto-x");
  mkdirSync(pastaProjeto, { recursive: true });

  writeFileSync(
    path.join(pastaProjeto, `${recente}.jsonl`),
    linhaAssistant({ sessionId: recente, msgId: "r-1" }) + "\n"
  );
  writeFileSync(
    path.join(pastaProjeto, `${antiga}.jsonl`),
    linhaAssistant({ sessionId: antiga, msgId: "a-1" }) + "\n"
  );

  const agora = Date.now();
  const dezDiasAtras = agora - 10 * 24 * 60 * 60 * 1000;
  // utimesSync (via statSync/Node fs) to forge an "old" mtime without waiting 10 real days.
  const { utimesSync } = await import("node:fs");
  utimesSync(path.join(pastaProjeto, `${antiga}.jsonl`), new Date(dezDiasAtras), new Date(dezDiasAtras));

  const resultado = await listarSessoesRecentes(8, { raiz: dir, agoraMs: agora });
  const ids = resultado.sessoes.map((s) => s.sessionId);
  ok(ids.includes(recente), "sessao com mtime dentro da janela de 8 dias aparece na lista");
  ok(!ids.includes(antiga), "sessao com mtime fora da janela fica de fora (filtrada antes de abrir o arquivo)");
  ok(resultado.raizAcessivel === true, "raiz listada com sucesso: raizAcessivel true");

  rmSync(dir, { recursive: true, force: true });
}

// Task 11 gate finding 3 (2026-09-08): a root that doesn't exist (or lacks
// permission) must be distinguishable from "root OK, 0 recent sessions" --
// both cases produced the same empty array before this change, and the
// caller had no way to know which of the two happened.
async function testarRaizInacessivel(): Promise<void> {
  const raizQueNaoExiste = path.join(tmpdir(), `raiz-inexistente-${Date.now()}-${Math.random().toString(36).slice(2)}`);
  const resultado = await listarSessoesRecentes(8, { raiz: raizQueNaoExiste, agoraMs: Date.now() });
  ok(resultado.sessoes.length === 0, "raiz inacessivel: lista de sessoes vazia (nenhum candidato, nada pra abrir)");
  ok(resultado.raizAcessivel === false, "raiz inacessivel: raizAcessivel false, distinto de 'raiz OK sem sessao'");
}

// 2026-11-21 (task syw6mf): descoberta por indice unico. Regressao do
// GET /api/sessoes de 4 min: com ~1100 pastas de projeto, a descoberta por
// sessao (2 existsSync x pastas x sessoes) dominava o tempo.
async function testDescobertaPorIndiceUnico() {
  const dir = novaRaizTemp();
  const N_PASTAS = 400;
  const N_SESSOES = 120;
  const linha = JSON.stringify({
    type: "assistant", sessionId: "x", cwd: "C:/x", timestamp: "2026-11-21T10:00:00.000Z",
    requestId: "r", message: { id: "m", model: "claude-sonnet-5-5", usage: { input_tokens: 1, output_tokens: 1 } },
  });
  for (let p = 0; p < N_PASTAS; p++) mkdirSync(path.join(dir, `proj-${p}`), { recursive: true });
  const ids: string[] = [];
  for (let i = 0; i < N_SESSOES; i++) {
    const id = `aaaaaaaa-0000-4000-8000-${String(i).padStart(12, "0")}`;
    ids.push(id);
    writeFileSync(path.join(dir, `proj-${i % N_PASTAS}`, `${id}.jsonl`), linha.replace('"x"', `"${id}"`) + "\n");
  }
  // sessao 0 tem um subagente na mesma pasta
  const sub = path.join(dir, "proj-0", ids[0], "subagents");
  mkdirSync(sub, { recursive: true });
  writeFileSync(path.join(sub, "agent-1.jsonl"), linha.replace('"x"', `"${ids[0]}"`).replace('"m"', '"m2"') + "\n");

  const t0 = Date.now();
  let achadas = 0;
  for (const id of ids) {
    const l = await lerSessao(id, { raiz: dir });
    if (l !== null && l.turnos >= 1) achadas++;
  }
  const ms = Date.now() - t0;
  ok(achadas === N_SESSOES, `indice unico: as ${N_SESSOES} sessoes foram achadas (${achadas})`);
  const l0 = await lerSessao(ids[0], { raiz: dir });
  ok(l0 !== null && l0.subagentes + l0.turnos >= 2, "indice unico: achou o arquivo de subagente da sessao 0");
  ok(ms < 5000, `indice unico: ${N_SESSOES} sessoes em ${N_PASTAS} pastas em menos de 5 s (${ms} ms)`);

  // sessao criada depois da varredura: miss + indice velho (>5 s) refaz uma vez.
  // O teste nao espera 5 s: limpa o cache de descoberta, como os outros testes.
  const novoId = "bbbbbbbb-0000-4000-8000-000000000001";
  writeFileSync(path.join(dir, "proj-7", `${novoId}.jsonl`), linha.replace('"x"', `"${novoId}"`) + "\n");
  limparCacheDescobertaTranscripts();
  const ln = await lerSessao(novoId, { raiz: dir });
  ok(ln !== null && ln.turnos === 1, "indice unico: sessao nova aparece apos limpar o cache de descoberta");
  const naoExiste = await lerSessao("cccccccc-0000-4000-8000-000000000009", { raiz: dir });
  ok(naoExiste === null, "indice unico: sessao inexistente devolve null");
  rmSync(dir, { recursive: true, force: true });
}

// Haiku 5.5 is priced by the prompt size of EACH request (input + cache read + cache write),
// so the parser has to decide the tier before summing anything.
async function testFaixaDePrecoPorPedido() {
  const dir = novaRaizTemp();
  const sessionId = "fa1xa000-6789-4bcd-9ef0-123456789abc".replace("x", "c");
  const pasta = path.join(dir, "E--faixa");
  mkdirSync(path.join(pasta, sessionId, "subagents"), { recursive: true });
  const linha = (id: string, usage: Record<string, unknown>, model = "claude-haiku-5-5", isSidechain = false) =>
    JSON.stringify({
      type: "assistant",
      sessionId,
      isSidechain,
      timestamp: "2026-12-23T10:00:00.000Z",
      message: { id, model, usage: { output_tokens: 1_000, ...usage } },
    });
  const longo = { input_tokens: 10_000, cache_read_input_tokens: 80_000, cache_creation_input_tokens: 20_000, cache_creation: { ephemeral_5m_input_tokens: 20_000 } };
  writeFileSync(
    path.join(pasta, `${sessionId}.jsonl`),
    [
      // two 60k requests: 120k summed, but each one is under the threshold
      linha("h1", { input_tokens: 60_000 }),
      linha("h2", { input_tokens: 60_000 }),
      // exactly 100,000 is still the low tier
      linha("h3", { input_tokens: 100_000 }),
      // 110k counting cache read and cache write
      linha("h4", longo),
      // cache write without the 5m/1h breakdown still counts toward the prompt length
      linha("h5", { input_tokens: 90_000, cache_creation_input_tokens: 20_000 }, "claude-haiku-5-5-20261001"),
      // single-price model is never renamed
      linha("s1", { input_tokens: 500_000 }, "claude-sonnet-5-6"),
    ].join("\n") + "\n",
  );
  // the same long request repeated in a subagent file must be undone under the same key
  writeFileSync(path.join(pasta, sessionId, "subagents", "agent-a.jsonl"), linha("h4", longo, "claude-haiku-5-5", true) + "\n");

  const r = await lerSessao(sessionId, { raiz: dir });
  ok(r !== null, "faixa: sessao lida");
  const curto = r!.modelos.get("claude-haiku-5-5");
  const alto = r!.modelos.get("claude-haiku-5-5 (>100k)");
  ok(curto?.input === 220_000 && curto.output === 3_000, "faixa: 60k + 60k + 100k ficam na faixa baixa");
  ok(alto?.input === 100_000 && alto.cacheRead === 80_000 && alto.cacheWrite5m === 20_000 && alto.output === 2_000,
    "faixa: pedidos acima de 100k (com cache) vao para a faixa alta, sem contar duas vezes a copia do subagente");
  ok(r!.modelos.get("claude-sonnet-5-6")?.input === 500_000, "faixa: modelo de preco unico mantem o nome");
  const usd = [...r!.modelos].reduce((soma, [m, u]) => soma + (custoUsd(u, m)?.usd ?? NaN), 0);
  const esperado =
    (220_000 * 0.1 + 3_000 * 0.5) / 1e6 +
    (100_000 * 0.5 + 80_000 * 0.05 + 20_000 * 0.625 + 2_000 * 2.5) / 1e6 +
    (500_000 * 2 + 1_000 * 10) / 1e6;
  ok(Math.abs(usd - esperado) < 1e-9, "faixa: custo total aplica a faixa de cada pedido");
  rmSync(dir, { recursive: true, force: true });
}

async function main() {
  await testFaixaDePrecoPorPedido();

  // Fixture 1 (simples.jsonl): 2 normal responses, no repeats or subagents.
  // Basic coverage that the happy path works.
  const simples = await parseTranscriptFixture("simples.jsonl");
  ok(simples.turnos === 2, "simples.jsonl: 2 respostas viram 2 turnos");
  ok(simples.subagentes === 0, "simples.jsonl: nenhum turno de subagente");
  ok(simples.linhasDescartadas === 0, "simples.jsonl: nenhuma linha descartada");
  ok(simples.modelos.size === 2, "simples.jsonl: 2 modelos diferentes usados");

  // This phase's central assertion.
  const ag = await parseTranscriptFixture("blocos-repetidos.jsonl");
  ok(ag.turnos === 1, "3 linhas assistant com o mesmo message.id contam como 1 resposta");
  ok(somaTokens(ag.total) === 12_345, "usage repetido nao e somado 3x (correcao de 1,75x)");

  const sujo = await parseTranscriptFixture("sujo.jsonl");
  ok(sujo.cwd === "E:\\work\\produtos\\tarefas", "cwd lido de dentro do arquivo, nao da 1a linha");
  ok(sujo.linhasDescartadas >= 1, "linha invalida e CONTADA, nao engolida em silencio");
  ok(sujo.subagentes === 1, "isSidechain inline (formato antigo) conta em separado e conta no total");
  ok(JSON.stringify(sujo).includes("content") === false, "nenhum conteudo de conversa no agregado (privacidade)");

  // Finding 3: requestId as a fallback when message.id is absent. Two lines
  // with the SAME requestId "req-sujo-g" and NO message.id: if the parser
  // only knew how to dedup by message.id (ignoring the fallback), both
  // lines would land in linhasSemChave and sujo.turnos would be 5, not 4.
  ok(sujo.mensagensVistas.has("req-sujo-g"),
     "requestId funciona como chave de dedup quando message.id esta ausente (fallback do Step 4)");
  ok(sujo.turnos === 4,
     "msg-sujo-b + req-sujo-g (repetido 2x, dedup=1) + linha sem chave + linha sem quebra de cache = 4 turnos");

  // Finding 4: linhasSemChave, always 0 in every fixture until now. A line
  // with usage but no message.id AND no requestId must be counted here
  // (never discarded, never invisible).
  ok(sujo.linhasSemChave === 1,
     "1 linha com usage mas sem message.id e sem requestId: contada direto (nunca descartada)");

  // Finding 5: usage.cache_creation_input_tokens (aggregate) > 0 but WITHOUT
  // the usage.cache_creation breakdown. Without this, that line's cache
  // write tokens would fall to 0 with no signal that anything was left out.
  ok(sujo.linhasSemQuebraDeCache === 1,
     "cache_creation_input_tokens agregado > 0 sem quebra 5m/1h: gap exposto, nao zero silencioso");

  const des = await parseTranscriptFixture("desordenado.jsonl");
  ok(des.porHora.size === 3, "buckets por hora cobrem timestamps fora de ordem, sem early-exit");

  // FIX 4: the central per-session total test sums BOTH formats.
  const sub = await parseTranscriptFixture("subagents/agent-abc.jsonl");
  ok(sub.sessionIdPai === "abc-123", "o pai sai do campo sessionId da linha, NUNCA do caminho do arquivo");
  ok(sub.cwd !== "E:\\work\\produtos\\tarefas", "o cwd do subagente pode ser um worktree: nao serve pra inferir o pai");
  ok(sub.turnos === 0, "arquivo de subagente: todo turno cai em subagentes, nenhum em turnos");
  ok(sub.subagentes === 2, "arquivo de subagente: 2 turnos, ambos marcados isSidechain");

  const total = await lerSessaoCompleta("abc-123", { raiz: FIXTURES_DIR });
  // Expected value calculated BY HAND from both fixtures (doesn't reuse any
  // of the helper's locals): simples.jsonl = 310 (line 1) + 515 (line 2) =
  // 825; agent-abc.jsonl = 850 (line 1) + 850 (line 2) = 1700.
  // 825 + 1700 = 2525. A parser that returned 0 for either file would break
  // this assertion (unlike "a+b===a+b").
  ok(total.tokens === 2525,
     "o total da sessao soma o fio principal (825) e o arquivo agent-* (1700) = 2525");
  ok(total.principal.sessionIdPai === "abc-123",
     "linkage real: simples.jsonl (fio principal) tem sessionId abc-123");
  ok(total.subagente.sessionIdPai === "abc-123",
     "linkage real: agent-abc.jsonl tem o MESMO sessionId abc-123 (a ligacao vem do campo, nao do nome do arquivo)");
  ok(somaTokens(total.subagente.total) > 0,
     "REGRESSAO 22,8%: se isto for 0, a descoberta voltou a ser glob de um nivel so");
  ok(total.turnos === total.turnosPrincipal,
     "turno e do fio principal: subagente nao infla a contagem de turnos da janela");

  // Task 4: discovery by sessionId (never by cwd) + incremental cache.
  await testDescobertaECacheIncremental();
  await testSplitPrincipalSubagenteDentroDoMesmoArquivo();
  await testValidacaoSessionId();
  await testDescobertaDoisGlobsEDivergencia();
  await testDedupEntreArquivosDaMesmaSessao();
  await testLeituraDeLinhaParcialSemNewlineFinal();
  await testListarSessoesRecentesFiltraPorMtimeDeArquivo();
  await testarRaizInacessivel();
  await testDescobertaPorIndiceUnico();

  report();
}

main();
