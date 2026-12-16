// ENTRADA SÓ DE TESTE do conector remoto (scripts/test-mcp-remoto.ts). Nunca use fora dos testes.
// Difere de mcp-remoto/index.ts em dois pontos: a identidade é FALSA (nunca chama o Google) e um token de acesso
// conhecido é semeado no armazém temporário, para o teste de dados poder entrar. A autenticação continua LIGADA.
import { existsSync } from "node:fs";
import path from "node:path";
import { HOST, lerConfig, lerConfigAuth, REDIRECT_CLAUDE } from "../mcp-remoto/config.ts";
import { Armazem } from "../mcp-remoto/oauth/armazem.ts";
import { gerarCliente } from "../mcp-remoto/oauth/cliente.ts";
import type { Identidade } from "../mcp-remoto/oauth/identidade.ts";
import { ProvedorOAuth } from "../mcp-remoto/oauth/provedor.ts";

const banco = process.env.TAREFAS_REMOTO_DB ? path.resolve(process.env.TAREFAS_REMOTO_DB) : "";
if (!banco || !existsSync(banco)) {
  console.error("servidor de teste: TAREFAS_REMOTO_DB ausente ou inexistente");
  process.exit(1);
}
const token = process.env.TESTE_TOKEN;
if (!token) {
  console.error("servidor de teste: falta TESTE_TOKEN");
  process.exit(1);
}

const config = lerConfig();
const auth = lerConfigAuth(process.env, config.porta);
if (!config.hostsPermitidos.includes(auth.hostPublico)) config.hostsPermitidos.push(auth.hostPublico);

const armazem = new Armazem(auth.caminhoOauthDb);
const { clientId } = gerarCliente(armazem);
armazem.inserirAcessoConhecido(token, clientId);

const identidadeFalsa: Identidade = {
  urlDeLogin: () => "https://google.invalid/",
  confirmar: async () => {
    throw new Error("identidade falsa: não deve ser chamada neste teste");
  },
};
const provedor = new ProvedorOAuth({
  armazem,
  identidade: identidadeFalsa,
  urlRecurso: auth.urlRecurso,
  redirectUris: [REDIRECT_CLAUDE],
  emailPermitido: auth.emailPermitido,
});

process.env.DATABASE_URL = `file:${banco}`;
const { criarDados } = await import("../mcp-remoto/dados.ts");
const { criarApp } = await import("../mcp-remoto/servidor.ts");
const app = criarApp(criarDados(), config, provedor, { urlPublica: auth.urlPublica, urlRecurso: auth.urlRecurso });
app.listen(config.porta, HOST, () => {
  console.log(`ouvindo em http://${HOST}:${config.porta}/mcp (servidor de teste)`);
});
process.on("SIGTERM", () => process.exit(0));
