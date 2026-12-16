import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ok, report } from "./test-helpers.ts";
import {
  assinaturaCalendario,
  carregarEstado,
  salvarEstado,
  tarefasAlteradas,
} from "../lib/assinaturaCalendario.ts";

const base = {
  title: "Enviar relatório",
  workspace: "financas",
  deadline: new Date("2026-10-02T00:00:00.000Z") as Date | string | null,
  deadlineTime: null as string | null,
};

// assinatura: estavel para o mesmo conteudo, sensivel a cada campo que vai para o evento
ok(assinaturaCalendario(base) === assinaturaCalendario({ ...base }), "mesma tarefa gera a mesma assinatura");
ok(
  assinaturaCalendario(base) === assinaturaCalendario({ ...base, deadline: "2026-10-02T00:00:00.000Z" }),
  "Date e string ISO do mesmo instante geram a mesma assinatura",
);
ok(assinaturaCalendario(base) !== assinaturaCalendario({ ...base, title: "Enviar relatório final" }), "mudar o titulo muda a assinatura");
ok(
  assinaturaCalendario(base) !== assinaturaCalendario({ ...base, deadline: new Date("2026-10-03T00:00:00.000Z") }),
  "mudar o prazo muda a assinatura",
);
ok(assinaturaCalendario(base) !== assinaturaCalendario({ ...base, deadlineTime: "14:00" }), "mudar a hora muda a assinatura");
ok(assinaturaCalendario(base) !== assinaturaCalendario({ ...base, workspace: "musica" }), "mudar o workspace muda a assinatura");

// estado em arquivo
const pasta = mkdtempSync(join(tmpdir(), "cal-sig-"));
const arquivo = join(pasta, "estado.json");
ok(Object.keys(carregarEstado(arquivo)).length === 0, "arquivo ausente vira estado vazio");
salvarEstado(arquivo, { t1: "abc" });
ok(carregarEstado(arquivo).t1 === "abc", "salvar e carregar preserva o estado");
writeFileSync(arquivo, "{ quebrado", "utf-8");
ok(Object.keys(carregarEstado(arquivo)).length === 0, "arquivo corrompido vira estado vazio (atualiza tudo uma vez)");
writeFileSync(arquivo, JSON.stringify(["nao", "e", "objeto"]), "utf-8");
ok(Object.keys(carregarEstado(arquivo)).length === 0, "JSON que nao e objeto vira estado vazio");
writeFileSync(arquivo, JSON.stringify({ t1: "abc", t2: 42 }), "utf-8");
const filtrado = carregarEstado(arquivo);
ok(filtrado.t1 === "abc" && !("t2" in filtrado), "entradas que nao sao string sao descartadas");

// filtro do diff
const t1 = { id: "t1", ...base };
const t2 = { id: "t2", ...base, title: "Outra tarefa" };
const estado = { t1: assinaturaCalendario(t1) };
const alteradas = tarefasAlteradas([t1, t2], estado);
ok(alteradas.length === 1 && alteradas[0].id === "t2", "so a tarefa sem assinatura registrada entra em paraAtualizar");
ok(tarefasAlteradas([t1], { t1: "assinatura-velha" }).length === 1, "assinatura diferente entra em paraAtualizar");
ok(tarefasAlteradas([t1], estado).length === 0, "tudo igual: paraAtualizar vazio");

rmSync(pasta, { recursive: true, force: true });
report();
