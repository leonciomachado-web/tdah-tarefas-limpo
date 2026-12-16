// Arquivamento noturno de concluídas antigas e WorkLog antigo (ver lib/arquivoTarefas.ts e a proposta do banco, seção 13).
//
// Uso (sem --executar só mostra o plano e não altera nada):
//   tsx scripts/arquivar-concluidas.ts --arquivo <arquivo.db> [--dias 7] [--sem-worklog]
//   tsx scripts/arquivar-concluidas.ts --arquivo <arquivo.db> --executar --backup-dir <pasta>
//   tsx scripts/arquivar-concluidas.ts --arquivo <arquivo.db> --listar [texto]
//   tsx scripts/arquivar-concluidas.ts --arquivo <arquivo.db> --restaurar <idDaTarefa>
//
// O banco de execução vem de DATABASE_URL (como no resto do app). Com --executar o script faz ANTES um backup
// (VACUUM INTO) na pasta de --backup-dir, confere o backup e só então arquiva.
import { DatabaseSync } from "node:sqlite";
import { existsSync, mkdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const raiz = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
if (!process.env.DATABASE_URL) process.env.DATABASE_URL = `file:${path.join(raiz, "tarefas.db")}`;

const args = process.argv.slice(2);
const tem = (n: string) => args.includes(n);
const valor = (n: string) => {
  const i = args.indexOf(n);
  return i >= 0 && i + 1 < args.length && !args[i + 1].startsWith("--") ? args[i + 1] : undefined;
};

function caminhoDoBanco(): string {
  const url = process.env.DATABASE_URL!;
  if (!url.startsWith("file:")) throw new Error("DATABASE_URL precisa ser file:...");
  return url.slice("file:".length);
}

function carimbo(d: Date): string {
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
}

function fazerBackup(pasta: string): string {
  mkdirSync(pasta, { recursive: true });
  const origem = caminhoDoBanco();
  const destino = path.join(pasta, `tarefas-${carimbo(new Date())}.db`);
  if (existsSync(destino)) throw new Error(`Backup ${destino} já existe; não sobrescrevo.`);
  const db = new DatabaseSync(origem);
  try {
    db.exec(`VACUUM INTO '${destino.replace(/'/g, "''")}'`);
    const total = Number((db.prepare("SELECT COUNT(*) AS n FROM Task").get() as { n: number }).n);
    const copia = new DatabaseSync(destino);
    try {
      const integridade = String((copia.prepare("PRAGMA integrity_check").get() as { integrity_check: string }).integrity_check);
      const totalCopia = Number((copia.prepare("SELECT COUNT(*) AS n FROM Task").get() as { n: number }).n);
      if (integridade !== "ok" || totalCopia !== total) throw new Error(`Backup não confere (integridade ${integridade}; tarefas ${totalCopia} de ${total}).`);
    } finally {
      copia.close();
    }
  } finally {
    db.close();
  }
  return destino;
}

const caminhoArquivo = valor("--arquivo");
if (!caminhoArquivo) {
  console.error("Informe --arquivo <caminho do banco de arquivo>.");
  process.exit(1);
}

const lib = await import("../lib/arquivoTarefas.ts");
const { prisma } = await import("../lib/prisma.ts");

try {
  if (tem("--listar")) {
    const arq = lib.abrirArquivo(caminhoArquivo);
    try {
      const busca = valor("--listar");
      for (const t of lib.listarArquivadas(arq, { busca, limite: 50 })) {
        console.log(`${t.id}  ${new Date(t.completedAt).toISOString().slice(0, 10)}  [${t.workspace}]  ${t.title}`);
      }
    } finally {
      arq.close();
    }
  } else if (tem("--restaurar")) {
    const id = valor("--restaurar");
    if (!id) throw new Error("Informe o id da tarefa depois de --restaurar.");
    const arq = lib.abrirArquivo(caminhoArquivo);
    try {
      const r = await lib.restaurarTarefa(arq, id);
      console.log(`Tarefa ${id} restaurada.${r.vinculosLimpos.length ? ` Vínculos limpos: ${r.vinculosLimpos.join(", ")}.` : ""} Se continuar concluída e com mais de 7 dias, a próxima rodada arquiva de novo: reabra se quiser mantê-la.`);
    } finally {
      arq.close();
    }
  } else {
    const executar = tem("--executar");
    let backup: string | undefined;
    if (executar) {
      const pasta = valor("--backup-dir");
      if (!pasta) throw new Error("Com --executar informe --backup-dir <pasta> (o backup é feito antes de arquivar).");
      backup = fazerBackup(pasta);
      console.log(`Backup conferido: ${backup}`);
    }
    const dias = valor("--dias") ? Number(valor("--dias")) : undefined;
    const r = await lib.rodarArquivamento({ caminhoArquivo, executar, dias, incluirWorkLog: !tem("--sem-worklog") });
    console.log(`${executar ? "EXECUTADO" : "PLANO (nada foi alterado)"} | corte: ${new Date(r.corteMs).toISOString()}`);
    console.log(`Concluídas candidatas: ${r.candidatas} | puladas por vínculo: ${r.puladas.length} | WorkLog candidatos: ${r.workLogsCandidatos}`);
    for (const p of r.puladas.slice(0, 20)) console.log(`  pulada ${p.id}: ${p.motivo}`);
    if (executar) {
      console.log(`Arquivadas: ${r.arquivadas} (contador somado em ${r.contadoresSomados}) | mudaram durante a rodada: ${r.mudaramDuranteARodada} | WorkLog arquivados: ${r.workLogsArquivados}`);
    }
  }
} catch (e) {
  console.error(e instanceof Error ? e.message : String(e));
  process.exitCode = 1;
} finally {
  await prisma.$disconnect();
}
