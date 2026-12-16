import { PrismaClient } from "@prisma/client";
import { fileURLToPath } from "node:url";
import path from "node:path";

const PROJECT_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DEFAULT_DB_PATH = path.join(PROJECT_ROOT, "tarefas.db");

// Resolve to one canonical absolute path by default. mcp-server/index.ts can
// be launched by Claude Code from ANY working directory (one session = one
// cwd), so a bare relative "file:./tarefas.db" would silently create/read
// the wrong file depending on which session started it. Tests override this
// by setting process.env.DATABASE_URL themselves before importing this
// module — that override is respected below.
if (!process.env.DATABASE_URL) {
  process.env.DATABASE_URL = `file:${DEFAULT_DB_PATH}`;
}

export const prisma = new PrismaClient();

let initialized = false;

export async function initPrisma(): Promise<void> {
  if (initialized) return;
  // Both PRAGMAs return the new value as a one-row result set in SQLite, so
  // $executeRawUnsafe (which rejects queries that return rows) fails with
  // "Execute returned results, which is not allowed in SQLite." Use
  // $queryRawUnsafe instead — the returned row is simply not used here.
  await prisma.$queryRawUnsafe("PRAGMA journal_mode = WAL;");
  await prisma.$queryRawUnsafe("PRAGMA busy_timeout = 5000;");
  initialized = true;
}
