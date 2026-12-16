import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.setup-test.db");

const { prisma, initPrisma } = await import("../lib/prisma.ts");

await initPrisma();

const journalMode: { journal_mode: string }[] = await prisma.$queryRawUnsafe("PRAGMA journal_mode;");
ok(journalMode[0]?.journal_mode?.toLowerCase() === "wal", "journal_mode está WAL depois de initPrisma()");

const created = await prisma.task.create({
  data: { title: "smoke test", workspace: "pessoal", status: "todo" },
});
ok(!!created.id, "cria uma task direto via Prisma Client");

const found = await prisma.task.findUnique({ where: { id: created.id } });
ok(found?.title === "smoke test", "lê de volta a task criada");

await prisma.$disconnect();

report();
