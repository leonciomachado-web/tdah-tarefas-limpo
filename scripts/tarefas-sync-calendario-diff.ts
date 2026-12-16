// Run by the scheduled task "Claude-Rotina-SincronizarCalendarioTarefas" (_sistema/rotinas/).
// Not part of the app itself; it is an operational script that only a Claude agent (with the
// Google Calendar connector) can actually use, since the sync itself happens outside this process.
// The pure part (which tasks changed since the last sync) is tested in
// scripts/test-assinatura-calendario.ts.
//
// Usage: npx tsx scripts/tarefas-sync-calendario-diff.ts
// Output: JSON on stdout with { paraCriar, paraAtualizar, paraApagar }.
//   paraAtualizar only has the tasks whose title, workspace or deadline changed since
//   tarefas-sync-calendario-marcar.ts last recorded them (state file, see
//   lib/assinaturaCalendario.ts).
import { prisma, initPrisma } from "../lib/prisma.ts";
import { caminhoEstadoPadrao, carregarEstado, tarefasAlteradas } from "../lib/assinaturaCalendario.ts";

await initPrisma();

const paraCriar = await prisma.task.findMany({
  where: { deadline: { not: null }, status: { not: "done" }, googleEventId: null },
  select: { id: true, title: true, workspace: true, deadline: true, deadlineTime: true },
});

const comEvento = await prisma.task.findMany({
  where: { deadline: { not: null }, status: { not: "done" }, googleEventId: { not: null } },
  select: { id: true, title: true, workspace: true, deadline: true, deadlineTime: true, googleEventId: true },
});
const paraAtualizar = tarefasAlteradas(comEvento, carregarEstado(caminhoEstadoPadrao()));

const paraApagar = await prisma.task.findMany({
  where: {
    googleEventId: { not: null },
    OR: [{ status: "done" }, { deadline: null }],
  },
  select: { id: true, title: true, googleEventId: true },
});

console.log(JSON.stringify({ paraCriar, paraAtualizar, paraApagar }, null, 2));

await prisma.$disconnect();
