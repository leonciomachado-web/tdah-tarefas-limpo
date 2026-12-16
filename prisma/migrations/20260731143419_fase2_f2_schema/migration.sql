-- AlterTable
ALTER TABLE "Settings" ADD COLUMN "pausedUntil" TEXT;

-- AlterTable
ALTER TABLE "Task" ADD COLUMN "everyX" INTEGER;
ALTER TABLE "Task" ADD COLUMN "frequency" TEXT;
ALTER TABLE "Task" ADD COLUMN "repeatDays" TEXT;
ALTER TABLE "Task" ADD COLUMN "startDate" TEXT;

-- CreateTable
CREATE TABLE "TaskOcorrencia" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "taskId" TEXT NOT NULL,
    "date" TEXT NOT NULL,
    "isDue" BOOLEAN NOT NULL,
    "completed" BOOLEAN NOT NULL DEFAULT false,
    "pausado" BOOLEAN NOT NULL DEFAULT false,
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT "TaskOcorrencia_taskId_fkey" FOREIGN KEY ("taskId") REFERENCES "Task" ("id") ON DELETE CASCADE ON UPDATE CASCADE
);

-- CreateTable
CREATE TABLE "IcsCacheExterno" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT DEFAULT 1,
    "url" TEXT NOT NULL,
    "fetchedAt" DATETIME NOT NULL,
    "eventosJson" TEXT NOT NULL
);

-- CreateTable
CREATE TABLE "JobRun" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "jobName" TEXT NOT NULL,
    "scheduledFor" TEXT NOT NULL,
    "startedAt" DATETIME NOT NULL,
    "finishedAt" DATETIME,
    "status" TEXT NOT NULL,
    "detail" TEXT
);

-- RedefineTables
PRAGMA defer_foreign_keys=ON;
PRAGMA foreign_keys=OFF;
CREATE TABLE "new_WorkLog" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "sessionId" TEXT NOT NULL,
    "promptId" TEXT,
    "cwd" TEXT NOT NULL,
    "workspace" TEXT,
    "summary" TEXT,
    "source" TEXT NOT NULL DEFAULT 'stop-hook',
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "promotedTaskId" TEXT
);
INSERT INTO "new_WorkLog" ("createdAt", "cwd", "id", "promotedTaskId", "promptId", "sessionId", "source", "summary", "workspace") SELECT "createdAt", "cwd", "id", "promotedTaskId", "promptId", "sessionId", "source", "summary", "workspace" FROM "WorkLog";
DROP TABLE "WorkLog";
ALTER TABLE "new_WorkLog" RENAME TO "WorkLog";
CREATE UNIQUE INDEX "WorkLog_promptId_key" ON "WorkLog"("promptId");
CREATE INDEX "WorkLog_sessionId_idx" ON "WorkLog"("sessionId");
CREATE INDEX "WorkLog_createdAt_idx" ON "WorkLog"("createdAt");
PRAGMA foreign_keys=ON;
PRAGMA defer_foreign_keys=OFF;

-- CreateIndex
CREATE INDEX "TaskOcorrencia_taskId_idx" ON "TaskOcorrencia"("taskId");

-- CreateIndex
CREATE UNIQUE INDEX "TaskOcorrencia_taskId_date_key" ON "TaskOcorrencia"("taskId", "date");

-- CreateIndex
CREATE INDEX "JobRun_jobName_scheduledFor_idx" ON "JobRun"("jobName", "scheduledFor");
