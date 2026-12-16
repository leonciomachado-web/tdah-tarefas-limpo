// Companion to tarefas-sync-calendario-diff.ts. Runs after the Claude agent
// has already created/updated/deleted the real event in Google Calendar; this
// writes the result back: Task.googleEventId in the database and the signature
// of what was sent in the local state file (lib/assinaturaCalendario.ts).
//
// Usage:
//   npx tsx scripts/tarefas-sync-calendario-marcar.ts <taskId> <eventId>   # created/updated
//   npx tsx scripts/tarefas-sync-calendario-marcar.ts <taskId> --limpar   # deleted from Calendar
import { prisma, initPrisma } from "../lib/prisma.ts";
import {
  assinaturaCalendario,
  caminhoEstadoPadrao,
  carregarEstado,
  salvarEstado,
} from "../lib/assinaturaCalendario.ts";

const [taskId, valor] = process.argv.slice(2);
if (!taskId || !valor) {
  console.error("uso: tarefas-sync-calendario-marcar.ts <taskId> <eventId|--limpar>");
  process.exit(1);
}

await initPrisma();
const caminho = caminhoEstadoPadrao();
const estado = carregarEstado(caminho);

if (valor === "--limpar") {
  await prisma.task.update({ where: { id: taskId }, data: { googleEventId: null } });
  delete estado[taskId];
} else {
  const task = await prisma.task.findUniqueOrThrow({ where: { id: taskId } });
  if (task.googleEventId !== valor) {
    await prisma.task.update({ where: { id: taskId }, data: { googleEventId: valor } });
  }
  estado[taskId] = assinaturaCalendario(task);
}
salvarEstado(caminho, estado);
console.log("ok");

await prisma.$disconnect();
