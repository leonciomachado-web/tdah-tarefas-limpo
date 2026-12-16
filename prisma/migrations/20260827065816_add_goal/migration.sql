-- CreateTable
CREATE TABLE "Goal" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "title" TEXT NOT NULL,
    "description" TEXT,
    "status" TEXT NOT NULL DEFAULT 'ativo',
    "parentGoalId" TEXT,
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "completedAt" DATETIME,
    CONSTRAINT "Goal_parentGoalId_fkey" FOREIGN KEY ("parentGoalId") REFERENCES "Goal" ("id") ON DELETE SET NULL ON UPDATE CASCADE
);

-- RedefineTables
PRAGMA defer_foreign_keys=ON;
PRAGMA foreign_keys=OFF;
CREATE TABLE "new_Task" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "title" TEXT NOT NULL,
    "description" TEXT,
    "workspace" TEXT NOT NULL,
    "status" TEXT NOT NULL DEFAULT 'todo',
    "order" INTEGER NOT NULL DEFAULT 0,
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "updatedAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP,
    "completedAt" DATETIME,
    "plannedFor" TEXT,
    "plannedTime" TEXT,
    "deadline" TEXT,
    "deadlineTime" TEXT,
    "estimateMin" INTEGER,
    "sourcePath" TEXT,
    "priority" TEXT,
    "parentId" TEXT,
    "dependsOnId" TEXT,
    "sourceSessionId" TEXT,
    "googleEventId" TEXT,
    "goalId" TEXT,
    "frequency" TEXT,
    "everyX" INTEGER,
    "startDate" TEXT,
    "repeatDays" TEXT,
    CONSTRAINT "Task_parentId_fkey" FOREIGN KEY ("parentId") REFERENCES "Task" ("id") ON DELETE SET NULL ON UPDATE CASCADE,
    CONSTRAINT "Task_dependsOnId_fkey" FOREIGN KEY ("dependsOnId") REFERENCES "Task" ("id") ON DELETE SET NULL ON UPDATE CASCADE,
    CONSTRAINT "Task_goalId_fkey" FOREIGN KEY ("goalId") REFERENCES "Goal" ("id") ON DELETE SET NULL ON UPDATE CASCADE
);
INSERT INTO "new_Task" ("completedAt", "createdAt", "deadline", "deadlineTime", "dependsOnId", "description", "estimateMin", "everyX", "frequency", "googleEventId", "id", "order", "parentId", "plannedFor", "plannedTime", "priority", "repeatDays", "sourcePath", "sourceSessionId", "startDate", "status", "title", "updatedAt", "workspace") SELECT "completedAt", "createdAt", "deadline", "deadlineTime", "dependsOnId", "description", "estimateMin", "everyX", "frequency", "googleEventId", "id", "order", "parentId", "plannedFor", "plannedTime", "priority", "repeatDays", "sourcePath", "sourceSessionId", "startDate", "status", "title", "updatedAt", "workspace" FROM "Task";
DROP TABLE "Task";
ALTER TABLE "new_Task" RENAME TO "Task";
CREATE INDEX "Task_goalId_idx" ON "Task"("goalId");
PRAGMA foreign_keys=ON;
PRAGMA defer_foreign_keys=OFF;

-- CreateIndex
CREATE INDEX "Goal_parentGoalId_idx" ON "Goal"("parentGoalId");
