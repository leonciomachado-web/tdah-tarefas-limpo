import { existsSync, unlinkSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";

let falhas = 0;
let passes = 0;

export function ok(cond: boolean, msg: string): void {
  if (cond) {
    passes++;
    console.log(`  ✓ ${msg}`);
  } else {
    falhas++;
    console.error(`  ✗ ${msg}`);
  }
}

export function report(): never {
  console.log(`\n${passes} passaram, ${falhas} falharam\n`);
  process.exit(falhas === 0 ? 0 : 1);
}

// Deletes any leftover test db file, points DATABASE_URL at it, and pushes
// the current Prisma schema to it. Call this before importing any module
// that constructs a PrismaClient (lib/prisma.ts reads DATABASE_URL at
// import time), so import it dynamically with `await import(...)` AFTER
// calling resetTestDb, not with a static top-level import.
export function resetTestDb(dbPath: string): void {
  if (existsSync(dbPath)) unlinkSync(dbPath);
  // Prisma resolves a relative sqlite `file:` URL relative to the directory
  // that holds schema.prisma (prisma/), not the process cwd — so a bare
  // "file:./prisma/foo.db" here would land at prisma/prisma/foo.db instead
  // of the path this function just checked/deleted above (cwd-relative).
  // Absolute-ize it so both operations agree on the same file.
  process.env.DATABASE_URL = `file:${path.resolve(dbPath)}`;
  // On Windows, Node ≥18.20/≥20.12 refuses to spawn .cmd files without
  // shell: true (EINVAL, CVE-2024-27980 mitigation). Rather than pass
  // shell: true (which triggers its own DEP0190 warning when combined with
  // an args array), invoke cmd.exe directly with /c — cmd.exe is a real
  // executable, not a shell-wrapped one, so no warning and no escaping risk.
  const [cmd, cmdArgs] =
    process.platform === "win32"
      ? ["cmd.exe", ["/c", "npx", "prisma", "db", "push", "--skip-generate"]]
      : ["npx", ["prisma", "db", "push", "--skip-generate"]];
  execFileSync(cmd, cmdArgs, {
    stdio: "inherit",
    env: process.env,
  });
}
