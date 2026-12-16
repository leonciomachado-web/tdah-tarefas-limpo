export interface DigestInput {
  atrasadas: number;
  hoje: number;
  recorrenciasDevidasHoje: number;
  sugestoesPendentes: number;
  tarefasEstagnadasCount?: number; // count only; case/client titles never go to ntfy (privacy finding from the review gate)
  emailDigestPendentes?: number; // count only; assunto/remetente de e-mail nunca vai pro ntfy (design 2026-09-18-digestao-email-design.md §6)
}

// "Hidden entirely when all is well" principle (Leantime, design §9/A); a
// digest that shows up every day with "0 overdue" becomes wallpaper within
// a week. null means "don't send anything today", decided here, not by
// the caller.
export function montarDigest(input: DigestInput): string | null {
  const partes: string[] = [];
  if (input.atrasadas > 0) partes.push(`Atrasadas: ${input.atrasadas}`);
  if (input.hoje > 0) partes.push(`Hoje: ${input.hoje}`);
  if (input.recorrenciasDevidasHoje > 0) partes.push(`Recorrentes hoje: ${input.recorrenciasDevidasHoje}`);
  if (input.sugestoesPendentes > 0) partes.push(`Sugestões esperando: ${input.sugestoesPendentes}`);
  if (input.tarefasEstagnadasCount && input.tarefasEstagnadasCount > 0) {
    partes.push(`Estagnadas 30+ dias: ${input.tarefasEstagnadasCount}`);
  }
  if (input.emailDigestPendentes && input.emailDigestPendentes > 0) {
    partes.push(`E-mails novos no digest: ${input.emailDigestPendentes}`);
  }
  if (partes.length === 0) return null;
  return partes.join(". ") + ".";
}
