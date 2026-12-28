import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-agenda-recorrencia-test.db");

const { NextRequest } = await import("next/server");
const { POST, GET } = await import("../app/api/tasks/route.ts");
const { PATCH } = await import("../app/api/tasks/[id]/route.ts");

async function criar(body: object) {
  const res = await POST(new NextRequest("http://localhost/api/tasks", { method: "POST", body: JSON.stringify(body) }));
  return (await res.json()).task;
}

const recorrente = await criar({
  title: "regar planta",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-08-01",
});

const res1 = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-01&to=2026-08-03"));
const body1 = await res1.json();
const dia1 = body1.dias.find((d: any) => d.data === "2026-08-01");
ok(
  dia1.tarefas.some((t: any) => t.id === recorrente.id && t.recorrente === true),
  "tarefa recorrente devida hoje aparece na lista do dia, marcada recorrente:true"
);

// Complete today's occurrence via PATCH with { ocorrencia }.
const patchRes = await PATCH(
  new NextRequest(`http://localhost/api/tasks/${recorrente.id}`, {
    method: "PATCH",
    body: JSON.stringify({ ocorrencia: { date: "2026-08-01", completed: true } }),
  }),
  { params: Promise.resolve({ id: recorrente.id }) }
);
ok(patchRes.status === 200, "PATCH com ocorrencia retorna 200");

const res2 = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-01&to=2026-08-03"));
const body2 = await res2.json();
const dia1Depois = body2.dias.find((d: any) => d.data === "2026-08-01");
ok(
  !dia1Depois.tarefas.some((t: any) => t.id === recorrente.id),
  "depois de concluída, a ocorrência de hoje some da lista do dia (mas a Task continua ativa pros próximos dias)"
);

const dia2 = body2.dias.find((d: any) => d.data === "2026-08-02");
ok(
  dia2.tarefas.some((t: any) => t.id === recorrente.id),
  "no dia seguinte, a mesma tarefa recorrente aparece de novo (ocorrência é por dia, não global)"
);

// Reviewer finding (Task 12): the design (§3.1/§7.1) says a recurring task
// should always have plannedFor null, but nothing in the code enforces that
// invariant. If for some reason (future bug, an MCP tool without
// validation, manually imported data) a task ends up with BOTH frequency
// set AND plannedFor equal to today, it can't show up twice in the day's
// list (once via tarefasDoDia, once via ocorrenciasDoDia).
// Written straight through Prisma: the app now refuses this combination, and
// this check is about rows that already broke the invariant.
const { prisma: prismaDireto } = await import("../lib/prisma.ts");
const recorrenteComPlannedFor = await prismaDireto.task.create({
  data: {
    title: "regar planta duplicada",
    workspace: "pessoal",
    frequency: "daily",
    everyX: 1,
    startDate: "2026-08-05",
    plannedFor: "2026-08-05",
  },
});

const res3 = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-05&to=2026-08-05"));
const body3 = await res3.json();
const dia5 = body3.dias.find((d: any) => d.data === "2026-08-05");
const ocorrenciasDaTarefa = dia5.tarefas.filter((t: any) => t.id === recorrenteComPlannedFor.id);
ok(
  ocorrenciasDaTarefa.length === 1,
  "tarefa recorrente com plannedFor também igual ao dia devido aparece EXATAMENTE uma vez na lista do dia (dedup do merge)"
);

// Task 15: an external event (inbound ICS, cached; Task 13) counts toward
// the day's capacity in the agenda.
const { setIcsUrl } = await import("../lib/icsCache.ts");
// No real network available in the test: write the cache already filled in
// directly, simulating that a recent refetch already happened (same "TTL
// still valid" pattern; getEventosExternos won't try to fetch again).
const { prisma } = await import("../lib/prisma.ts");
await setIcsUrl("https://example.com/cal.ics");
await prisma.icsCacheExterno.update({
  where: { id: 1 },
  data: {
    fetchedAt: new Date(),
    eventosJson: JSON.stringify([{ inicio: "2026-08-01T14:00", fim: "2026-08-01T15:00", titulo: "Reunião externa" }]),
  },
});

