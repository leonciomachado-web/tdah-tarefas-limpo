// Endereço de cada conta de e-mail, para a tela. Mesmas variáveis e padrões de
// `rust/tarefas-dados/src/local.rs`.
export function emailsDasContas(env: Record<string, string | undefined> = process.env): Record<string, string> {
  return {
    pessoal: env.TAREFAS_EMAIL_PESSOAL?.trim() ? env.TAREFAS_EMAIL_PESSOAL : "pessoal@example.com",
    trabalho: env.TAREFAS_EMAIL_TRABALHO?.trim() ? env.TAREFAS_EMAIL_TRABALHO : "trabalho@example.com",
  };
}
