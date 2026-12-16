-- CreateTable
CREATE TABLE "EmailDigestItem" (
    "id" TEXT NOT NULL PRIMARY KEY,
    "account" TEXT NOT NULL,
    "messageId" TEXT NOT NULL,
    "remetente" TEXT NOT NULL,
    "assunto" TEXT NOT NULL,
    "recebidoEm" DATETIME NOT NULL,
    "classificacao" TEXT NOT NULL,
    "resumo" TEXT NOT NULL,
    "rascunhoId" TEXT,
    "status" TEXT NOT NULL DEFAULT 'pendente',
    "createdAt" DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
);

-- CreateIndex
CREATE INDEX "EmailDigestItem_status_createdAt_idx" ON "EmailDigestItem"("status", "createdAt");

-- CreateIndex
CREATE UNIQUE INDEX "EmailDigestItem_account_messageId_key" ON "EmailDigestItem"("account", "messageId");
