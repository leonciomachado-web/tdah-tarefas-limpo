import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.worklog-sem-raiz-test.db");

// Deliberately a separate script from test-worklog.ts: TAREFAS_WORKSPACE_ROOT
// stays UNTOUCHED here (never set) — that's the state of a fresh clone of
// the repo, with no root configuration done yet. resolveWorkspaceFromCwd
// needs to degrade to "always null", never throw or infer wrongly.
delete process.env.TAREFAS_WORKSPACE_ROOT;

const { resolveWorkspaceFromCwd, logWork } = await import("../lib/worklog.ts");

ok(resolveWorkspaceFromCwd("C:\\qualquer\\coisa\\musica\\app") === null, "sem TAREFAS_WORKSPACE_ROOT, resolveWorkspaceFromCwd é sempre null");
ok(resolveWorkspaceFromCwd("/home/alguem/produtos/tarefas") === null, "mesmo um cwd que 'parece' um workspace não é inferido sem raiz configurada");

const registrado = await logWork({ sessionId: "s1", promptId: "p1", cwd: "C:\\qualquer\\coisa\\musica\\app", summary: "trabalho sem raiz configurada" });
ok(registrado !== null && registrado.workspace === null, "auto-log continua gravando normalmente, só sem workspace (não é uma falha)");

report();
