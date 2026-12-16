import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.auditoria-test.db");

const { createTask, updateTask, completeTask, listEventos, searchTasks } = await import("../lib/tasks.ts");

// --- registrarEvento via createTask ---
const t1 = await createTask({ title: "revisar relatorio", workspace: "financas" });
const eventosCriacao = await listEventos(t1.id);
ok(eventosCriacao.length === 1, "createTask grava exatamente 1 evento");
ok(eventosCriacao[0].campo === "criada", "evento de criação tem campo 'criada'");
ok(eventosCriacao[0].valorNovo === "revisar relatorio", "evento de criação grava o título");
ok(eventosCriacao[0].origem === "ui", "origem default é 'ui'");

const t2 = await createTask({ title: "via mcp", workspace: "produtos" }, "mcp");
const eventosT2 = await listEventos(t2.id);
ok(eventosT2[0].origem === "mcp", "origem passada explicitamente é gravada");

// --- updateTask: 1 event per field actually changed ---
await updateTask(t1.id, { title: "revisar relatorio urgente", priority: "alta" });
const eventosApos1 = await listEventos(t1.id);
ok(eventosApos1.length === 3, "updateTask com 2 campos alterados grava 2 eventos a mais (total 3)");
const camposGravados = eventosApos1.map((e) => e.campo).sort();
ok(
  JSON.stringify(camposGravados) === JSON.stringify(["criada", "priority", "title"]),
  "eventos gravados são exatamente os campos alterados",
);

// --- updateTask: a value equal to the current one generates no event (no noise) ---
await updateTask(t1.id, { title: "revisar relatorio urgente" }); // same value again
const eventosApos2 = await listEventos(t1.id);
ok(eventosApos2.length === 3, "reenviar o mesmo valor não grava evento novo (registrarEvento filtra sem-mudança)");

// --- updateTask: clearing a field (null) is also an event ---
await updateTask(t1.id, { priority: null });
const eventosApos3 = await listEventos(t1.id);
ok(eventosApos3.length === 4, "limpar um campo (setar null) grava evento");
const eventoLimpeza = eventosApos3.find((e) => e.campo === "priority" && e.valorNovo === null);
ok(!!eventoLimpeza && eventoLimpeza.valorAntigo === "alta", "evento de limpeza registra o valor antigo corretamente");

// --- completeTask records a status event ---
await completeTask(t2.id);
const eventosT2Final = await listEventos(t2.id);
const eventoStatus = eventosT2Final.find((e) => e.campo === "status");
ok(!!eventoStatus && eventoStatus.valorAntigo === "todo" && eventoStatus.valorNovo === "done", "completeTask grava status todo→done");

// --- ordering: most recent first ---
ok(
  new Date(eventosApos3[0].createdAt).getTime() >= new Date(eventosApos3[eventosApos3.length - 1].createdAt).getTime(),
  "listEventos devolve mais recente primeiro",
);

// --- searchTasks ---
const t3 = await createTask({
  title: "Configurar backup do calendário",
  workspace: "produtos",
  description: "sincronização com Google Calendar pendente",
});
const semAcento = await searchTasks("calendario");
ok(
  semAcento.some((t) => t.id === t3.id),
  "busca sem acento acha título com acento (calendario → calendário)",
);
const porDescricao = await searchTasks("sincronizacao");
ok(
  porDescricao.some((t) => t.id === t3.id),
  "busca acha por palavra na descrição, não só no título",
);
const maiuscula = await searchTasks("CALENDARIO");
ok(
  maiuscula.some((t) => t.id === t3.id),
  "busca ignora maiúscula/minúscula",
);
const vazia = await searchTasks("   ");
ok(vazia.length === 0, "busca com query vazia/só espaço devolve lista vazia, não todas as tarefas");
const semResultado = await searchTasks("xyzabc-nao-existe");
ok(semResultado.length === 0, "busca sem match devolve lista vazia");
// t1 has no description (null); searchTasks can't break filtering on that
const semDescricao = await searchTasks("revisar relatorio");
ok(
  semDescricao.some((t) => t.id === t1.id),
  "busca funciona em tarefa com description null (não lança, filtra certo)",
);

report();
