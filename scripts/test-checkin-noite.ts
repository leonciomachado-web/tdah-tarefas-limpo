import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.checkin-noite-test.db");

const { createTask, updateTask } = await import("../lib/tasks.ts");
const { pendenciasDoDia, montarMensagemCheckinNoiteEnvio, horaLocalHHMM } = await import("../lib/checkinNoite.ts");

const hoje = "2026-08-26";
const ontem = "2026-08-25";

// --- pendenciasDoDia ---

await createTask({ title: "prevista hoje, pendente", workspace: "pessoal", plannedFor: hoje });
const previstaFeita = await createTask({ title: "prevista hoje, feita", workspace: "pessoal", plannedFor: hoje });
await updateTask(previstaFeita.id, { status: "done" });
await createTask({ title: "prevista amanhã", workspace: "pessoal", plannedFor: "2026-08-27" });
await createTask({ title: "prevista ontem, atrasada", workspace: "pessoal", plannedFor: ontem });

const resultado = await pendenciasDoDia(hoje);
ok(resultado.previstas.length === 2, "pendenciasDoDia conta só as tarefas com plannedFor === hoje");
ok(resultado.pendentes.length === 1, "pendenciasDoDia só conta como pendente a que ainda não está done");
ok(resultado.pendentes[0].title === "prevista hoje, pendente", "pendenciasDoDia identifica a tarefa certa como pendente");

// --- montarMensagemCheckinNoiteEnvio ---

function tarefasFake(n: number): any[] {
  return Array.from({ length: n }, () => ({}));
}

ok(
  montarMensagemCheckinNoiteEnvio({ previstas: [], pendentes: [] }) === null,
  "sem tarefas previstas, mensagem é null"
);
ok(
  montarMensagemCheckinNoiteEnvio({ previstas: tarefasFake(2), pendentes: [] }) === null,
  "tudo feito (0 pendentes), mensagem é null (esconde quando tudo bem)"
);
ok(
  montarMensagemCheckinNoiteEnvio({ previstas: tarefasFake(3), pendentes: tarefasFake(1) }) ===
    "1 de 3 tarefas de hoje em aberto. Às 23:30 o app sugere passar para amanhã. Nada a fazer agora.",
  "mensagem mostra a contagem certa, nunca título"
);

// "waiting" tasks are hidden from the day column, so they are counted apart.
const aguardando = (n: number): any[] => Array.from({ length: n }, () => ({ status: "waiting" }));
const feitas = (n: number): any[] => Array.from({ length: n }, () => ({ status: "done" }));
const abertas = (n: number): any[] => Array.from({ length: n }, () => ({ status: "todo" }));
const misto = [...abertas(4), ...aguardando(12), ...feitas(22)];
ok(
  montarMensagemCheckinNoiteEnvio({ previstas: misto, pendentes: misto.filter((t) => t.status !== "done") }) ===
    "4 de 26 tarefas de hoje em aberto, mais 12 aguardando. Às 23:30 o app sugere passar para amanhã só as abertas. Nada a fazer agora.",
  "aguardando fica fora da contagem do dia e é citada à parte"
);
ok(
  montarMensagemCheckinNoiteEnvio({ previstas: aguardando(2), pendentes: aguardando(2) }) === null,
  "só aguardando (tela do dia sem abertas), mensagem é null"
);

// --- horaLocalHHMM ---

ok(
  horaLocalHHMM(new Date("2026-08-01T21:30:00Z")) === "18:30",
  "horaLocalHHMM converte UTC pra America/Sao_Paulo (UTC-3)"
);
ok(
  horaLocalHHMM(new Date("2026-08-01T10:05:00Z")) === "07:05",
  "horaLocalHHMM funciona pra hora/minuto de um dígito com zero à esquerda"
);

report();
