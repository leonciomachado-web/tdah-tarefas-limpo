// Gera o client_id e o segredo do conector do Claude. Rode NO SEU TERMINAL (não por sessão do Claude):
//   $env:TAREFAS_REMOTO_DADOS = "E:\caminho\fora-do-git"
//   npx tsx mcp-remoto/gerar-cliente.ts
// O par aparece uma vez na tela e também fica em <pasta de dados>\cliente-claude.txt (apague depois de colar no Claude).
// O servidor guarda só o hash do segredo.
import { writeFileSync } from "node:fs";
import path from "node:path";
import { Armazem } from "./oauth/armazem.ts";
import { gerarCliente } from "./oauth/cliente.ts";

const dir = process.env.TAREFAS_REMOTO_DADOS;
if (!dir) {
  console.error("Defina TAREFAS_REMOTO_DADOS com a pasta (fora do git) onde fica o oauth.db.");
  process.exit(1);
}
const armazem = new Armazem(path.join(path.resolve(dir), "oauth.db"));
try {
  const { clientId, segredo } = gerarCliente(armazem);
  const arquivo = path.join(path.resolve(dir), "cliente-claude.txt");
  writeFileSync(arquivo, `client_id: ${clientId}\nclient_secret: ${segredo}\n\nApague este arquivo depois de colar os dois valores no Claude.\n`, { flag: "wx" });
  console.log("Cliente criado. Cole estes dois valores no Claude (Use your own OAuth client):");
  console.log(`  client_id:     ${clientId}`);
  console.log(`  client_secret: ${segredo}`);
  console.log(`Cópia em ${arquivo} (apague depois).`);
} catch (e) {
  console.error(e instanceof Error ? e.message : "Falha ao gerar o cliente.");
  process.exitCode = 1;
} finally {
  armazem.fechar();
}
