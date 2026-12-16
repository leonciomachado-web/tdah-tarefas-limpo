import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.worklog-test.db");

// Fake root, set BEFORE lib/worklog.ts is imported (it reads
// TAREFAS_WORKSPACE_ROOT once, at lib/config.ts's import time) — the test
// can't depend on the real root of any specific machine.
process.env.TAREFAS_WORKSPACE_ROOT = "C:\\fake-workspaces\\";

const { resolveWorkspaceFromCwd, logWork, listWorkLogsBySession } = await import("../lib/worklog.ts");

ok(resolveWorkspaceFromCwd("C:\\fake-workspaces\\musica\\app") === "musica", "cwd dentro de musica resolve pra musica");
ok(resolveWorkspaceFromCwd("C:\\fake-workspaces\\produtos\\tarefas") === "produtos", "cwd dentro de produtos resolve pra produtos");
ok(resolveWorkspaceFromCwd("C:\\Users\\alguem\\Desktop") === null, "cwd fora de qualquer workspace conhecido é null, nunca 'pessoal' por chute");

const criado = await logWork({ sessionId: "s1", promptId: "p1", cwd: "C:\\fake-workspaces\\musica\\app", summary: "corrigi o bug X" });
ok(criado !== null && criado.workspace === "musica", "logWork grava e resolve workspace");

const duplicado = await logWork({ sessionId: "s1", promptId: "p1", cwd: "C:\\fake-workspaces\\musica\\app", summary: "outra coisa" });
ok(duplicado === null, "logWork com promptId repetido é no-op (idempotência)");

const semStop = await logWork({ sessionId: "s1", promptId: "p2", cwd: "C:\\fake-workspaces\\musica\\app", summary: "x", stopHookActive: true });
ok(semStop === null, "logWork com stopHookActive=true não grava (evita loop do hook)");

const porSessao = await listWorkLogsBySession();
ok(porSessao.length === 1 && porSessao[0].sessionId === "s1", "listWorkLogsBySession agrupa por sessão");
ok(porSessao[0].turnos.length === 1, "só o turno idempotente/válido entra (duplicado e stopHookActive não contam)");

// Tests validating the boundary-check (fix for the musicanew~musica collision bug)
ok(resolveWorkspaceFromCwd("C:\\fake-workspaces\\musicanew\\file.txt") === null, "…\\musicanew\\ não colide com musica (boundary check)");
ok(resolveWorkspaceFromCwd("C:\\fake-workspaces\\comercial2\\x") === null, "…\\comercial2\\ não colide com comercial (boundary check)");
ok(resolveWorkspaceFromCwd("C:\\fake-workspaces\\musica\\app") === "musica", "…\\musica\\ resolve corretamente após fix");
ok(resolveWorkspaceFromCwd("C:/fake-workspaces/musica/app") === "musica", "forward-slash paths (C:/fake-workspaces/musica/) resolvem para musica");

report();
