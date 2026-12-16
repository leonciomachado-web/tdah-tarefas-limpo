import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { tmpdir } from "node:os";
import { ok, report, resetTestDb } from "./test-helpers.ts";

// Unlike this file's previous version: both routes now require taskId and
// look up sourcePath in the database (fix 2, 2026-08-12 audit), so this
// file now needs a test database, like any other script that imports a
// route touching lib/prisma.ts. resetTestDb MUST run before any import
// (static or dynamic) of a module that imports lib/prisma.ts; that's why
// the route and lib/tasks imports only happen afterward, via `await
// import(...)`.
resetTestDb("./prisma/tarefas.abrir-rotas-test.db");

// lib/config.ts's CLAUDE_EXE_PATH default is a placeholder that never
// exists on disk (it's meant to be overridden per machine). Point it at
// the current Node executable instead, since that's guaranteed to exist
// regardless of whose machine runs this test.
process.env.TAREFAS_CLAUDE_EXE = process.execPath;

// Raiz temporária, pra o teste não depender de nenhuma pasta desta máquina.
const raizTeste = mkdtempSync(join(tmpdir(), "tarefas-test-raiz-"));
const projetoTeste = join(raizTeste, "produtos", "tarefas");
mkdirSync(projetoTeste, { recursive: true });
process.env.TAREFAS_WORKSPACE_ROOT = raizTeste;

const { NextRequest } = await import("next/server");
const { POST: postAbrirClaude } = await import("../app/api/abrir-claude/route.ts");
const { POST: postAbrirPasta } = await import("../app/api/abrir-pasta/route.ts");
const { createTask } = await import("../lib/tasks.ts");
const { montarConteudoPs1, caminhoSidecarPid, montarConteudoFocoPs1, focoTarefa, escaparParaArgumentoNativo } = await import("../lib/ps1Sessao.ts");
const { ehNomeDeArquivoOrfao, limparArquivosOrfaosBestEffort, UM_DIA_MS } = await import(
  "../lib/limpezaOrfaos.ts"
);
const { registrarSessaoBestEffort } = await import("../lib/sessaoClaude.ts");

// Regression test for fix `73e2c1b` (sourcePath pointing at a file instead
// of a folder): reproduces here the same expression from
// `abrir-claude/route.ts` (`statSync(path).isDirectory() ? path :
// dirname(path)`) against real files/folders on disk, instead of calling
// the route end to end; deliberately, since going through `POST` with a
// real task's taskId would hit a real `execFile` and open a terminal
// window with a real Claude Code session.
const dirTeste = mkdtempSync(join(tmpdir(), "tarefas-test-abrir-claude-"));
const arquivoTeste = join(dirTeste, "HANDOFF.md");
writeFileSync(arquivoTeste, "teste");

const pastaAlvoParaArquivo = statSync(arquivoTeste).isDirectory() ? arquivoTeste : dirname(arquivoTeste);
ok(
  pastaAlvoParaArquivo === dirTeste && existsSync(pastaAlvoParaArquivo) && statSync(pastaAlvoParaArquivo).isDirectory(),
  "abrir-claude: sourcePath de arquivo resolve para a pasta-mãe (cd /d não recebe um arquivo)"
);

const pastaAlvoParaPasta = statSync(dirTeste).isDirectory() ? dirTeste : dirname(dirTeste);
ok(pastaAlvoParaPasta === dirTeste, "abrir-claude: sourcePath de pasta continua indo direto (sem regressão)");

rmSync(dirTeste, { recursive: true, force: true });

// Finding 1 (2026-08-12 audit): abrir-pasta always used "/n," even when
// sourcePath was a file (real tasks exist with sourcePath pointing at a
// .md); "/n," in that case makes Explorer try to open/run the file instead
// of just navigating to it. Reproduces here the same decision from
// app/api/abrir-pasta/route.ts (`statSync(path).isDirectory() ? "/n," :
// "/select,"`) against real files/folders on disk, without calling the
// whole route; same reason as the test above: going through a real `POST`
// would hit `execFile("explorer.exe", ...)` and open a real window.
const dirTesteAbrirPasta = mkdtempSync(join(tmpdir(), "tarefas-test-abrir-pasta-"));
const arquivoTesteAbrirPasta = join(dirTesteAbrirPasta, "nota.md");
writeFileSync(arquivoTesteAbrirPasta, "teste");

