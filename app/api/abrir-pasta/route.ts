import { NextRequest, NextResponse } from "next/server";
import { execFile } from "node:child_process";
import { statSync } from "node:fs";
import { win32 } from "node:path";
import { prisma, initPrisma } from "@/lib/prisma";
import { origemAutorizadaNaRota } from "@/lib/originGuard";

// Abre uma pasta (ou seleciona um arquivo) local no Explorer do Windows a
// partir do sourcePath salvo no banco para a tarefa. Só faz sentido porque
// este app roda 100% local (cliente e servidor na mesma máquina, uso único)
// — não expor isso num app com mais de um usuário ou acesso remoto.
//
// SEM containment de workspace aqui — ao contrário de app/api/abrir-claude/
// route.ts, que trava o path em E:\work (RAIZ_WORKSPACE/dentroDoWorkspace).
// Motivo: existem tarefas reais e legítimas com sourcePath fora do workspace
// (ex.: E:\ferramentas\transcritor-reels). Abrir uma pasta no Explorer fora
// do workspace é inofensivo; abrir uma sessão do Claude Code fora não é (as
// regras da casa não carregam) — a assimetria entre as duas rotas é
// proposital, não um esquecimento.
export async function POST(request: NextRequest) {
  // M-1: JSON malformado virava 500 (sem try/catch nenhum ao redor) — 400
  // limpo, mesmo padrão de app/api/abrir-claude/route.ts.
  let taskId: unknown;
  try {
    ({ taskId } = await request.json());
  } catch {
    return NextResponse.json({ error: "corpo da requisição não é JSON válido" }, { status: 400 });
  }

  // Correção 2 (auditoria 12/08/2026): taskId agora é obrigatório. Sem ele
  // não há como amarrar o pedido a uma tarefa real — o sourcePath do banco é
  // a ÚNICA fonte de verdade (mesma correção em app/api/abrir-claude/route.ts).
  if (typeof taskId !== "string" || !taskId) {
    return NextResponse.json({ error: "taskId ausente" }, { status: 400 });
  }

  await initPrisma();
  const tarefa = await prisma.task.findUnique({
    where: { id: taskId },
    select: { sourcePath: true },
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

  // explorer.exe usa "/" como prefixo de switch (/select, /root, /n...) no
  // seu próprio parser de linha de comando — um sourcePath salvo com barras
  // normais (comum em tarefas criadas via MCP) não é reconhecido como
  // caminho e o Explorer cai no local padrão (Documentos) em vez de navegar
  // até o alvo. fs aceita as duas formas, então isso nunca aparecia como erro
  // de "caminho não existe" — só normalizando pra "\" aqui é que corrige.
  const path = win32.normalize(tarefa.sourcePath);

  // Correção 1 (auditoria 12/08/2026): existsSync + statSync separados têm
  // uma corrida (o arquivo pode ser apagado entre as duas chamadas) e
  // existsSync sozinho não diz se o alvo é pasta ou arquivo — que é
  // exatamente o que decide o switch do Explorer abaixo. Uma única
  // statSync dentro de try/catch resolve as duas coisas de uma vez: se
  // lançar, o caminho não existe (ou não é acessível); se não lançar,
  // isDirectory() já diz o resto.
  let ehDiretorio: boolean;
  try {
    ehDiretorio = statSync(path).isDirectory();
  } catch {
    return NextResponse.json({ error: `caminho não existe: ${path}` }, { status: 400 });
  }

  // Anti-CSRF (auditoria 12/08/2026): esta rota não tinha checagem própria
  // — só o gate global de server.mjs (achado I-1, que barra outra MÁQUINA
  // na rede mas não o próprio navegador do usuário abrindo uma página
  // maliciosa localmente). abrir-pasta chama execFile("explorer.exe", ...)
  // a partir de um sourcePath do banco: menos grave que abrir uma sessão do
  // Claude Code, mas ainda assim um efeito colateral no SO disparável por
  // POST cego — mesma defesa em profundidade de abrir-claude/route.ts, via
  // lib/originGuard.ts (não duplica a lógica aqui). Mesmo texto/status
  // 403, por consistência entre as duas rotas.
  //
  // Posição: depois de TODA a validação de entrada (taskId, busca no banco,
  // sourcePath, statSync) — mesmo raciocínio de abrir-claude/route.ts: a
  // validação acima é só leitura, sem efeito colateral, então testes que
  // mandam POST "cru" pra checar 400 (JSON malformado, taskId ausente,
  // tarefa inexistente, sourcePath inexistente) continuam recebendo o
  // status esperado em vez de 403. O que precisa estar atrás do gate de
  // origem é só o que *faz* algo — aqui, só o execFile abaixo.
  // Valida contra PORTA_SERVIDOR (config fixada no boot), não contra
  // `request.nextUrl.origin` nem contra o header Host da requisição — ver
  // comentário de `origemAutorizadaNaRota` em lib/originGuard.ts pro bug
  // real de produção (nextUrl.origin hardcoded em "http://localhost:3000")
  // e pro achado de segurança que descartou a variante baseada em Host
  // (13/08/2026, ambos).
  if (!origemAutorizadaNaRota(request.headers.get("origin"), request.headers.get("referer"))) {
    return NextResponse.json({ error: "origem não confiável" }, { status: 403 });
  }

  return new Promise<NextResponse>((resolve) => {
    // execFile (não exec) — argumento vai como array, nunca interpolado
    // numa string de shell, então não há injeção de comando via o path.
    // "/n," força o Explorer a criar uma janela nova em vez de reaproveitar
    // uma já aberta — só faz sentido pra pasta. Achado da auditoria: havia
    // tarefas reais com sourcePath apontando pra um arquivo (.md), e "/n,"
    // nesse caso faz o Explorer tentar abrir/executar o arquivo direto.
    // "/select," abre a pasta-mãe com o arquivo já selecionado, sem
    // executá-lo — o comportamento certo pra esse caso.
    const arg = ehDiretorio ? `/n,${path}` : `/select,${path}`;
    execFile("explorer.exe", [arg], (err) => {
      // explorer.exe devolve exit code estranho às vezes mesmo abrindo com
      // sucesso (comportamento conhecido no Windows) — não trata como erro.
      resolve(NextResponse.json({ ok: true }));
    });
  });
}
