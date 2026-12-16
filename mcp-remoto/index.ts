// Ponto de entrada do conector remoto (fase 1). Só leitura. Escuta em 127.0.0.1.
//
// SEGURANÇA DO BANCO: este processo NUNCA assume o banco padrão do app (tarefas.db).
// É obrigatório dizer, com TAREFAS_REMOTO_DB, qual arquivo SQLite abrir. Se a variável
// faltar, ou o arquivo não existir (o SQLite criaria um arquivo vazio), o processo sai com erro.
// DATABASE_URL é definido ANTES do import() dinâmico de dados.ts, porque lib/prisma.ts lê a
// variável quando o módulo é carregado (um import estático seria içado para antes desta linha).
//
// SEGURANÇA DO ACESSO: o OAuth (Google como identidade, só o e-mail permitido) é SEMPRE ligado.
// Nenhuma variável de ambiente desliga a autenticação nem troca o Google. Faltou configuração: sai com erro.
import { existsSync } from "node:fs";
import path from "node:path";
import { CAMINHO_ENV, HOST, lerConfig, lerConfigAuth } from "./config.ts";
import { Armazem } from "./oauth/armazem.ts";
import { criarIdentidadeGoogle, lerCredenciaisGoogle } from "./oauth/identidade.ts";
import { ProvedorOAuth } from "./oauth/provedor.ts";

const caminhoBanco = process.env.TAREFAS_REMOTO_DB;
if (!caminhoBanco) {
  console.error("Defina TAREFAS_REMOTO_DB com o caminho do arquivo SQLite a abrir. Este servidor não usa o banco padrão.");
  process.exit(1);
}
const banco = path.resolve(caminhoBanco);
if (!existsSync(banco)) {
  console.error("O arquivo apontado por TAREFAS_REMOTO_DB não existe. Nada foi criado.");
  process.exit(1);
}

let config;
let auth;
let credenciais;
try {
  config = lerConfig();
  auth = lerConfigAuth(process.env, config.porta);
  credenciais = lerCredenciaisGoogle(CAMINHO_ENV);
} catch (e) {
  console.error(e instanceof Error ? e.message : "Configuração inválida.");
  process.exit(1);
}
if (!config.hostsPermitidos.includes(auth.hostPublico)) config.hostsPermitidos.push(auth.hostPublico);

const armazem = new Armazem(auth.caminhoOauthDb);
if (!armazem.existeCliente()) {
  console.error("Nenhum cliente OAuth cadastrado. Rode antes: npx tsx mcp-remoto/gerar-cliente.ts");
  armazem.fechar();
  process.exit(1);
}
const provedor = new ProvedorOAuth({
  armazem,
  identidade: criarIdentidadeGoogle({ ...credenciais, redirectUri: auth.redirectUriGoogle }),
  urlRecurso: auth.urlRecurso,
  redirectUris: auth.redirectUrisClaude,
  emailPermitido: auth.emailPermitido,
});

process.env.DATABASE_URL = `file:${banco}`;
const { criarDados, desconectar } = await import("./dados.ts");
const { criarApp } = await import("./servidor.ts");

const app = criarApp(criarDados(), config, provedor, { urlPublica: auth.urlPublica, urlRecurso: auth.urlRecurso });
const servidor = app.listen(config.porta, HOST, () => {
  console.log(`ouvindo em http://${HOST}:${config.porta}/mcp (workspaces: ${config.workspacesPermitidos.join(",")}; emissor: ${auth.urlPublica})`);
});
servidor.on("error", (e: NodeJS.ErrnoException) => {
  console.error(`falha ao abrir a porta ${config.porta}: ${e.code ?? "erro"}`);
  process.exit(1);
});

async function encerrar(): Promise<void> {
  servidor.close();
  armazem.fechar();
  await desconectar();
  process.exit(0);
}
process.on("SIGINT", () => void encerrar());
process.on("SIGTERM", () => void encerrar());