function argumentoExplorer(caminho: string): string {
  return statSync(caminho).isDirectory() ? `/n,${caminho}` : `/select,${caminho}`;
}
ok(argumentoExplorer(dirTesteAbrirPasta) === `/n,${dirTesteAbrirPasta}`, "abrir-pasta: sourcePath de pasta usa /n,");
ok(
  argumentoExplorer(arquivoTesteAbrirPasta) === `/select,${arquivoTesteAbrirPasta}`,
  "abrir-pasta: sourcePath de arquivo usa /select, (não executa o arquivo)"
);

rmSync(dirTesteAbrirPasta, { recursive: true, force: true });

// M-1: malformed JSON used to become a 500 (no try/catch at all); now it's a clean 400.
const malformadoClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", { method: "POST", body: "{invalido" })
);
ok(malformadoClaudeRes.status === 400, "abrir-claude: JSON malformado retorna 400");

const malformadoPastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", { method: "POST", body: "{invalido" })
);
ok(malformadoPastaRes.status === 400, "abrir-pasta: JSON malformado retorna 400");

// Fix 2 (2026-08-12 audit): taskId became required on both routes. These
// two bodies (`{}` and `{ path: ... }` with no taskId) now hit the "missing
// taskId" gate, no longer "missing path"/"path doesn't exist" (the original
// reasons for these two tests, before the fix); the assertion text was
// adjusted to reflect the real reason, the expected behavior (400) doesn't
// change.
const semTaskIdClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", { method: "POST", body: JSON.stringify({}) })
);
ok(semTaskIdClaudeRes.status === 400, "abrir-claude: taskId ausente retorna 400");

const semTaskIdPastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", { method: "POST", body: JSON.stringify({}) })
);
ok(semTaskIdPastaRes.status === 400, "abrir-pasta: taskId ausente retorna 400");

const caminhoInexistente = `E:\\isso-nao-existe-${Date.now()}`;

const caminhoInexistenteClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    body: JSON.stringify({ path: caminhoInexistente }),
  })
);
ok(caminhoInexistenteClaudeRes.status === 400, "abrir-claude: taskId ausente retorna 400 (path sozinho não basta mais)");

const caminhoInexistentePastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", {
    method: "POST",
    body: JSON.stringify({ path: caminhoInexistente }),
  })
);
ok(caminhoInexistentePastaRes.status === 400, "abrir-pasta: taskId ausente retorna 400 (path sozinho não basta mais)");

// New (2026-08-12 audit): taskId of a task that doesn't exist in the database.
const taskIdInexistente = `tarefa-que-nao-existe-${Date.now()}`;

const taskIdInexistenteClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    body: JSON.stringify({ taskId: taskIdInexistente }),
  })
);
ok(taskIdInexistenteClaudeRes.status === 400, "abrir-claude: taskId de tarefa inexistente retorna 400");

const taskIdInexistentePastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", {
    method: "POST",
    body: JSON.stringify({ taskId: taskIdInexistente }),
  })
);
ok(taskIdInexistentePastaRes.status === 400, "abrir-pasta: taskId de tarefa inexistente retorna 400");

// New (2026-08-12 audit): taskId of a real task, but with no sourcePath
// registered; still 400, never gets close to execFile.
const tarefaSemPasta = await createTask({ title: "tarefa sem pasta", workspace: "pessoal" });

const semSourcePathClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    body: JSON.stringify({ taskId: tarefaSemPasta.id }),
  })
);
ok(semSourcePathClaudeRes.status === 400, "abrir-claude: tarefa sem sourcePath registrado retorna 400");

const semSourcePathPastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", {
    method: "POST",
    body: JSON.stringify({ taskId: tarefaSemPasta.id }),
  })
);
ok(semSourcePathPastaRes.status === 400, "abrir-pasta: tarefa sem sourcePath registrado retorna 400");

// New (2026-08-12 audit): taskId of a real task, with sourcePath registered
// but pointing at a path that doesn't exist on disk; still 400
// (statSync/existsSync fails), never gets close to execFile. Path under
// E:\work so it also passes abrir-claude's containment check (finding 2)
// and lands on the right reason ("path doesn't exist", not "outside the
// workspace").
const caminhoInexistenteEmWorkspace = join(raizTeste, `isso-nao-existe-${Date.now()}`);
const tarefaComPastaInexistente = await createTask({
  title: "tarefa com pasta inexistente",
  workspace: "pessoal",
  sourcePath: caminhoInexistenteEmWorkspace,
});

const pastaInexistenteClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    body: JSON.stringify({ taskId: tarefaComPastaInexistente.id }),
  })
);
ok(pastaInexistenteClaudeRes.status === 400, "abrir-claude: sourcePath da tarefa não existe no disco retorna 400");

const pastaInexistentePastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", {
    method: "POST",
    body: JSON.stringify({ taskId: tarefaComPastaInexistente.id }),
  })
);
ok(pastaInexistentePastaRes.status === 400, "abrir-pasta: sourcePath da tarefa não existe no disco retorna 400");

// New (fix item A/B, 2026-08-12 audit): a cross-site Origin must block with
// 403 on both routes. Safe to test via a real POST (not just a unit test of
// the pure function) because the origin check runs AFTER all input
// validation but BEFORE writeFile (abrir-claude) and execFile
// (abrir-pasta); a real task's taskId with a valid sourcePath never gets
// close to opening a real window when the origin is hostile. Does NOT test
// the valid-origin path here for the opposite reason: that would hit a
// real execFile.
// sourcePath needs to really exist AND be inside E:\work (abrir-claude/
// route.ts's containment check) to pass all input validation before
// hitting the origin gate; `dirTeste` was already deleted (rmSync above)
// and sits outside the workspace (tmpdir()), so this uses this very
// project's own root instead.
const pastaValidaParaOrigemHostil = projetoTeste;
const tarefaParaOrigemHostil = await createTask({
  title: "tarefa para teste de origem hostil",
  workspace: "pessoal",
  sourcePath: pastaValidaParaOrigemHostil,
});

const origemHostilClaudeRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ taskId: tarefaParaOrigemHostil.id }),
  })
);
ok(origemHostilClaudeRes.status === 403, "abrir-claude: Origin cross-site retorna 403");

const origemHostilPastaRes = await postAbrirPasta(
  new NextRequest("http://localhost/api/abrir-pasta", {
    method: "POST",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ taskId: tarefaParaOrigemHostil.id }),
  })
);
ok(origemHostilPastaRes.status === 403, "abrir-pasta: Origin cross-site retorna 403");

// ---- Phase 6 (sessions dashboard): abrir-claude enforces the sessionId ----
// ---- in the .ps1 (2026-08-23 design §3.2, Task 5) -------------------------
//
// IMPORTANT: this file never sends a trusted-origin POST to abrir-claude
// (see the comment above the cross-site Origin test), since that would hit
// a real execFile("cmd.exe", ...) and open a real window with an
// INTERACTIVE Claude Code session. An earlier version of this test tried to
// work around that by mocking child_process.execFile via createRequire; in
// practice, the mock didn't intercept the call the route makes (the
// binding `route.ts` imports never saw the substitution made here), and a
// real session actually opened while this file was being developed.
// That's why the .ps1 content is verified by testing `montarConteudoPs1`
// directly: a pure function, exported just for this, with no I/O or
// process involved, instead of going through the whole POST. "A valid POST
// creates the SessaoClaude and generates the .ps1 with --session-id" is
// guaranteed by the combination of: (a) reading `POST`'s code (randomUUID()
// feeds both `registrarSessaoBestEffort` and `montarConteudoPs1`, with no
// other path); (b) this pure-function test; (c) the isolated test of
// `registrarSessaoBestEffort` in scripts/test-sessao-claude.ts.
const UUID_EXEMPLO = "d7f35bc0-3753-4f6a-8c0d-db46b2ac5570";

