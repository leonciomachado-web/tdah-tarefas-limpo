import { NextRequest, NextResponse } from "next/server";
import { execFile } from "node:child_process";
import { randomUUID } from "node:crypto";
import { existsSync, readdirSync, statSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";
import { startTimeEntryBestEffort } from "@/lib/timeEntries";
import { registrarSessaoBestEffort, encerrarSessao, capturarSpawnPidComRetentativasBestEffort, buscarSessoesAbertasParaFoco, lerPidDoSidecarBestEffort } from "@/lib/sessaoClaude";
import { prisma, initPrisma } from "@/lib/prisma";
import { CLAUDE_EXE_PATH } from "@/lib/config";
import { origemAutorizadaNaRota } from "@/lib/originGuard";
import { montarConteudoPs1, montarConteudoFocoPs1, focoTarefa } from "@/lib/ps1Sessao";
import { limparArquivosOrfaosBestEffort } from "@/lib/limpezaOrfaos";

// Trava de segurança: a sessão só abre em pasta dentro de
// TAREFAS_WORKSPACE_ROOT. Sem a variável, a rota recusa (fail-closed), em vez
// de abrir em qualquer lugar. Lida a cada pedido.
function raizDoWorkspace(): string | null {
  const valor = process.env.TAREFAS_WORKSPACE_ROOT?.trim();
  return valor ? resolve(valor) : null;
}

function dentroDoWorkspace(caminhoResolvido: string, raizResolvida: string): boolean {
  // Windows é case-insensitive pro filesystem, então a comparação também
  // precisa ser. `+ sep` evita que "work-outro" passe por ser prefixo de
  // string de "work" sem ser de fato um caminho dentro dele.
  const alvo = caminhoResolvido.toLowerCase();
  const raiz = raizResolvida.toLowerCase().replace(/[\\/]+$/, "");
  return alvo === raiz || alvo.startsWith(raiz + sep);
}

// Fallback pra quando o servidor não consegue achar um handoff sozinho (ver
// encontrarHandoffMaisRecente abaixo) — nesse caso, quem resolve é o Claude
// que abre, lendo a pasta.
const PROMPT_RETOMAR =
  "Retome o trabalho deste diretorio a partir do handoff mais recente (HANDOFF*.md, _HANDOFF.md ou similar) que encontrar aqui.";

// Reforço curto pedido na correção 4 (auditoria 12/08/2026): mesmo quando o
// prompt já aponta o handoff certo, vale garantir que a sessão carregue o
// método do workspace antes de agir. Sem acento, mesmo motivo do resto deste
// arquivo.
const SUFIXO_METODO_CLAUDE_MD =
  "Antes de agir, carregue e siga a instrucao de metodo do CLAUDE.md deste workspace.";

// Título da janela: usado em DOIS lugares que precisam bater byte-a-byte.
// (1) argumento de `cmd.exe start "<título>"` mais abaixo — aqui é `cmd.exe`
// reinterpretando a linha de comando, não PowerShell, e as aspas duplas são
// o próprio delimitador do argumento (não dá pra escapar, só evitar); (2)
// `$Host.UI.RawUI.WindowTitle` setado DE DENTRO do .ps1 (montarConteudoPs1,
// lib/ps1Sessao.ts), onde passa por escaparAspaSimples como qualquer outro
// valor interpolado. Continua puramente best-effort: título ruim nunca pode
// impedir a sessão de abrir, sanitiza fora os caracteres que o cmd.exe trata
// como especiais e cai no genérico se sobrar vazio. Puramente pra
// identificação VISUAL do usuário (Alt+Tab, barra de tarefas — com 3-5 sessões
// abertas ele não conseguia dizer qual era qual, motivação original do
// pedido); desde a 2ª causa raiz do foco de janela (26/08/2026, ver
// montarConteudoFocoPs1 em lib/ps1Sessao.ts) NÃO é mais a chave que o
// mecanismo de foco usa pra reachar a sessão depois — claude.exe reescreve
// esse título pouco depois de subir, então nenhuma string aqui fica estável
// o bastante pra comparar; quem faz essa correlação agora é PID, via
// sidecar (lerPidDoSidecarBestEffort, lib/sessaoClaude.ts).
function tituloJanelaSeguro(tituloTarefa: string): string {
  const limpo = tituloTarefa
    .replace(/["%^&|<>]/g, "")
    .replace(/[\r\n\t]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 60);
  return limpo ? `Claude - ${limpo}` : "Claude - retomar";
}

// Tenta focar (restaurar + trazer pra frente) a janela do processo com o PID
// passado, via um .ps1 curto e descartável (montarConteudoFocoPs1,
// lib/ps1Sessao.ts) que chama SetForegroundWindow do Windows. Best-effort,
// mesma filosofia do resto desta rota: qualquer falha (janela já fechada,
// PID morto, Windows recusou o foco) devolve false, NUNCA lança; quem chama
// trata false como "não focável", tenta a próxima sessão aberta ou cai no
// fluxo de abrir janela nova. NÃO usa `cmd.exe /c start`: ao contrário do
// .ps1 que abre uma sessão interativa nova, este não precisa de
// janela/console própria; só roda, chama a API do Windows, e sai. NÃO
// exportada: route.ts só pode exportar handlers HTTP (ver comentário no topo
// de lib/ps1Sessao.ts).
function tentarFocarJanela(pid: number): Promise<boolean> {
  const tempPath = join(tmpdir(), `tarefas-foco-${Date.now()}.ps1`);
  let conteudo: string;
  try {
    conteudo = montarConteudoFocoPs1({ pid });
  } catch (err) {
    console.error(`tentarFocarJanela: PID inválido (${pid})`, err);
    return Promise.resolve(false);
  }
  return writeFile(tempPath, conteudo, "utf-8")
    .then(
      () =>
        new Promise<boolean>((resolvePromise) => {
          // timeout: 5000 (mesmo valor de confirmarIdentidadeProcessos em
          // lib/sessoes.ts, pelo mesmo motivo): best-effort nunca pode travar
          // o clique indefinidamente esperando um PowerShell filho. O .ps1
          // aqui compila C# em runtime (Add-Type), o que pode levar segundos
          // a frio, mais ainda sob antivírus escaneando; windowsHide evita
          // até um flash de console deste script auxiliar roubar o foco bem
          // no instante em que a janela-alvo de verdade deveria recebê-lo.
          execFile(
            "powershell.exe",
            ["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", tempPath],
            { timeout: 5000, windowsHide: true },
            (err) => {
              if (err) {
                console.error(`tentarFocarJanela: falha ao focar janela do PID ${pid}`, err);
                resolvePromise(false);
                return;
              }
              resolvePromise(true);
            }
          );
        })
    )
    .catch((err) => {
      console.error(`tentarFocarJanela: falha ao escrever .ps1 temporário pro PID ${pid}`, err);
      return false;
    });
}

// Acha o handoff mais recente na pasta-alvo: nome só precisa CONTER
// "handoff" (case-insensitive) e terminar em .md — cobre HANDOFF.md,
// _HANDOFF.md, HANDOFF-ATUAL.md etc. Desempate por mtime. Best-effort de
// propósito (try/catch cobre tudo): pasta sem handoff, erro de leitura
// (permissão, pasta apagada entre o existsSync lá em cima e aqui) nunca
// podem quebrar a rota — na pior das hipóteses cai no PROMPT_RETOMAR
// genérico.
function encontrarHandoffMaisRecente(pasta: string): string | null {
  try {
    const candidatos = readdirSync(pasta)
      .filter((nome) => /handoff/i.test(nome) && nome.toLowerCase().endsWith(".md"))
      .map((nome) => ({ nome, mtime: statSync(join(pasta, nome)).mtimeMs }));
    if (candidatos.length === 0) return null;
    candidatos.sort((a, b) => b.mtime - a.mtime);
    return candidatos[0].nome;
  } catch {
    return null;
  }
}

// Limpeza best-effort de arquivos órfãos (correção 5, auditoria 12/08/2026;
// estendida na Task 6 pro sidecar de PID em tarefas-sessao-*.pid), extraída
// pra lib/limpezaOrfaos.ts (mesmo motivo do cabeçalho de lib/ps1Sessao.ts:
// route.ts só pode exportar seus handlers HTTP, então a lógica testável mora
// em lib/ e esta rota só chama). Ver lá o comentário completo sobre por que
// isto existe: fechar a janela no X mata a árvore de processos sem rodar o
// self-cleanup, e tanto o .ps1 quanto o sidecar vazam pelo mesmo caminho.


// Abre uma NOVA sessão interativa do Claude Code numa janela de terminal
// separada, já dentro da pasta da tarefa e com a primeira mensagem pedindo
// pra retomar do handoff. Por que isso é seguro só aqui: ver comentário em
// app/api/abrir-pasta/route.ts.
export async function POST(request: NextRequest) {
  // M-1: JSON malformado virava 500 (exceção sem try/catch nenhum ao redor)
  // — isolado aqui, só o parse, pra devolver 400 limpo sem mudar nada do
  // fluxo abaixo. `path` continua aceito no corpo (não quebra chamador
  // antigo que ainda mande os dois campos), mas não é mais lido aqui — ver
  // correção 2 logo abaixo.
  let taskId: unknown;
  try {
    ({ taskId } = await request.json());
  } catch {
    return NextResponse.json({ error: "corpo da requisição não é JSON válido" }, { status: 400 });
  }

  // Correção 2 (auditoria 12/08/2026): `taskId` era opcional — quando
  // ausente, o `path` do corpo continuava valendo direto (só barrado pelo
  // containment em E:\work), o que tornava a validação por banco (correção
  // 1 original) contornável por qualquer chamador que simplesmente
  // omitisse `taskId`. Agora `taskId` é obrigatório e o sourcePath do banco
  // é a ÚNICA fonte de verdade — sem fallback pro `path` do corpo.
  if (typeof taskId !== "string" || !taskId) {
    return NextResponse.json({ error: "taskId ausente" }, { status: 400 });
  }

  await initPrisma();
  const tarefa = await prisma.task.findUnique({
    where: { id: taskId },
    select: { sourcePath: true, title: true, description: true },
  });
  if (!tarefa) {
    return NextResponse.json({ error: `tarefa não encontrada: ${taskId}` }, { status: 400 });
  }
  if (!tarefa.sourcePath || !tarefa.sourcePath.trim()) {
    return NextResponse.json(
      { error: `tarefa ${taskId} não tem sourcePath registrado` },
      { status: 400 }
    );
  }
  const pathEfetivo: string = tarefa.sourcePath;

  const pathResolvido = resolve(pathEfetivo);
  const raizWorkspace = raizDoWorkspace();
  if (!raizWorkspace) {
    return NextResponse.json(
      { error: "defina TAREFAS_WORKSPACE_ROOT (pasta raiz dos seus projetos) para usar este botão" },
      { status: 400 }
    );
  }
  if (!dentroDoWorkspace(pathResolvido, raizWorkspace)) {
    return NextResponse.json(
      { error: "path fora do workspace — regras-da-casa não serão carregadas" },
      { status: 400 }
    );
  }
  if (!existsSync(pathResolvido)) {
    return NextResponse.json({ error: `caminho não existe: ${pathResolvido}` }, { status: 400 });
  }
  if (!existsSync(CLAUDE_EXE_PATH)) {
    return NextResponse.json({ error: `claude.exe não encontrado em ${CLAUDE_EXE_PATH}` }, { status: 500 });
  }

  // Anti-CSRF pra esta rota especificamente (correção 2, auditoria
  // 12/08/2026; extraída pra lib/originGuard.ts em 12/08/2026 pra ser
  // compartilhada com abrir-pasta/route.ts). `server.mjs` já tem um gate
  // equivalente pra todo método mutável (achado I-1, ver
  // lib/originGuard.ts) — isso aqui é defesa em profundidade direto na
  // rota, sem depender de nenhuma camada por cima continuar no lugar. Mesmo
  // espírito fail-closed do originGuard: qualquer ambiguidade bloqueia,
  // porque o pior caso de deixar passar aqui é abrir um processo do SO a
  // partir de uma aba/página arbitrária.
  //
  // Fallback é Referer, NUNCA comparar o HOST extraído do Origin contra
  // `request.nextUrl.host`: a primeira versão caía nisso, mas `request.nextUrl`
  // é o próprio Next reconstruindo o host A PARTIR do header Host da própria
  // requisição — ou seja, aquela comparação era tautológica e nunca
  // bloqueava nada. Um POST cross-site com `Origin: null` (iframe sandboxed
  // com `allow-forms`, corpo `text/plain` moldado como JSON —
  // `request.json()` não valida Content-Type) passava sempre que o header
  // Host existisse, que é sempre. Achado de revisão às cegas, 12/08/2026.
  //
  // `origemAutorizadaNaRota` (abaixo) valida contra PORTA_SERVIDOR, uma
  // porta fixada na inicialização do processo — não contra
  // `request.nextUrl.origin` (bug real de produção, 13/08/2026: nextUrl.origin
  // vinha hardcoded em "http://localhost:3000" neste custom server, já que
  // server.mjs não passa hostname/port pro `next({...})`, bloqueando com 403
  // todo POST legítimo vindo da porta real) nem contra um "esperada" montado
  // a partir do header Host de cada requisição (variante intermediária,
  // também descartada na mesma data: um cliente que controla o Host tanto
  // quanto o Origin — DNS rebinding — faria os dois baterem entre si sendo
  // ambos hostis). Ver comentário completo em lib/originGuard.ts.
  //
  // Checagem de origem só AQUI (achado de revisão às cegas, 12/08/2026): a
  // primeira versão rodava isso antes até do parse do JSON, e como
  // `origemAutorizadaNaRota` fecha (retorna false) sem Origin nem Referer,
  // todo teste que manda um POST "cru" pra checar validação de entrada —
  // JSON malformado, path ausente, caminho inexistente, nenhum deles envia
  // esses headers — passava a receber 403 em vez do 400 esperado
  // (scripts/test-abrir-rotas.ts). A validação de entrada acima não tem
  // efeito colateral nenhum (só leitura), então não há problema de segurança
  // em rodá-la antes; o que precisa estar atrás do gate de origem é só o que
  // *faz* algo — timer, limpeza de .cmd, escrita de arquivo, abrir processo
  // — e isso é exatamente o que vem a partir daqui.
  if (!origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))) {
    return NextResponse.json({ error: "origem não confiável" }, { status: 403 });
  }

  // Foco de janela existente (design 2026-08-25, substitui o aviso de
  // sessão duplicada mergeado em 25/08/2026; achado de uso real, o usuário
  // esperava que a janela já aberta viesse pra frente, não que o app
  // perguntasse se queria abrir outra). Roda DEPOIS do gate de origem
  // (mesma regra do resto desta rota) e ANTES de startTimeEntryBestEffort/
  // writeFile/execFile do fluxo de abrir janela nova.
  //
  // Foco por PID, não por título (2ª causa raiz descoberta ao vivo,
  // 26/08/2026, ver montarConteudoFocoPs1 em lib/ps1Sessao.ts pro histórico
  // completo): a versão anterior (foco por título) resolveu a 1ª causa raiz
  // (Windows Terminal interceptando a criação do console — resolvida
  // trocando a config da máquina), mas a 1ª verificação de ponta a ponta
  // pelo fluxo real do app (com claude.exe de verdade, não um .ps1
  // sintético) reproduziu uma 2ª causa raiz: claude.exe reescreve o título
  // do console pouco depois de subir (indicador de atividade mais resumo
  // dinâmico da conversa), então o título gravado em SessaoClaude.
  // tituloJanela nunca mais bate com a janela real — problema estrutural do
  // título, não do código. PID não reescreve: identifica o PROCESSO, não o
  // texto que ele desenha na barra de título. Não usa `SessaoClaude.spawnPid`
  // cacheado no banco (capturado ~2s após o spawn, fire-and-forget, pode
  // ficar null por corrida sob carga); lê o PID AO VIVO do sidecar no
  // instante do clique (`lerPidDoSidecarBestEffort`, lib/sessaoClaude.ts).
  // Sem checagem de identidade de processo além disso (a lib/sessoes.ts
  // Get-CimInstance é overkill pra isto): se o PID não resolve janela viva,
  // a tentativa simplesmente falha e cai pro fluxo de abrir nova, sem custo
  // de correção.
  //
  // Best-effort de ponta a ponta: qualquer falha em qualquer etapa (consulta
  // ao banco, sidecar ausente, .ps1 de foco falhando) degrada pra "nenhuma
  // sessão focável", que cai no fluxo de sempre (abre janela nova); nunca
  // impede a sessão que o usuário pediu ao clicar, nunca lança, sempre loga via
  // console.error dentro de cada função chamada aqui.
  //
  // Se ALGUMA candidata focar: responde 200 aqui mesmo e PARA; nenhum
  // timer novo, nenhuma SessaoClaude nova, nenhuma janela nova, sem
  // diálogo nenhum no front (app/components/abrirClaude.ts nem sabe que
  // isso aconteceu, só vê {ok:true}).
  const candidatosAbertos = await buscarSessoesAbertasParaFoco(taskId);
  for (const candidato of candidatosAbertos) {
    const pidAoVivo = await lerPidDoSidecarBestEffort(candidato.claudeSessionId);
    if (pidAoVivo !== null && (await tentarFocarJanela(pidAoVivo))) {
      return NextResponse.json({ ok: true });
    }
  }
  // Nenhuma das candidatas focou (sidecar ausente/PID morto pra todas, ou a
  // tentativa de foco falhou de verdade): segue pro fluxo de abrir janela
  // nova abaixo, como se não houvesse nenhuma sessão aberta pra esta tarefa.

  // sourcePath pode legitimamente ser um arquivo (ex.: handoff específico) —
  // abrir-pasta lida bem com isso (Explorer seleciona o arquivo), mas `cd /d`
  // falha se apontar pra um arquivo. Usa a pasta-mãe nesse caso.
  const pastaAlvo = statSync(pathResolvido).isDirectory() ? pathResolvido : dirname(pathResolvido);

  // Timer (Fase 3). Best-effort por decisão de design (§4.1/§6.5): falha do
  // timer degrada para "sem timer", JAMAIS impede abrir a sessão — abrir o
  // Claude Code é o que o usuário pediu ao clicar; medir é secundário.
  // SEGURANÇA: taskId é usado só como chave de busca (aqui e na consulta do
  // sourcePath acima). Nunca entra no conteúdo do .ps1, nunca vira caminho,
  // nunca é concatenado em comando. Não precisa mais checar o tipo aqui —
  // taskId já foi validado como string obrigatória (correção 2) lá em cima.
  await startTimeEntryBestEffort(taskId);

  // Fase 6 (dashboard de sessões, design 2026-08-23 §3.2): a rota decide o
  // sessionId ANTES de abrir, em vez de tentar descobrir depois qual nasceu.
  // Impõe esse UUID via `--session-id` no .ps1 (mais abaixo), o que faz o
  // arquivo de transcript nascer com esse nome exato (<claudeSessionId>.jsonl)
  // e o WorkLog gravado pelo hook Stop levar o mesmo valor em `sessionId`.
  // Correlação Task/janela/transcript/WorkLog vira igualdade de chave, não
  // heurística de cwd mais horário (que quebra com 2 janelas na mesma pasta,
  // o caso que motivou esta fase). randomUUID() é v4, não vem do usuário nem
  // da rede, mas mesmo assim passa por escaparAspaSimples() como qualquer
  // valor interpolado no .ps1 (ver o comentário da própria função): a regra
  // deste arquivo é "todo valor interpolado é escapado", sem exceção pra
  // quem "parece" seguro.
  //
  // Verificado ao vivo nesta máquina (22/08/2026, Claude Code CLI 2.1.238):
  // `--session-id <uuid>` colocado ANTES do prompt posicional convive bem com
  // ele; `session_id` na resposta e o nome do .jsonl batem exatamente com o
  // UUID passado. Ordem usada abaixo (flags primeiro, prompt por último)
  // reflete o que foi testado, não presumido.
  const claudeSessionId = randomUUID();

  // Correção (Important, revisão da Task 5, 23/08/2026): claudeSessionId
  // precisa nascer AQUI (o .ps1 abaixo já embute ele via --session-id), mas o
  // REGISTRO da SessaoClaude (registrarSessaoBestEffort, logo abaixo) só
  // acontece depois que writeFile confirma que o .ps1 existe de verdade.
  // Antes, o registro rodava antes de writeFile/execFile: se qualquer um dos
  // dois falhasse (500 pro chamador, nenhuma janela aberta, nenhum .jsonl
  // real do Claude Code nunca criado), a linha da SessaoClaude sobrevivia no
  // banco com encerradaEm null — indistinguível de uma sessão realmente
  // aberta pro dashboard (Task 7). Continua best-effort pela mesma filosofia
  // de sempre: nada disso muda a resposta da rota pro chamador, e qualquer
  // falha aqui vai por console.error, nunca um catch silencioso.

  // Correção 5: varre %TEMP% por scripts órfãos de sessões anteriores antes
  // de criar o de agora — não bloqueia nem falha a rota se algo der errado.
  limparArquivosOrfaosBestEffort();

  // Correção 4: tenta resolver o handoff certo sozinho em vez de sempre usar
  // o texto genérico; cai no genérico só se não achar nada.
  const handoff = encontrarHandoffMaisRecente(pastaAlvo);
  const promptBase = handoff
    ? `Retome o trabalho deste diretorio a partir de ${handoff}.`
    : PROMPT_RETOMAR;
  const promptRetomar = `${promptBase} ${focoTarefa(tarefa.title, tarefa.description)} ${SUFIXO_METODO_CLAUDE_MD}`;

  // Computado UMA VEZ, usado nos dois lugares que precisam bater
  // byte-a-byte: o .ps1 (vira o WindowTitle real da janela) e o registro no
  // banco (vira o que o mecanismo de foco procura depois).
  const tituloJanela = tituloJanelaSeguro(tarefa.title);

  // Arquivo .ps1 temporário em vez de montar a linha de comando na mão —
  // evita todo o problema de aspas aninhadas do `cmd /c start ... claude "..."`
  // (mesmo motivo pelo qual as rotinas em _sistema/rotinas usam .cmd, só que
  // aqui o script em si é PowerShell, não cmd).
  const tempPath = join(tmpdir(), `tarefas-retomar-${Date.now()}.ps1`);
  const conteudo = montarConteudoPs1({ pastaAlvo, claudeSessionId, promptRetomar, tituloJanela });

  // Correção 6: writeFile podia estourar como erro genérico 500 do Next
  // (stack trace exposto, sem contexto) — try/catch devolve mensagem
  // específica.
  try {
    await writeFile(tempPath, conteudo, "utf-8");
  } catch (err) {
    const mensagem = err instanceof Error ? err.message : String(err);
    return NextResponse.json({ error: `falha ao preparar sessão: ${mensagem}` }, { status: 500 });
  }

  // Registro best-effort da SessaoClaude (mesma filosofia do
  // startTimeEntryBestEffort lá em cima): falha aqui NUNCA impede a sessão de
  // abrir, só perde a linha do dashboard. spawnPid/bootAt ficam null NESTE
  // create: o processo real ainda não existe neste instante (o .ps1 só é
  // executado pelo execFile mais abaixo). Quem os preenche é a leitura
  // best-effort do sidecar, agendada só depois do execFile confirmar sucesso
  // (Task 6, Step 2b, ver o setTimeout mais abaixo). Roda só depois do
  // writeFile acima ter confirmado que o .ps1 existe de verdade, ver
  // comentário grande logo acima de claudeSessionId.
  await registrarSessaoBestEffort({
    claudeSessionId,
    taskId,
    tituloJanela,
    cwd: pastaAlvo,
    spawnPid: null,
    bootAt: null,
  });

  // Parâmetro renomeado pra `resolvePromise` (era `resolve`) só aqui — este
  // arquivo agora também importa `resolve` de node:path lá em cima, e
  // reaproveitar o mesmo nome pro resolver da Promise sombreava o import.
  //
  // Voltou pro `cmd.exe /c start` simples (4ª e última versão deste
  // mecanismo, revisão de branch inteira, 26/08/2026 — histórico completo
  // (PID direto, fallback pro processo pai forçando conhost.exe, wt.exe -w
  // new + título) em _historico/): nenhuma das 3 tentativas anteriores
  // funcionava enquanto "Aplicativo de terminal padrão" da máquina estava
  // em "Deixar o Windows decidir" — Windows Terminal interceptava a criação
  // do console num nível mais baixo do que qualquer uma delas alcançava, e
  // por cima disso ignorava tanto `$Host.UI.RawUI.WindowTitle` quanto
  // sequência de escape OSC pro título da aba (testado ao vivo, sem
  // explicação encontrada no `settings.json`). A correção real não era de
  // código: o usuário mudou essa configuração pra "Windows Console Host"
  // (Configurações > Privacidade e segurança > Para desenvolvedores >
  // Terminal), e com ISSO o `cmd /c start "título" powershell.exe -File
  // ...` original volta a funcionar exatamente como sempre funcionou antes
  // do Windows Terminal virar padrão: `conhost.exe` (não mais
  // `WindowsTerminal.exe`) é o dono de cada janela, 1 processo dedicado por
  // sessão, `MainWindowHandle`/`MainWindowTitle` corretos — confirmado ao
  // vivo nesta máquina depois da mudança. O foco de janela existente
  // (`montarConteudoFocoPs1`, lib/ps1Sessao.ts) é feito por PID, não por
  // título, porque claude.exe reescreve o título depois de subir.
  // `powershell.exe` (Windows PowerShell 5.1) em vez de `pwsh` de propósito:
  // vem instalado por padrão em qualquer Windows, enquanto o PowerShell 7+
  // é opcional. -NoLogo/-NoProfile evitam texto de boas-vindas e o
  // profile.ps1 do usuário atrasando a abertura; -ExecutionPolicy Bypass só
  // pra ESTE processo (não muda a policy da máquina) permite rodar o .ps1
  // temporário mesmo que a policy padrão do sistema seja Restricted.
  return new Promise<NextResponse>((resolvePromise) => {
    execFile(
      "cmd.exe",
      [
        "/c",
        "start",
        tituloJanela,
        "powershell.exe",
        "-NoLogo",
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        tempPath,
      ],
      async (err) => {
        if (err) {
          // Correção (Important, revisão da Task 5, 23/08/2026): a
          // SessaoClaude já foi registrada acima (writeFile tinha
          // sucedido), mas a janela nunca chegou a abrir de verdade — sem
          // isto, a linha ficava com encerradaEm null pra sempre (sessão
          // "fantasma"). encerrarSessao já é best-effort por conta própria
          // (lib/sessaoClaude.ts: sempre loga via console.error, nunca
          // lança) — nunca muda a resposta 500 já decidida abaixo, só evita
          // o falso "aberta" no dashboard (Task 7).
          await encerrarSessao(claudeSessionId, new Date());
          resolvePromise(NextResponse.json({ error: err.message }, { status: 500 }));
          return;
        }
        // Task 6, Step 2b (design §3.3, correção da revisão v2): a própria
        // rota captura spawnPid/bootAt, sem depender do painel /sessoes
        // estar aberto: se essa captura dependesse do poll da Task 7, uma
        // sessão aberta e fechada com o painel fechado nunca ganharia PID e
        // ficaria "indeterminada" pra sempre (é exatamente a categoria que o
        // painel esquece de abrir, §6.1). `void` deliberado: a rota já
        // respondeu ao clique (resolvePromise logo abaixo), não espera pelas
        // retentativas. Com retentativas (melhoria 4.1 da consulta herdr,
        // lib/sessaoClaude.ts capturarSpawnPidComRetentativasBestEffort)
        // desde 26/08/2026: antes, uma tentativa só ~2s após o spawn: se o
        // processo demorasse mais que isso pra escrever o sidecar (sob
        // carga, confirmado ao vivo), a linha nascia indeterminada pra
        // sempre. Best-effort do mesmo jeito: nunca lança, nunca impede a
        // resposta já dada ao clique.
        void capturarSpawnPidComRetentativasBestEffort(claudeSessionId);
        resolvePromise(NextResponse.json({ ok: true }));
      }
    );
  });
}
