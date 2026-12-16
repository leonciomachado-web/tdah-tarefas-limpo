// Cadastro do ÚNICO cliente OAuth (o conector do Claude). O segredo só existe aqui, em memória, no momento da geração;
// o armazém guarda apenas o hash. Quem roda o gerador (o usuário, no terminal dele) recebe o par uma única vez.
import { Armazem, aleatorio } from "./armazem.ts";

export function gerarCliente(armazem: Armazem): { clientId: string; segredo: string } {
  if (armazem.existeCliente()) throw new Error("Já existe um cliente cadastrado. Para trocar, apague o arquivo oauth.db (isso derruba os tokens).");
  const clientId = `tarefas-${aleatorio(18)}`;
  const segredo = aleatorio(32);
  armazem.cadastrarCliente(clientId, segredo);
  return { clientId, segredo };
}