const ps1Simples = montarConteudoPs1({
  pastaAlvo: "E:\\work\\produtos\\tarefas",
  claudeSessionId: UUID_EXEMPLO,
  promptRetomar: "Retome o trabalho.",
  tituloJanela: "Claude - tarefa exemplo",
});
ok(
  ps1Simples.includes(`'--session-id' '${UUID_EXEMPLO}'`),
  "montarConteudoPs1: .ps1 gerado contém --session-id com o UUID passado, antes do prompt posicional"
);
ok(
  ps1Simples.includes("'--remote-control' 'Claude - tarefa exemplo'"),
  "montarConteudoPs1: .ps1 gerado passa --remote-control com o MESMO texto do tituloJanela"
);
ok(
  ps1Simples.indexOf("'--remote-control'") < ps1Simples.indexOf("'--session-id'"),
  "montarConteudoPs1: --remote-control vem ANTES de --session-id (evita engolir o prompt como nome)"
);
ok(
  ps1Simples.includes("$Host.UI.RawUI.WindowTitle = 'Claude - tarefa exemplo'"),
  "montarConteudoPs1: WindowTitle continua igual (não regrediu com a mudança do --remote-control)"
);
ok(ps1Simples.includes("Set-Location -LiteralPath 'E:\\work\\produtos\\tarefas'"), "montarConteudoPs1: .ps1 continua com Set-Location -LiteralPath");
ok(
  ps1Simples.includes("Remove-Item -LiteralPath $PSCommandPath -Force"),
  "montarConteudoPs1: .ps1 continua com o self-cleanup Remove-Item $PSCommandPath"
);
ok(ps1Simples.startsWith(String.fromCharCode(0xfeff)), "montarConteudoPs1: .ps1 continua com o BOM UTF-8 na frente");
ok(
  ps1Simples.includes("$Host.UI.RawUI.WindowTitle = 'Claude - tarefa exemplo'"),
  "montarConteudoPs1: .ps1 gerado seta o WindowTitle real via $Host.UI.RawUI (foco de janela, 25/08/2026)"
);
ok(
  ps1Simples.indexOf("$Host.UI.RawUI.WindowTitle") < ps1Simples.indexOf("Set-Location"),
  "montarConteudoPs1: WindowTitle é setado ANTES de Set-Location (primeira coisa que o script faz)"
);

// A single quote in the path (a folder like "Cliente's"), in the prompt and
// in the title: confirms escaparAspaSimples() still protects EVERY
// interpolated value (fix 3), including the new field (tituloJanela), not
// just the ones that already existed before this phase.
const ps1ComAspas = montarConteudoPs1({
  pastaAlvo: "E:\\work\\Cliente's Pasta",
  claudeSessionId: UUID_EXEMPLO,
  promptRetomar: "Retome o trabalho de Cliente's caso.",
  tituloJanela: "Claude - caso de Cliente's",
});
ok(
  ps1ComAspas.includes("Set-Location -LiteralPath 'E:\\work\\Cliente''s Pasta'"),
  "montarConteudoPs1: aspa simples do path é escapada (dobrada), Correção 3 preservada"
);
ok(
  ps1ComAspas.includes("Retome o trabalho de Cliente''s caso."),
  "montarConteudoPs1: aspa simples do prompt é escapada (dobrada), Correção 3 preservada"
);
ok(
  ps1ComAspas.includes("$Host.UI.RawUI.WindowTitle = 'Claude - caso de Cliente''s'"),
  "montarConteudoPs1: aspa simples do título é escapada (dobrada), mesma disciplina dos outros campos"
);

// ---- escaparParaArgumentoNativo (real-usage finding, 2026-08-27): a
// double quote embedded in title/description cut off the prompt in real
// Claude Code, see the function's comment in lib/ps1Sessao.ts for the
// PowerShell 5.1 bug ----

ok(
  escaparParaArgumentoNativo('a tarefa "Avaliar D5+D8" mesmo') === 'a tarefa \\"Avaliar D5+D8\\" mesmo',
  "escaparParaArgumentoNativo: aspa dupla vira \\\" (escape de argumento nativo, nao de sintaxe PowerShell)"
);
ok(
  escaparParaArgumentoNativo("sem aspas aqui") === "sem aspas aqui",
  "escaparParaArgumentoNativo: string sem aspas dupla passa intacta"
);

// Security review (2026-08-27): a naive `.replace(/"/g, '\\"')` ignores
// backslashes that ALREADY exist before the quote (CommandLineToArgvW's
// real rule counts the run of `\` before each `"`: 2N becomes 2N literals +
// the quote delimits, 2N+1 becomes N literals + an escaped literal quote).
// Corner cases the naive version broke:
ok(
  escaparParaArgumentoNativo('pasta\\"nome') === 'pasta\\\\\\"nome',
  "escaparParaArgumentoNativo: 1 barra IMEDIATAMENTE antes da aspa dobra pra 2 barras + aspa escapada (nao so 1 barra + aspa)"
);
ok(
  escaparParaArgumentoNativo('fim com barra\\') === 'fim com barra\\\\',
  "escaparParaArgumentoNativo: barra(s) no FIM da string tambem dobram (protege a aspa que o PowerShell acrescenta pra fechar o argumento)"
);
ok(
  escaparParaArgumentoNativo('sem barra"depois') === 'sem barra\\"depois',
  "escaparParaArgumentoNativo: aspa sem barra antes continua virando só \\\" (0 barras -> 0 dobradas)"
);

