-- CreateTable
CREATE TABLE "PerfilTdah" (
    "id" INTEGER NOT NULL PRIMARY KEY AUTOINCREMENT DEFAULT 1,
    "diagnosticos" TEXT,
    "gatilhos" TEXT,
    "regulacao" TEXT
);

-- CreateTable
CREATE TABLE "PerfilObservacao" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "texto" TEXT NOT NULL,
    "origem" TEXT NOT NULL,
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- CreateIndex
CREATE INDEX "PerfilObservacao_createdAt_idx" ON "PerfilObservacao"("createdAt");
