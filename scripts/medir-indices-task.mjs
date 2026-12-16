// Mede consultas de Task (plano e tempo) numa CÓPIA do banco. Uso: node scripts/medir-indices-task.mjs <caminho-da-copia>
// Só leitura. Nunca aponte para o tarefas.db real.
import { DatabaseSync } from "node:sqlite";

const caminho = process.argv[2];
if (!caminho || /tarefas\.db$/i.test(caminho.replace(/\\/g, "/").split("/").pop() ?? "")) {
  console.error("Informe a CÓPIA do banco (nunca tarefas.db real).");
  process.exit(1);
}
const db = new DatabaseSync(caminho, { readOnly: true });

const consultas = {
  "abertas por order/createdAt": `SELECT id FROM Task WHERE status = 'todo' ORDER BY "order", createdAt`,
  "workspace + status": `SELECT id FROM Task WHERE workspace = 'produtos' AND status = 'todo'`,
  "plannedFor <= data": `SELECT id FROM Task WHERE plannedFor <= '2026-12-31'`,
  "filhos por parentId": `SELECT id FROM Task WHERE parentId = (SELECT parentId FROM Task WHERE parentId IS NOT NULL LIMIT 1)`,
  "dependentes por dependsOnId": `SELECT id FROM Task WHERE dependsOnId = (SELECT dependsOnId FROM Task WHERE dependsOnId IS NOT NULL LIMIT 1)`,
  "concluídas por completedAt": `SELECT id FROM Task WHERE status = 'done' AND completedAt >= '2026-11-19'`,
};

function mediana(v) {
  const o = [...v].sort((a, b) => a - b);
  return o[Math.floor(o.length / 2)];
}

console.log("índices em Task:", db.prepare(`SELECT name FROM sqlite_master WHERE type='index' AND tbl_name='Task' AND name NOT LIKE 'sqlite_%' ORDER BY name`).all().map((r) => r.name).join(", "));
console.log("linhas em Task:", db.prepare(`SELECT COUNT(*) AS n FROM Task`).get().n);
for (const [nome, sql] of Object.entries(consultas)) {
  const plano = db.prepare("EXPLAIN QUERY PLAN " + sql).all().map((r) => r.detail).join(" | ");
  const stmt = db.prepare(sql);
  const tempos = [];
  let linhas = 0;
  for (let i = 0; i < 200; i++) {
    const t = process.hrtime.bigint();
    linhas = stmt.all().length;
    tempos.push(Number(process.hrtime.bigint() - t) / 1e6);
  }
  console.log(`- ${nome}: ${linhas} linhas, mediana ${mediana(tempos).toFixed(3)} ms\n    plano: ${plano}`);
}
db.close();