// Reproduz o bug real: titulo de tarefa igual a um achado real de um radar
// de oportunidades ("Avaliar D5+D8 - ORGAO/UF (PNCP 000001/2099)") tem "+", "-",
// "(", ")" mas NENHUMA aspa; quem trazia a aspa dupla que cortava o prompt
// era a propria focoTarefa() envolvendo o titulo em "${tituloLimpo}". Este
// teste usa um titulo com aspa embutida (caso ainda mais direto, como um
// achado citado entre aspas no titulo) pra garantir que a linha de chamada
// nativa do .ps1 nunca carrega uma aspa dupla desprotegida.
const ps1ComAspaDuplaNoTitulo = montarConteudoPs1({
  pastaAlvo: "E:\\work\\financas\\casos\\exemplo",
  claudeSessionId: UUID_EXEMPLO,
  promptRetomar: focoTarefa('Avaliar achado "Investigar" do radar', null),
  tituloJanela: "Claude - retomar",
});
const linhaChamadaNativa = ps1ComAspaDuplaNoTitulo
  .split("\r\n")
  .find((linha) => linha.trimStart().startsWith("& '"));
ok(
  linhaChamadaNativa !== undefined && !/[^\\]"/.test(linhaChamadaNativa),
  "montarConteudoPs1: linha de chamada nativa (& claude.exe ...) nunca tem aspa dupla desprotegida (toda aspa dupla vem precedida de \\\\)"
);
ok(
  linhaChamadaNativa !== undefined && linhaChamadaNativa.includes('tarefa \\"Avaliar achado \\"Investigar\\" do radar\\"'),
  "montarConteudoPs1: aspa dupla do titulo/prompt chega escapada (\\\") na linha que vira argumento do claude.exe"
);

// ---- focoTarefa (real-usage finding, 2026-08-26): the prompt names the
// specific task, not just pointing at the handoff -------------------------

ok(
  focoTarefa("Implementar X", "Descricao da tarefa") ===
    'Voce esta retomando especificamente a tarefa "Implementar X". Descricao: Descricao da tarefa.',
  "focoTarefa: com descricao, inclui titulo e descricao na frase"
);
ok(
  focoTarefa("Implementar X", null) === 'Voce esta retomando especificamente a tarefa "Implementar X".',
  "focoTarefa: sem descricao (null), so o titulo"
);
ok(
  focoTarefa("Implementar X", "") === 'Voce esta retomando especificamente a tarefa "Implementar X".',
  "focoTarefa: descricao string vazia trata igual a null (nunca 'Descricao: .')"
);
ok(
  focoTarefa("Implementar X", "   ") === 'Voce esta retomando especificamente a tarefa "Implementar X".',
  "focoTarefa: descricao só com espaço trata igual a vazio"
);
ok(
  focoTarefa("  Implementar X  ", "  Descricao  ") ===
    'Voce esta retomando especificamente a tarefa "Implementar X". Descricao: Descricao.',
  "focoTarefa: apara espaco em volta de titulo e descricao"
);

// ---- Existing-window focus (2026-08-25 design, focus by PID since the 2nd
// root cause discovered live on 2026-08-26; see lib/ps1Sessao.ts for the
// full history of why a title, exact or partial, has no stable string to
// compare against once claude.exe is running) -------------------------------
//
// montarConteudoFocoPs1: a pure function, same reason as montarConteudoPs1
// (can't run a real execFile in this suite; it would call
// SetForegroundWindow on a real window on whoever runs the test's machine).
// Only the generated .ps1's STRING is verified.

const ps1Foco = montarConteudoFocoPs1({ pid: 12345 });
ok(
  ps1Foco.includes("Get-Process -Id 12345 -ErrorAction SilentlyContinue"),
  "montarConteudoFocoPs1: .ps1 gerado busca o processo pelo PID alvo"
);
ok(
  ps1Foco.includes('[DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr hWnd, int nCmdShow);'),
  "montarConteudoFocoPs1: .ps1 gerado declara ShowWindowAsync via P/Invoke de user32.dll"
);
ok(
  ps1Foco.includes('[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);'),
  "montarConteudoFocoPs1: .ps1 gerado declara SetForegroundWindow via P/Invoke de user32.dll"
);
ok(
  ps1Foco.includes("ShowWindowAsync($hwnd, 9)"),
  "montarConteudoFocoPs1: .ps1 gerado restaura a janela (SW_RESTORE = 9) antes de focar"
);
ok(
  ps1Foco.includes("$codigo = 1") && ps1Foco.trim().endsWith("exit $codigo"),
  "montarConteudoFocoPs1: .ps1 gerado começa pessimista (código 1 = não focou) e termina com exit $codigo"
);
ok(
  ps1Foco.includes("Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue"),
  "montarConteudoFocoPs1: .ps1 gerado se autolimpa (self-cleanup), igual montarConteudoPs1"
);
ok(
  ps1Foco.indexOf("Remove-Item -LiteralPath $PSCommandPath") < ps1Foco.indexOf("exit $codigo"),
  "montarConteudoFocoPs1: self-cleanup roda ANTES do exit final (exit não corre finally em PowerShell)"
);
ok(
  ps1Foco.indexOf("Get-Process -Id") < ps1Foco.indexOf("ShowWindowAsync($hwnd, 9)"),
  "montarConteudoFocoPs1: busca o processo ANTES de tentar focar (ordem: acha → restaura → foca)"
);

