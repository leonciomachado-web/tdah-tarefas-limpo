// Escada de alerta de prazo fatal (plano: docs/plano-alerta-prazo-fatal-celular-2026-11-24.md).
// Lógica pura, sem banco nem rede: decide qual degrau disparar agora.
// Regra do usuário (24/11/2026): prazo 23:59 -> 17h começar, 21h confirmar; nunca só na hora do prazo.

export type Degrau = "comecar" | "confirmar" | "ultima";

export interface TarefaFatal {
  id: string;
  deadline: string; // "AAAA-MM-DD"
  deadlineTime: string | null; // "HH:MM"; nulo = 23:59
  plannedFor: string | null;
  plannedTime: string | null;
}

export const MARCA_FATAL = /#fatal\b/i;

export function ehFatal(descricao: string | null | undefined): boolean {
  return !!descricao && MARCA_FATAL.test(descricao);
}

function dataLocal(dia: string, hora: string): Date {
  return new Date(`${dia}T${hora}:00`); // hora local do PC (Brasília)
}

export function momentoPrazo(t: TarefaFatal): Date {
  return dataLocal(t.deadline, t.deadlineTime ?? "23:59");
}

export function chaveEstado(t: TarefaFatal): string {
  return `${t.id}|${t.deadline}T${t.deadlineTime ?? "23:59"}`;
}

// Horários dos degraus: "comecar" = 7h antes do prazo (23:59 -> 16:59), "confirmar" = 3h antes
// (20:59), "ultima" = 1h30 antes (22:29). A hora planejada da tarefa NÃO desloca o "comecar":
// o usuário quer sempre o aviso da tarde (correção de 24/11, 03h40); o calendário cobre a manhã.
export function horariosDegraus(t: TarefaFatal): Record<Degrau, Date> {
  const prazo = momentoPrazo(t).getTime();
  const h = 3600_000;
  return { comecar: new Date(prazo - 7 * h), confirmar: new Date(prazo - 3 * h), ultima: new Date(prazo - 1.5 * h) };
}

const ORDEM: Degrau[] = ["comecar", "confirmar", "ultima"];

// Devolve o degrau a disparar agora (só o mais recente já vencido e ainda não enviado)
// e a lista de degraus a marcar como enviados (os anteriores vencidos entram junto, para
// não disparar três alertas em sequência quando o PC volta de um desligamento).
// Reenvio (24/11, a pedido do usuário): depois dos degraus "confirmar" e "ultima", repete o alerta a
// cada ~10 min enquanto a tarefa continuar aberta (a rodada é de 10 min; 9 min absorve o atraso).
// O vigia só enxerga tarefas abertas, então concluir a tarefa no app para o reenvio.
export const INTERVALO_REENVIO_MS = 9 * 60_000;

export function degrauDevido(
  t: TarefaFatal,
  agora: Date,
  enviados: readonly string[],
  ultimoEnvio?: number, // epoch ms do último alerta enviado para esta tarefa; ausente = sem reenvio
): { disparar: Degrau | null; marcar: Degrau[] } {
  if (agora.getTime() >= momentoPrazo(t).getTime()) return { disparar: null, marcar: [] };
  const horarios = horariosDegraus(t);
  const vencidos = ORDEM.filter((d) => agora.getTime() >= horarios[d].getTime());
  if (vencidos.length === 0) return { disparar: null, marcar: [] };
  const ultimo = vencidos[vencidos.length - 1];
  if (enviados.includes(ultimo)) {
    const reenviar =
      ultimoEnvio !== undefined && ligaNoDegrau(ultimo) && agora.getTime() - ultimoEnvio >= INTERVALO_REENVIO_MS;
    return { disparar: reenviar ? ultimo : null, marcar: [] };
  }
  return { disparar: ultimo, marcar: vencidos.filter((d) => !enviados.includes(d)) };
}

// Degraus "firmes": os que repetem (reenvio). Antes também ligavam pelo Twilio; a ligação caiu no
// filtro de chamada do Android em 24/11 e hoje só sai com VIGIA_LIGAR=1 (ver o job).
export function ligaNoDegrau(d: Degrau): boolean {
  return d === "confirmar" || d === "ultima";
}

// Põe o nome das tarefas antes da mensagem (até 3, com 90 caracteres cada). Pedido do usuário em 16/12:
// o aviso genérico não dizia qual era o prazo. O título vai ao ntfy (e ia ao Pushover, removido em 18/12/2026), então
// o tópico do alerta NÃO pode voltar a ter leitura anônima. Espelho: `com_titulos` no Rust.
export function comTitulos(titulos: string[], mensagem: string): string {
  const validos = titulos.map((t) => t.trim()).filter(Boolean);
  const linhas = validos.slice(0, 3).map((t) => {
    const letras = Array.from(t);
    return letras.length > 90 ? `${letras.slice(0, 90).join("")}...` : t;
  });
  if (validos.length > 3) linhas.push(`e mais ${validos.length - 3}`);
  return [...linhas, mensagem].join("\n");
}

// Título e mensagem-base, sem dado de tarefa.
export function textoAlerta(d: Degrau, hora: string, qtd: number): { titulo: string; mensagem: string; fala: string } {
  const plural = qtd > 1 ? ` (${qtd} prazos)` : "";
  const titulo = `PRAZO FATAL hoje ${hora}${plural}`;
  if (d === "comecar") {
    return { titulo, mensagem: "Hora de começar. Abra o Tarefas.", fala: "" };
  }
  const mensagem = d === "confirmar" ? "Confirme que fez o envio. Abra o Tarefas." : "Última chamada. Abra o Tarefas agora.";
  const fala = `Atenção. Você tem prazo fatal hoje às ${hora.replace(":", " e ")}. ${
    d === "confirmar" ? "Confirme que fez o envio." : "Esta é a última chamada."
  } Abra o aplicativo Tarefas e marque como concluída.`;
  return { titulo, mensagem, fala };
}
