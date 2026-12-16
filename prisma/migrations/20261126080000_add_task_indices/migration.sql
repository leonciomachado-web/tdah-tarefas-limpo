-- CreateIndex
CREATE INDEX "Task_status_order_createdAt_idx" ON "Task"("status", "order", "createdAt");

-- CreateIndex
CREATE INDEX "Task_workspace_status_idx" ON "Task"("workspace", "status");

-- CreateIndex
CREATE INDEX "Task_plannedFor_idx" ON "Task"("plannedFor");

-- CreateIndex
CREATE INDEX "Task_parentId_idx" ON "Task"("parentId");

-- CreateIndex
CREATE INDEX "Task_dependsOnId_idx" ON "Task"("dependsOnId");

-- CreateIndex
CREATE INDEX "Task_completedAt_idx" ON "Task"("completedAt");

