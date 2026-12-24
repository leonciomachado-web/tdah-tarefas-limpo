-- CreateTable
-- Quadro do orquestrador (Fatia 1, espelho so de leitura). Datas em INTEGER (ms UTC), como o resto do banco.
-- Sem DEFAULT CURRENT_TIMESTAMP: a escrita manda as datas em ms. Strings validadas no codigo, sem enum.
CREATE TABLE "OrqRodada" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "sessionId" TEXT NOT NULL,
    "dia" TEXT NOT NULL,
    "versaoPrompt" TEXT,
    "fase" TEXT NOT NULL DEFAULT 'triagem',
    "ondaAtual" INTEGER NOT NULL DEFAULT 0,
    "relatorioPath" TEXT,
    "iniciadaEm" INTEGER NOT NULL,
    "atualizadaEm" INTEGER NOT NULL
);

-- CreateTable
CREATE TABLE "OrqItem" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "rodadaId" TEXT NOT NULL,
    "taskId" TEXT,
    "chave" TEXT NOT NULL,
    "titulo" TEXT NOT NULL,
    "grupo" TEXT NOT NULL DEFAULT '1',
    "coluna" TEXT NOT NULL DEFAULT 'triagem',
    "onda" INTEGER,
    "agente" TEXT,
    "agenteId" TEXT,
    "modelo" TEXT,
    "passo" TEXT,
    "arquivo" TEXT,
    "acao" TEXT,
    "decisao" TEXT,
    "horaMarcada" TEXT,
    "colunaDesde" INTEGER NOT NULL,
    "atualizadoEm" INTEGER NOT NULL,
    CONSTRAINT "OrqItem_rodadaId_fkey" FOREIGN KEY ("rodadaId") REFERENCES "OrqRodada" ("id") ON DELETE CASCADE ON UPDATE CASCADE,
    CONSTRAINT "OrqItem_taskId_fkey" FOREIGN KEY ("taskId") REFERENCES "Task" ("id") ON DELETE SET NULL ON UPDATE CASCADE
);

-- CreateTable
CREATE TABLE "OrqEvento" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "rodadaId" TEXT NOT NULL,
    "itemId" TEXT,
    "tipo" TEXT NOT NULL,
    "texto" TEXT NOT NULL,
    "criadoEm" INTEGER NOT NULL,
    CONSTRAINT "OrqEvento_rodadaId_fkey" FOREIGN KEY ("rodadaId") REFERENCES "OrqRodada" ("id") ON DELETE CASCADE ON UPDATE CASCADE,
    CONSTRAINT "OrqEvento_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES "OrqItem" ("id") ON DELETE CASCADE ON UPDATE CASCADE
);

-- CreateTable
-- Fatia 3 grava aqui; a Fatia 1 so cria a tabela e le as pendentes.
CREATE TABLE "OrqAcao" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "rodadaId" TEXT NOT NULL,
    "itemId" TEXT,
    "tipo" TEXT NOT NULL,
    "texto" TEXT,
    "criadaEm" INTEGER NOT NULL,
    "lidaEm" INTEGER,
    "resultado" TEXT,
    CONSTRAINT "OrqAcao_rodadaId_fkey" FOREIGN KEY ("rodadaId") REFERENCES "OrqRodada" ("id") ON DELETE CASCADE ON UPDATE CASCADE,
    CONSTRAINT "OrqAcao_itemId_fkey" FOREIGN KEY ("itemId") REFERENCES "OrqItem" ("id") ON DELETE CASCADE ON UPDATE CASCADE
);

-- CreateIndex
CREATE UNIQUE INDEX "OrqRodada_sessionId_dia_key" ON "OrqRodada"("sessionId", "dia");

-- CreateIndex
CREATE INDEX "OrqRodada_atualizadaEm_idx" ON "OrqRodada"("atualizadaEm");

-- CreateIndex
CREATE UNIQUE INDEX "OrqItem_rodadaId_chave_key" ON "OrqItem"("rodadaId", "chave");

-- CreateIndex
CREATE INDEX "OrqItem_taskId_idx" ON "OrqItem"("taskId");

-- CreateIndex
CREATE INDEX "OrqEvento_rodadaId_criadoEm_idx" ON "OrqEvento"("rodadaId", "criadoEm");

-- CreateIndex
CREATE INDEX "OrqEvento_itemId_idx" ON "OrqEvento"("itemId");

-- CreateIndex
CREATE INDEX "OrqAcao_rodadaId_lidaEm_idx" ON "OrqAcao"("rodadaId", "lidaEm");