// AttachThreadInput mitigation (3rd root cause, unconfirmed, 2026-08-26):
// works around Windows's "foreground lock" restriction by attaching this
// process's thread to the thread of the process that's currently in the
// foreground before calling SetForegroundWindow, then detaching afterward.
ok(
  ps1Foco.includes('[DllImport("user32.dll")] public static extern bool AttachThreadInput(uint idAttach, uint idAttachTo, bool fAttach);'),
  "montarConteudoFocoPs1: .ps1 gerado declara AttachThreadInput via P/Invoke de user32.dll"
);
ok(
  ps1Foco.includes('[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();'),
  "montarConteudoFocoPs1: .ps1 gerado declara GetForegroundWindow via P/Invoke de user32.dll"
);
ok(
  ps1Foco.includes('[DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();'),
  "montarConteudoFocoPs1: .ps1 gerado declara GetCurrentThreadId via P/Invoke de kernel32.dll"
);
ok(
  ps1Foco.indexOf("AttachThreadInput($threadAtualId, $threadFgId, $true)") <
    ps1Foco.indexOf("SetForegroundWindow($hwnd)"),
  "montarConteudoFocoPs1: anexa a thread ANTES de chamar SetForegroundWindow"
);
ok(
  ps1Foco.indexOf("SetForegroundWindow($hwnd)") <
    ps1Foco.indexOf("AttachThreadInput($threadAtualId, $threadFgId, $false)"),
  "montarConteudoFocoPs1: desanexa a thread DEPOIS de chamar SetForegroundWindow"
);
ok(
  (() => {
    // 25/11/2026: o SetForegroundWindow agora roda num laco de ate 5 tentativas (com toque de Alt)
    // dentro do try; o invariante e o mesmo: try antes do SetForegroundWindow, finally depois.
    const inicioTry = ps1Foco.indexOf("try {\r\n        for ($i");
    const finallyDesanexa = ps1Foco.indexOf("} finally {");
    return inicioTry !== -1 && finallyDesanexa !== -1 && inicioTry < ps1Foco.indexOf("SetForegroundWindow($hwnd)") && ps1Foco.indexOf("SetForegroundWindow($hwnd)") < finallyDesanexa;
  })(),
  "montarConteudoFocoPs1: o desanexo roda num finally (sempre desanexa, mesmo se SetForegroundWindow falhar)"
);
ok(
  ps1Foco.includes("if ($fgAtual -ne [IntPtr]::Zero) {") &&
    ps1Foco.indexOf("if ($fgAtual -ne [IntPtr]::Zero) {") < ps1Foco.indexOf("$anexou = [Tarefas.Win32Foco]::AttachThreadInput"),
  "montarConteudoFocoPs1: só tenta anexar se existir uma janela em primeiro plano AGORA (GetForegroundWindow != zero)"
);
ok(
  ps1Foco.includes("if ($threadFgId -ne 0 -and $threadFgId -ne $threadAtualId) {"),
  "montarConteudoFocoPs1: não tenta anexar a thread nela mesma (evita anexar quando o processo já é o foreground)"
);
ok(
  ps1Foco.includes("if ([Tarefas.Win32Foco]::GetForegroundWindow() -eq $hwnd) { $codigo = 0 }"),
  "montarConteudoFocoPs1: sucesso é verificado checando GetForegroundWindow() de verdade, não só o retorno de SetForegroundWindow"
);
ok(
  ps1Foco.indexOf("SetForegroundWindow($hwnd)") <
    ps1Foco.indexOf("if ([Tarefas.Win32Foco]::GetForegroundWindow() -eq $hwnd) { $codigo = 0 }"),
  "montarConteudoFocoPs1: a checagem de sucesso roda DEPOIS de tentar focar, não antes"
);

