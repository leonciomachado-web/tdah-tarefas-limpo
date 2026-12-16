-- AlterTable
ALTER TABLE "Settings" ADD COLUMN "metaCusto5hUsd" REAL;
ALTER TABLE "Settings" ADD COLUMN "metaCusto7dUsd" REAL;
ALTER TABLE "Settings" ADD COLUMN "metaTokens5h" INTEGER;

-- CreateTable
CREATE TABLE "SessaoClaude" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "claudeSessionId" TEXT NOT NULL,
    "taskId" TEXT,
    "tituloJanela" TEXT NOT NULL,
    "cwd" TEXT NOT NULL,
    "spawnedAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "spawnPid" INTEGER,
    "bootAt" DATETIME,
    "encerradaEm" DATETIME,
    CONSTRAINT "SessaoClaude_taskId_fkey" FOREIGN KEY ("taskId") REFERENCES "Task" ("id") ON DELETE SET NULL ON UPDATE CASCADE
);

-- CreateIndex
CREATE UNIQUE INDEX "SessaoClaude_claudeSessionId_key" ON "SessaoClaude"("claudeSessionId");

-- CreateIndex
CREATE INDEX "SessaoClaude_taskId_idx" ON "SessaoClaude"("taskId");

-- CreateIndex
CREATE INDEX "SessaoClaude_spawnedAt_idx" ON "SessaoClaude"("spawnedAt");