const res4 = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-01&to=2026-08-01"));
const body4 = await res4.json();
const diaExterno = body4.dias.find((d: any) => d.data === "2026-08-01");
ok(
  diaExterno.tarefas.some((t: any) => t.title === "Reunião externa" && t.plannedTime === "14:00"),
  "evento externo cacheado aparece na lista do dia, com plannedTime extraído do início"
);
ok(diaExterno.capacidadeMin < 480, "evento externo com hora deduz da capacidade do dia (mesma regra de compromisso com hora)");

// Reviewer finding (Task 15): a failure in the external ICS (network down,
// host not responding, non-ok HTTP response) can't take down the whole
// view=agenda route with a 400; the day's normal tasks must keep showing
// up. Forces the cache TTL to expire (fetchedAt way in the past) and stubs
// globalThis.fetch to reject, simulating a real network failure in
// refetchIcsCache (same stub pattern used in scripts/test-ntfy.ts).
await criar({
  title: "tarefa normal do dia com ICS quebrado",
  workspace: "pessoal",
  plannedFor: "2026-08-10",
});
await prisma.icsCacheExterno.update({
  where: { id: 1 },
  data: { fetchedAt: new Date(0), eventosJson: "[]" }, // TTL well expired; forces a refetch
});
const fetchOriginal = globalThis.fetch;
globalThis.fetch = (async () => {
  throw new Error("network down (simulado)");
}) as unknown as typeof fetch;

const res5 = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-10&to=2026-08-10"));
globalThis.fetch = fetchOriginal;

ok(res5.status === 200, "ICS externo falhando (rede fora do ar) não derruba a rota inteira — segue 200");
const body5 = await res5.json();
const dia10 = body5.dias.find((d: any) => d.data === "2026-08-10");
ok(
  dia10?.tarefas.some((t: any) => t.title === "tarefa normal do dia com ICS quebrado"),
  "com ICS externo falhando, tarefas normais do dia continuam aparecendo na agenda"
);

// Reviewer finding (F2 branch's final review): a FULL-DAY external event
// (holiday, birthday; ~1440min/24h duration in the ICS) can't be treated
// as a "time commitment" in capacidadeMin, or the day's capacity goes
// negative and the day always renders red/100% load even with no real
// commitment.
await criar({
  title: "dia sem nenhum compromisso (baseline)",
  workspace: "pessoal",
  plannedFor: "2026-08-20",
});
const resBaseline = await GET(
  new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-20&to=2026-08-20")
);
const capacidadeBaseline = (await resBaseline.json()).dias.find((d: any) => d.data === "2026-08-20").capacidadeMin;
ok(capacidadeBaseline > 0, "sanity check: dia sem eventos externos tem capacidadeMin positiva (jornada normal)");

await prisma.icsCacheExterno.update({
  where: { id: 1 },
  data: {
    fetchedAt: new Date(),
    eventosJson: JSON.stringify([
      { inicio: "2026-08-21T00:00", fim: "2026-08-22T00:00", titulo: "Feriado (dia inteiro)" },
    ]),
  },
});
const resDiaInteiro = await GET(
  new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-21&to=2026-08-21")
);
const bodyDiaInteiro = await resDiaInteiro.json();
const diaComFeriado = bodyDiaInteiro.dias.find((d: any) => d.data === "2026-08-21");
ok(
  diaComFeriado.tarefas.some((t: any) => t.title === "Feriado (dia inteiro)"),
  "evento de dia inteiro aparece na lista do dia como card informativo"
);
ok(
  diaComFeriado.tarefas.find((t: any) => t.title === "Feriado (dia inteiro)").plannedTime === null,
  "evento de dia inteiro não tem plannedTime — não conta como compromisso com hora"
);
ok(
  diaComFeriado.capacidadeMin === capacidadeBaseline,
  "capacidadeMin do dia com evento de dia inteiro é igual à jornada normal (sem esse evento) — não fica negativa/zerada"
);

