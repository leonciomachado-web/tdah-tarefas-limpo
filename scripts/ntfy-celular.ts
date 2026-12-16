// Ajuda para ligar o ntfy no celular. Guia completo:
// docs/guia-ntfy-celular-2026-11-27.md
//
//   npx tsx scripts/ntfy-celular.ts --listar   só mostra, sem rede: servidor, tópicos em uso e o que falta configurar
//   npx tsx scripts/ntfy-celular.ts --testar   PUBLICA uma mensagem de teste em cada tópico (sai para fora: rode só
//                                              depois de assinar os tópicos no celular)
//
// O teste do alerta usa prioridade 5, a mesma do alerta real: com 4 a mensagem chegou e não tocou (30/11).
// Nunca imprime token nem o nome completo de tópico privado (só o início e o tamanho).
import { enviarNtfy, topicoAlerta } from "../lib/ntfy.ts";
import { topicoVivo } from "../lib/vigiaVivo.ts";

const TOPICO_DIGEST = process.env.NTFY_TOPIC ?? "tarefas-digest";

const NOMES_PADRAO = ["tarefas-digest", "tarefas-prazo-fatal"];
// Nome padrão aparece inteiro; nome escolhido pelo usuário (privado) aparece só no início.
function mascarar(nome: string): string {
  return NOMES_PADRAO.includes(nome) ? nome : `${nome.slice(0, 8)}... (${nome.length} caracteres)`;
}

interface Linha { usado: string; topico: string; publico: boolean; quem: string }
const linhas: Linha[] = [
  { usado: "Digest das 07:30, check-in da manhã e da noite, avisos de atenção/schema/aguardando", topico: TOPICO_DIGEST, publico: false, quem: "NTFY_TOPIC (padrão tarefas-digest)" },
  { usado: "Alerta de prazo fatal e aprovação de sessão (toca no celular)", topico: topicoAlerta(), publico: false, quem: "NTFY_TOPICO_PRAZO (padrão tarefas-prazo-fatal; leitura anônima fechada no servidor em 30/11/2026)" },
];
const vivo = topicoVivo();
if (vivo) linhas.push({ usado: "Sinal 'estou vivo' do vigia (fase 2; ninguém precisa assinar)", topico: vivo, publico: false, quem: "NTFY_TOPICO_VIVO" });

const url = process.env.NTFY_URL;
console.log(`Servidor (NTFY_URL): ${url ? url : "AUSENTE"}`);
console.log(`Login do PC (NTFY_TOKEN): ${process.env.NTFY_TOKEN ? "definido" : "ausente"}`);
console.log(`Botão 'Já enviei' (NTFY_TOPICO_RESPOSTA): ${process.env.NTFY_TOPICO_RESPOSTA ? "definido" : "ausente"}`);
console.log(`Pushover (PUSHOVER_TOKEN e PUSHOVER_USER): ${process.env.PUSHOVER_TOKEN && process.env.PUSHOVER_USER ? "definido" : "ausente"}`);
console.log("\nTópicos que o app usa:");
for (const l of linhas) console.log(`- ${mascarar(l.topico)}  [${l.publico ? "PÚBLICO: leitura anônima" : "exige login"}]  ${l.usado}  <- ${l.quem}`);
console.log(
  `\nNo celular, assine no app ntfy: ${linhas.slice(0, 2).map((l) => mascarar(l.topico)).join("  e  ")}` +
    "\n(nome privado: o valor inteiro está na variável de usuário do Windows indicada acima; copie de lá, não digite de memória)",
);

if (process.argv.includes("--testar")) {
  if (!url) {
    console.error("\nNTFY_URL ausente: nada enviado.");
    process.exit(1);
  }
  const agora = new Date().toLocaleString("pt-BR");
  const alvos = [
    { titulo: "Tarefas: teste do digest", mensagem: `Se esta mensagem chegou no celular, o tópico do digest está certo. (${agora})`, topico: TOPICO_DIGEST, prioridade: 3 as const },
    { titulo: "Tarefas: teste do alerta", mensagem: `Se esta mensagem tocou no celular, o tópico de alerta está certo. (${agora})`, topico: topicoAlerta(), prioridade: 5 as const },
  ];
  let falhou = false;
  for (const a of alvos) {
    try {
      await enviarNtfy(a);
      console.log(`enviado: ${a.titulo}`);
    } catch (e) {
      falhou = true;
      console.error(`FALHOU: ${a.titulo}: ${(e as Error).message}`);
    }
  }
  process.exit(falhou ? 1 : 0);
}
