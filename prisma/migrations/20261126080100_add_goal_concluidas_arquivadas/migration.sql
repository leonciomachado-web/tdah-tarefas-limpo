-- AlterTable
-- Contador das concluidas antigas arquivadas, por objetivo. Comeca em 0 (nada arquivado ainda).
-- ALTER TABLE em vez do "RedefineTables" que o prisma migrate diff gera: nao recria nem apaga a tabela Goal.
ALTER TABLE "Goal" ADD COLUMN "concluidasArquivadas" INTEGER NOT NULL DEFAULT 0;
