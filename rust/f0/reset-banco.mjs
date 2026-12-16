// Projeto Rust, F0: antes de cada start do servidor na gravação/replay, volta o
// banco de teste ao estado semeado (base.db -> teste.db) e limpa o WAL.
import { copyFileSync, rmSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const destino = path.join(aqui, "teste.db");
for (const extra of ["-wal", "-shm", "-journal"]) rmSync(destino + extra, { force: true });
copyFileSync(path.join(aqui, "base.db"), destino);

// F3 (sessoes): transcripts e sidecars fictícios com datas relativas à hora
// real, refeitos a cada subida (rust/f3/gerar-sessoes.mjs).
const { gerarSessoes } = await import("../f3/gerar-sessoes.mjs");
gerarSessoes();
