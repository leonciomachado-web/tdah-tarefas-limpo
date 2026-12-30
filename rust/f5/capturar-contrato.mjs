// Captura o contrato do MCP local em TS (initialize e tools/list), para o porte da F5 servir igual.
// Uso: node rust/f5/capturar-contrato.mjs [pasta do checkout com node_modules]
// Não toca em banco nenhum: aponta DATABASE_URL para um arquivo temporário e não chama tool.
import { spawn } from "node:child_process";
import { writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const aqui = dirname(fileURLToPath(import.meta.url));
const raiz = resolve(process.argv[2] ?? join(aqui, "..", ".."));
const p = spawn(process.execPath, [join(raiz, "node_modules", "tsx", "dist", "cli.mjs"), "mcp-server/index.ts"], {
  cwd: raiz,
  // Os marcadores ficam no arquivo; o `tarefas-mcp` os preenche na partida.
  env: {
    ...process.env,
    DATABASE_URL: `file:${join(tmpdir(), "contrato-mcp-sem-uso.db")}`,
    TAREFAS_NOME_USUARIO: "{{NOME}}",
    TAREFAS_CONTRATO_AREAS: "{{AREAS}}",
    TAREFAS_CONTRATO_PASTAS: "{{PASTAS}}",
  },
  stdio: ["pipe", "pipe", "inherit"],
});
const prazo = setTimeout(() => { p.kill(); console.error("sem resposta em 30 s"); process.exit(1); }, 30_000);
const enviar = (m) => p.stdin.write(JSON.stringify({ jsonrpc: "2.0", ...m }) + "\n");
const contrato = {};
let resto = "";
p.stdout.setEncoding("utf8");
p.stdout.on("data", (d) => {
  const linhas = (resto + d).split("\n");
  resto = linhas.pop();
  for (const l of linhas.filter(Boolean)) {
    const m = JSON.parse(l);
    if (m.id === 1) {
      contrato.initialize = m.result;
      enviar({ method: "notifications/initialized" });
      enviar({ id: 2, method: "tools/list" });
    }
    if (m.id === 2) {
      contrato.tools = m.result.tools;
      writeFileSync(join(aqui, "contrato-mcp.json"), JSON.stringify(contrato, null, 2) + "\n");
      console.log(`${contrato.tools.length} tools; protocolo ${contrato.initialize.protocolVersion}`);
      clearTimeout(prazo);
      p.stdin.end();
      p.kill();
    }
  }
});
enviar({ id: 1, method: "initialize", params: { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "captura", version: "0" } } });