// Finding from the ad-hoc task "wire UI to occurrence PATCH": a recurring
// task with no deadline (the common case) fell into bucketOf() ===
// "sem_data" and showed up permanently in the "No date" lane even on days
// it isn't due; via GET view=agenda, lanes is computed over ALL tasks,
// without excluding by frequency. Fixed in app/api/tasks/route.ts
// (`naoRecorrente`).
const recorrenteSemDeadline = await criar({
  title: "regar planta (sem deadline)",
  workspace: "pessoal",
  frequency: "daily",
  everyX: 1,
  startDate: "2026-09-01",
});
const resLane = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-08-01&to=2026-08-01"));
const bodyLane = await resLane.json();
ok(
  !bodyLane.lanes.semData.some((t: any) => t.id === recorrenteSemDeadline.id),
  "tarefa recorrente sem deadline NÃO aparece na lane 'Sem data' (presença só via shouldDo() no dia devido)"
);
ok(
  !bodyLane.lanes.atrasado.some((t: any) => t.id === recorrenteSemDeadline.id) &&
    !bodyLane.lanes.estaSemana.some((t: any) => t.id === recorrenteSemDeadline.id) &&
    !bodyLane.lanes.aguardando.some((t: any) => t.id === recorrenteSemDeadline.id),
  "tarefa recorrente também não aparece em nenhuma das outras 3 lanes"
);

// Audit 2026-12-04, debt 2: a recurring task can't get plannedFor.
const mudar = (id: string, body: object) =>
  PATCH(new NextRequest(`http://localhost/api/tasks/${id}`, { method: "PATCH", body: JSON.stringify(body) }), {
    params: Promise.resolve({ id }),
  });
const lerTarefa = (id: string) => prisma.task.findUniqueOrThrow({ where: { id } });

const postRuim = await POST(
  new NextRequest("http://localhost/api/tasks", {
    method: "POST",
    body: JSON.stringify({ title: "rec com data", workspace: "pessoal", frequency: "daily", plannedFor: "2026-10-01" }),
  })
);
ok(postRuim.status === 400, "POST de recorrente com plannedFor é recusado (400)");
ok((await prisma.task.count({ where: { title: "rec com data" } })) === 0, "POST recusado não grava a tarefa");

const patchRuim = await mudar(recorrenteSemDeadline.id, { plannedFor: "2026-10-01" });
ok(patchRuim.status === 400, "PATCH com plannedFor em recorrente é recusado (400)");
ok((await lerTarefa(recorrenteSemDeadline.id)).plannedFor === null, "PATCH recusado não grava plannedFor");

const comData = await criar({ title: "avulsa com data", workspace: "pessoal", plannedFor: "2026-10-02" });
ok((await mudar(comData.id, { frequency: "daily" })).status === 400, "virar recorrente mantendo plannedFor é recusado");
ok(
  (await mudar(comData.id, { frequency: "daily", startDate: "2026-10-02", plannedFor: null })).status === 200,
  "virar recorrente limpando plannedFor no mesmo PATCH é aceito"
);

// A legacy row that already breaks the rule stays editable and can be fixed.
ok((await mudar(recorrenteComPlannedFor.id, { title: "legada renomeada" })).status === 200, "linha antiga continua editável em outros campos");
ok((await mudar(recorrenteComPlannedFor.id, { plannedFor: null })).status === 200, "linha antiga pode ter plannedFor limpo");

const { createSuggestion } = await import("../lib/suggestions.ts");
let erroSugestao = "";
try {
  await createSuggestion({ taskId: recorrenteSemDeadline.id, kind: "plannedFor", value: "2026-10-01", rationale: "teste" });
} catch (err) {
  erroSugestao = (err as Error).message;
}
ok(erroSugestao.includes("recorrente"), "sugestão de plannedFor para recorrente é recusada na criação");

// Audit 2026-12-04, debt 3: occurrences of the whole window come in ONE query,
// not one per (recurring task, day).
let buscasUnitarias = 0;
let buscasEmLote = 0;
prisma.$use(async (params, next) => {
  if (params.model === "TaskOcorrencia" && params.action === "findUnique") buscasUnitarias++;
  if (params.model === "TaskOcorrencia" && params.action === "findMany") buscasEmLote++;
  return next(params);
});
await mudar(recorrente.id, { ocorrencia: { date: "2026-09-03", completed: true } });
buscasUnitarias = 0;
buscasEmLote = 0;
const resSemana = await GET(new NextRequest("http://localhost/api/tasks?view=agenda&from=2026-09-01&to=2026-09-07"));
const semana = (await resSemana.json()).dias;
ok(buscasUnitarias === 0 && buscasEmLote === 1, `agenda de 7 dias faz 1 consulta de ocorrências (unitárias=${buscasUnitarias}, em lote=${buscasEmLote})`);
ok(
  semana.every((d: any) => d.tarefas.some((t: any) => t.id === recorrente.id) === (d.data !== "2026-09-03")),
  "com a consulta em lote, só o dia concluído esconde a ocorrência"
);

report();
