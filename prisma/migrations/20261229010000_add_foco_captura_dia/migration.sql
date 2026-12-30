-- Foco, caixa de entrada, dia e avisos (29/12/2026). So acrescenta tabelas: nenhuma coluna antiga muda.
-- Datas em INTEGER (ms UTC), sem DEFAULT CURRENT_TIMESTAMP: a escrita manda as datas em ms.

-- CreateTable
CREATE TABLE "TaskFoco" (
    "taskId" TEXT NOT NULL PRIMARY KEY,
    "proximoPasso" TEXT,
    "ondeParei" TEXT,
    "ondePareiEm" INTEGER,
    "quemFaz" TEXT,
    "prazoTipo" TEXT,
    "atualizadoEm" INTEGER NOT NULL,
    CONSTRAINT "TaskFoco_taskId_fkey" FOREIGN KEY ("taskId") REFERENCES "Task" ("id") ON DELETE CASCADE ON UPDATE CASCADE
);

-- CreateTable
CREATE TABLE "Captura" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "texto" TEXT NOT NULL,
    "origem" TEXT NOT NULL DEFAULT 'tela',
    "estado" TEXT NOT NULL DEFAULT 'aberta',
    "taskId" TEXT,
    "sugestaoId" TEXT,
    "chaveExterna" TEXT,
    "criadaEm" INTEGER NOT NULL,
    "resolvidaEm" INTEGER,
    CONSTRAINT "Captura_taskId_fkey" FOREIGN KEY ("taskId") REFERENCES "Task" ("id") ON DELETE SET NULL ON UPDATE CASCADE
);

-- CreateTable
CREATE TABLE "Dia" (
    "data" TEXT NOT NULL PRIMARY KEY,
    "modo" TEXT NOT NULL DEFAULT 'normal',
    "escolhidas" TEXT NOT NULL DEFAULT '[]',
    "primeiroPasso" TEXT,
    "primeiraHora" TEXT,
    "comecouEm" INTEGER,
    "fechouEm" INTEGER,
    "atualizadoEm" INTEGER NOT NULL
);

-- CreateTable
CREATE TABLE "AvisoEnviado" (
    "chave" TEXT NOT NULL PRIMARY KEY,
    "enviadoEm" INTEGER NOT NULL
);

-- CreateIndex
CREATE UNIQUE INDEX "Captura_chaveExterna_key" ON "Captura"("chaveExterna");

-- CreateIndex
CREATE INDEX "Captura_estado_criadaEm_idx" ON "Captura"("estado", "criadaEm");

-- CreateIndex
CREATE INDEX "Captura_taskId_idx" ON "Captura"("taskId");