// Invalid PID (shouldn't happen in practice; lerPidDoSidecarBestEffort only
// returns a valid positive integer or null, and the route never calls
// tentarFocarJanela with null; but it's a defensive guard, tested here like
// any other validation in this file).
let lancouParaPidZero = false;
try {
  montarConteudoFocoPs1({ pid: 0 });
} catch {
  lancouParaPidZero = true;
}
ok(lancouParaPidZero, "montarConteudoFocoPs1: PID zero lança Error (guarda defensiva)");

let lancouParaPidNegativo = false;
try {
  montarConteudoFocoPs1({ pid: -1 });
} catch {
  lancouParaPidNegativo = true;
}
ok(lancouParaPidNegativo, "montarConteudoFocoPs1: PID negativo lança Error (guarda defensiva)");

let lancouParaPidNaoInteiro = false;
try {
  montarConteudoFocoPs1({ pid: 1.5 });
} catch {
  lancouParaPidNaoInteiro = true;
}
ok(lancouParaPidNaoInteiro, "montarConteudoFocoPs1: PID não inteiro lança Error (guarda defensiva)");

// ---- Task 6: PID sidecar (2026-08-23 design §3.3, liveness level A) -------
//
// Same restriction as always: none of this can call a real execFile, and
// none of it opens a real process, it only verifies the generated .ps1's
// STRING (montarConteudoPs1, a pure function) and the orphan
// naming/sweeping logic (lib/limpezaOrfaos.ts, also with no I/O in the part
// that decides the name).

// Sidecar created with the expected name: the .ps1 writes $PID into it
// BEFORE calling claude.exe, with the exact path caminhoSidecarPid()
// computes for the same claudeSessionId, the same path the route will read
// afterward (Step 2b), so it has to match byte for byte.
const caminhoSidecarEsperado = caminhoSidecarPid(UUID_EXEMPLO);
ok(
  ps1Simples.includes(`$sidecar = '${caminhoSidecarEsperado}'`),
  "montarConteudoPs1: .ps1 gerado grava $sidecar com o caminho de caminhoSidecarPid(claudeSessionId)"
);
ok(
  ps1Simples.includes("Set-Content -LiteralPath $sidecar -Value $PID -Encoding ascii"),
  "montarConteudoPs1: .ps1 gerado grava o próprio $PID no sidecar antes de chamar claude.exe"
);
ok(
  ps1Simples.includes(
    "try { Set-Content -LiteralPath $sidecar -Value $PID -Encoding ascii } catch { $Error.Clear() }"
  ),
  "montarConteudoPs1: writing the sidecar has its OWN try/catch, isolated from claude.exe's try/finally " +
    "(under $ErrorActionPreference = 'Stop', a disk failure writing the sidecar can't prevent the session from opening)"
);
ok(
  ps1Simples.indexOf("Set-Content -LiteralPath $sidecar") < ps1Simples.indexOf("--session-id"),
  "montarConteudoPs1: Set-Content do sidecar vem ANTES da chamada a claude.exe no .ps1 gerado"
);
ok(
  ps1Simples.includes("} finally {") &&
    ps1Simples.includes("Remove-Item -LiteralPath $sidecar -Force -ErrorAction SilentlyContinue"),
  "montarConteudoPs1: .ps1 gerado limpa o sidecar num finally (some mesmo se claude.exe sair com erro)"
);
ok(
  caminhoSidecarEsperado === join(tmpdir(), `tarefas-sessao-${UUID_EXEMPLO}.pid`),
  "caminhoSidecarPid: nome de arquivo segue a convenção tarefas-sessao-<uuid>.pid dentro de %TEMP%"
);

// limparArquivosOrfaosBestEffort extended (Step 3): sweeps .pid in addition
// to .ps1/.cmd, deletes only the old one (more than 1 day), never the new
// one. Isolated in its own directory (mkdtempSync) instead of the
// machine's real %TEMP%.
const dirTesteOrfaos = mkdtempSync(join(tmpdir(), "tarefas-test-limpeza-orfaos-"));
const pidVelho = join(dirTesteOrfaos, "tarefas-sessao-11111111-1111-4111-8111-111111111111.pid");
const pidNovo = join(dirTesteOrfaos, "tarefas-sessao-22222222-2222-4222-8222-222222222222.pid");
const arquivoIrrelevante = join(dirTesteOrfaos, "nao-e-orfao-de-sessao.txt");
writeFileSync(pidVelho, "12345");
writeFileSync(pidNovo, "67890");
writeFileSync(arquivoIrrelevante, "irrelevante");
const dataVelha = new Date(Date.now() - (UM_DIA_MS + 60_000));
utimesSync(pidVelho, dataVelha, dataVelha);

