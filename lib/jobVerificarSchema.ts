import { execFile } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { logicalDateForJob, startJobRun, finishJobRun, comRetry } from "./jobrun.ts";
import { enviarNtfy } from "./ntfy.ts";

/**
 * Checagem periódica e proativa de schema drift entre o banco real
 * (`tarefas.db`) e `prisma/schema.prisma` — independente de qualquer
 * consumidor (integração, sessão interativa, etc.) tropeçar nela primeiro.
 *
 * Existe por causa do incidente de 2026-09-18/20 (ver
 * `_historico/incidente-banco-sem-goal-2026-09-20.md`): um `prisma db push`
 * de outro checkout derrubou a coluna `Task.goalId` e a tabela `Goal` do
 * banco de produção. `_prisma_migrations` continuava dizendo que a migration
 * estava aplicada (drift real, não só "migration pendente"), então
 * `prisma migrate deploy` sozinho não teria detectado nem corrigido nada —
 * só `prisma migrate status` compara a estrutura real contra o schema.
 * A integração TEM alerta próprio (`outro módulo`, `montarAvisoTarefas`) e
 * ele funcionou como desenhado nos dois envios de 18/09 (confirmado nos
 * logs) — mas só chega 1x por e-mail, e o achado ficou 2 dias sem tarefa
 * até alguém abrir o e-mail e agir. Esta checagem roda de hora em hora
 * (Scheduled Task `Claude-Rotina-TarefasVerificarSchema`) e manda um ntfy
 * assim que o drift aparece, não só na próxima rodada da integração.
 *
 * Propositalmente NÃO tenta auto-corrigir: a causa raiz do incidente de
 * 09-18 ficou "not established" mesmo depois de investigação a fundo, e
 * rodar `prisma migrate deploy`/`db push` sozinho contra um drift
 * desconhecido é exatamente o tipo de ação artificial-intelligence-touches-prod
 * que já causou o incidente. Só alerta; humano decide o reparo.
 */

const PROJECT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

export interface StatusSchema {
  emDia: boolean;
  saida: string;
}

// Mesmo padrão Windows-safe de scripts/test-helpers.ts (cmd.exe /c, não
// shell:true) pra rodar `npx prisma ...` sem o EINVAL do Node
// ≥18.20/≥20.12 com .cmd (CVE-2024-27980) nem o aviso DEP0190 de
// shell:true combinado com array de args.
export function statusSchemaReal(): Promise<StatusSchema> {
  return new Promise((resolve) => {
    const [cmd, args] =
      process.platform === "win32"
        ? ["cmd.exe", ["/c", "npx", "prisma", "migrate", "status"]]
        : ["npx", ["prisma", "migrate", "status"]];
    execFile(cmd, args, { cwd: PROJECT_ROOT, env: process.env, timeout: 20000 }, (erro, stdout, stderr) => {
      const saida = (stdout || stderr || String(erro ?? "")).trim();
      resolve({ emDia: saida.includes("Database schema is up to date"), saida });
    });
  });
}

export async function runJobVerificarSchema(
  now: Date,
  verificar: () => Promise<StatusSchema> = statusSchemaReal,
): Promise<{ status: "ok" | "alerta_enviado" | "alerta_falhou" }> {
  const hoje = logicalDateForJob("verificar-schema", now);
  const { id } = await comRetry(() => startJobRun("verificar-schema", hoje));

  const { emDia, saida } = await verificar();
  if (emDia) {
    await comRetry(() => finishJobRun(id, "ok", "prisma migrate status: schema em dia"));
    return { status: "ok" };
  }

  const mensagemAlerta =
    `Schema do banco do Tarefas fora de sincronia com prisma/schema.prisma — mesma classe do ` +
    `incidente de 2026-09-20 (_historico\\incidente-banco-sem-goal-2026-09-20.md). Tarefas criadas ` +
    `via MCP (outra integração etc.) podem estar falhando silenciosamente. Rodar "prisma migrate ` +
    `status" e "prisma migrate diff" antes de qualquer reparo, não assumir que é só migration ` +
    `pendente. Saída do prisma migrate status:\n${saida}`;

  let ntfyOk = true;
  let erroNtfy: string | undefined;
  try {
    await comRetry(() =>
      enviarNtfy({ titulo: "Tarefas — schema do banco fora de sincronia", mensagem: mensagemAlerta, prioridade: 5 }),
    );
  } catch (err) {
    ntfyOk = false;
    erroNtfy = err instanceof Error ? err.message : String(err);
  }

  if (ntfyOk) {
    await comRetry(() => finishJobRun(id, "error", mensagemAlerta));
    return { status: "alerta_enviado" };
  }

  await comRetry(() => finishJobRun(id, "error", `${mensagemAlerta}\nReenvio por ntfy também falhou: ${erroNtfy}`));
  return { status: "alerta_falhou" };
}
