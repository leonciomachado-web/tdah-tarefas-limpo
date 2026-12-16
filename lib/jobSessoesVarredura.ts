import { prisma, initPrisma } from "./prisma.ts";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import { enviarNtfy, topicoAlerta } from "./ntfy.ts";
import { listarPendentesAprovacao, type PendenteAprovacao } from "./sessoes.ts";

/**
 * Varredura das sessoes do Claude Code (Marco 1 do /sessoes). Roda a cada
 * minuto por Scheduled Task e manda 1 ntfy quando uma sessao ENTRA em
 * "aguardando aprovacao" (transicao), nunca a cada minuto enquanto ela espera.
 *
 * Dedup sem migration: cada aviso enviado com sucesso grava uma linha
 * JobRun("sessoes-varredura", status ok) cujo detail carrega a chave
 * `<sessionId>@<desde ISO>`. Se o hook gravar outro sidecar para a mesma sessao
 * (novo pedido de permissao), `desde` muda e o aviso sai de novo. Sem sessao
 * aguardando nao grava nada (1440 linhas/dia seriam ruido); a vivacidade do job
 * fica com o ping do dead man's switch no .cmd.
 */

export function chaveAprovacao(p: Pick<PendenteAprovacao, "claudeSessionId" | "desde">): string {
  return `${p.claudeSessionId}@${p.desde.toISOString()}`;
}

export interface PendenteComTitulo extends PendenteAprovacao {
  titulo: string | null;
}

export function montarMensagemAprovacao(pendentes: PendenteComTitulo[]): string {
  const linhas = pendentes.map((p) => {
    const hora = p.desde.toLocaleTimeString("pt-BR", { timeZone: "America/Sao_Paulo", hour: "2-digit", minute: "2-digit" });
    return `- ${p.titulo ?? p.cwd ?? p.claudeSessionId} desde ${hora}`;
  });
  return `${pendentes.length} sessao(oes) esperando sua aprovacao:\n${linhas.join("\n")}`;
}

// Corpo do push: o topico tarefas-prazo-fatal aceita leitura anonima, entao NADA que
// identifique caso, orgao ou pasta pode sair aqui. O detalhe fica em /sessoes e no JobRun local.
export function montarPushAprovacao(qtd: number): string {
  return `${qtd} sessao(oes) aguardando aprovacao. Abra /sessoes.`;
}

export interface DepsVarredura {
  listar?: () => Promise<PendenteAprovacao[]>;
}

export async function runJobSessoesVarredura(
  now: Date,
  deps: DepsVarredura = {},
): Promise<{ status: "ok" | "avisou" | "alerta_falhou"; avisadas: number }> {
  const listar = deps.listar ?? (() => listarPendentesAprovacao());
  const aguardando = await listar();
  if (aguardando.length === 0) return { status: "ok", avisadas: 0 };
  await initPrisma();

  const novas: PendenteComTitulo[] = [];
  for (const s of aguardando) {
    const chave = chaveAprovacao(s);
    const jaAvisada = await prisma.jobRun.findFirst({
      where: { jobName: "sessoes-varredura", status: "ok", detail: { contains: chave } },
    });
    if (jaAvisada) continue;
    const linha = await prisma.sessaoClaude.findUnique({ where: { claudeSessionId: s.claudeSessionId } });
    novas.push({ ...s, titulo: linha?.tituloJanela ?? null });
  }
  if (novas.length === 0) return { status: "ok", avisadas: 0 };

  const hoje = logicalDateForJob("sessoes-varredura", now);
  const { id } = await comRetry(() => startJobRun("sessoes-varredura", hoje));
  const mensagem = montarMensagemAprovacao(novas);
  const chaves = novas.map((s) => chaveAprovacao(s));
  try {
    await comRetry(() => enviarNtfy({ titulo: "Tarefas: sessao aguardando aprovacao", mensagem: montarPushAprovacao(novas.length), prioridade: 5, topico: topicoAlerta() }));
  } catch (err) {
    const erro = err instanceof Error ? err.message : String(err);
    await comRetry(() => finishJobRun(id, "error", `${mensagem}\nntfy falhou: ${erro}`));
    return { status: "alerta_falhou", avisadas: 0 };
  }
  await comRetry(() => finishJobRun(id, "ok", `${mensagem}\n${chaves.map((c) => `[chave:${c}]`).join("\n")}`));
  return { status: "avisou", avisadas: novas.length };
}
