// Projeto Rust, F0: imprime o estado do banco de teste (todas as tabelas, linhas
// em ordem estável) para `app record --db-dump`. A versão em Rust tem de deixar
// o banco igual depois de cada requisição.
import { DatabaseSync } from "node:sqlite";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const db = new DatabaseSync(path.join(aqui, "teste.db"), { readOnly: true });
const tabelas = db
  .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
  .all()
  .map((t) => t.name);
for (const t of tabelas) {
  const linhas = db.prepare(`select * from "${t}"`).all();
  const texto = linhas.map((l) => JSON.stringify(l)).sort();
  process.stdout.write(`## ${t} (${linhas.length})\n${texto.join("\n")}\n`);
}
db.close();
