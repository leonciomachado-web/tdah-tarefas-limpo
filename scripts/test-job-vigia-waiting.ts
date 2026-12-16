import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.job-vigia-waiting-test.db");

const { runJobVigiaWaiting, classificarWaiting } = await import("../lib/jobVigiaWaiting.ts");
const { prisma, initPrisma } = await import("../lib/prisma.ts");
await initPrisma();

const base = { workspace: "financas", title: "t" };
const fetchOriginal = globalThis.fetch;
process.env.NTFY_URL = "https://ntfy.example.com";
let chamadas = 0;
globalThis.fetch = (async () => {
  chamadas++;
  return { ok: true, status: 200 } as Response;
}) as typeof fetch;

// Unidade: classificação.
const hoje = "2026-10-11";
ok(classificarWaiting({ id: "a", ...base, plannedFor: null, deadline: null }, hoje)?.novoPlannedFor === "2026-10-12", "sem data -> amanhã");
ok(classificarWaiting({ id: "b", ...base, plannedFor: "2026-10-10", deadline: null }, hoje)?.novoPlannedFor === hoje, "plannedFor vencido -> hoje");
ok(classificarWaiting({ id: "c", ...base, plannedFor: null, deadline: "2026-10-05" }, hoje)?.motivo === "vencida", "só deadline vencido -> vencida");
ok(classificarWaiting({ id: "d", ...base, plannedFor: "2026-10-14", deadline: "2026-10-05" }, hoje) === null, "plannedFor futuro vale, mesmo com deadline velho");
ok(classificarWaiting({ id: "e", ...base, plannedFor: hoje, deadline: null }, hoje) === null, "plannedFor hoje está em dia");

// Integração: tudo em dia -> sem ntfy.
await prisma.task.create({ data: { ...base, status: "waiting", plannedFor: "2026-10-20" } });
const r1 = await runJobVigiaWaiting(new Date("2026-10-11T10:00:00-03:00"));
ok(r1.status === "ok" && chamadas === 0, "tudo em dia: não manda ntfy");

// Integração: limbo -> reagenda e avisa, sem tocar em status nem deadline.
const semData = await prisma.task.create({ data: { ...base, status: "waiting" } });
const vencida = await prisma.task.create({ data: { ...base, status: "waiting", plannedFor: "2026-10-01", deadline: "2026-10-05" } });
const todoSemData = await prisma.task.create({ data: { ...base, status: "todo" } });
const r2 = await runJobVigiaWaiting(new Date("2026-10-12T10:00:00-03:00"));
ok(r2.status === "reagendadas" && r2.reagendadas === 2 && chamadas === 1, "2 reagendadas e 1 ntfy");
const a = await prisma.task.findUniqueOrThrow({ where: { id: semData.id } });
const b = await prisma.task.findUniqueOrThrow({ where: { id: vencida.id } });
const c = await prisma.task.findUniqueOrThrow({ where: { id: todoSemData.id } });
ok(a.plannedFor === "2026-10-13" && a.status === "waiting", "sem data vai para amanhã e continua waiting");
ok(b.plannedFor === "2026-10-12" && b.deadline === "2026-10-05" && b.status === "waiting", "vencida vai para hoje; deadline intacto");
ok(c.plannedFor === null, "tarefa todo não é tocada");

// Idempotência: segunda rodada no mesmo dia não reagenda nem avisa de novo.
const r3 = await runJobVigiaWaiting(new Date("2026-10-12T18:00:00-03:00"));
ok(r3.status === "ok" && chamadas === 1, "rodar de novo no mesmo dia é silencioso");

globalThis.fetch = fetchOriginal;
report();