limparArquivosOrfaosBestEffort(dirTesteOrfaos);

ok(!existsSync(pidVelho), "limparArquivosOrfaosBestEffort: apaga sidecar .pid órfão com mais de 1 dia");
ok(existsSync(pidNovo), "limparArquivosOrfaosBestEffort: NÃO apaga sidecar .pid recente");
ok(
  existsSync(arquivoIrrelevante),
  "limparArquivosOrfaosBestEffort: não mexe em arquivo que não segue o padrão de nome"
);
rmSync(dirTesteOrfaos, { recursive: true, force: true });

// ehNomeDeArquivoOrfao: the pure predicate behind the sweep above, tested
// in isolation for edge cases (without needing a real file for each one).
ok(
  ehNomeDeArquivoOrfao("tarefas-sessao-abc-123.pid"),
  "ehNomeDeArquivoOrfao: reconhece o padrão do sidecar de PID"
);
ok(
  ehNomeDeArquivoOrfao("tarefas-retomar-123.ps1") && ehNomeDeArquivoOrfao("tarefas-retomar-123.cmd"),
  "ehNomeDeArquivoOrfao: continua reconhecendo o padrão do .ps1/.cmd de antes desta fase"
);
ok(
  ehNomeDeArquivoOrfao("tarefas-foco-123.ps1"),
  "ehNomeDeArquivoOrfao: reconhece o padrão do .ps1 de foco (tentarFocarJanela, revisão de branch 26/08/2026)"
);
ok(
  !ehNomeDeArquivoOrfao("tarefas-sessao-abc.txt") && !ehNomeDeArquivoOrfao("outro-arquivo-qualquer.pid"),
  "ehNomeDeArquivoOrfao: rejeita extensão errada e prefixo que não é desta rota"
);

// ---- Existing-window focus (2026-08-25 design) -----------------------------
//
// SAME restriction as always (see Phase 6's big comment above): this suite
// never sends a trusted-origin POST to abrir-claude that could reach a
// real writeFile+execFile; and now, unlike the old duplicate warning, there
// is NO LONGER an "assumed open session" path that returns before
// writeFile/execFile: if the focus attempt fails (the normal case here,
// since the test SessaoClaude has a fake PID), the route falls through to
// the open-new-window flow; exactly what this suite has to avoid. That's
// why the "open session" test with a trusted origin was REMOVED (the old
// comSessaoAbertaSemForcarRes/fuse/forcarTipoErrado no longer make sense:
// forcar/avisoSessaoAberta don't exist anymore). What's left safely
// testable here is just the ORDER of the origin gate: it still runs BEFORE
// any focus attempt, so a hostile origin still blocks with 403 even with an
// open session; proof that the new focus loop didn't leak to before the
// gate.

const tarefaParaFoco = await createTask({
  title: "tarefa com sessão já aberta",
  workspace: "pessoal",
  sourcePath: projetoTeste,
});

await registrarSessaoBestEffort({
  claudeSessionId: "99999999-9999-4999-8999-999999999999",
  taskId: tarefaParaFoco.id,
  tituloJanela: "sessão já aberta",
  cwd: projetoTeste,
  spawnPid: null,
  bootAt: null,
});

const comSessaoAbertaOrigemHostilRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ taskId: tarefaParaFoco.id }),
  })
);
ok(
  comSessaoAbertaOrigemHostilRes.status === 403,
  "abrir-claude: gate de origem barra ANTES do loop de foco, mesmo havendo sessão aberta"
);

// Sem TAREFAS_WORKSPACE_ROOT a rota recusa, mesmo com pasta válida.
delete process.env.TAREFAS_WORKSPACE_ROOT;
const semRaizRes = await postAbrirClaude(
  new NextRequest("http://localhost/api/abrir-claude", {
    method: "POST",
    headers: { origin: "http://evil.example.com" },
    body: JSON.stringify({ taskId: tarefaParaFoco.id }),
  })
);
ok(semRaizRes.status === 400, "abrir-claude: sem TAREFAS_WORKSPACE_ROOT retorna 400");

rmSync(raizTeste, { recursive: true, force: true });

report();
