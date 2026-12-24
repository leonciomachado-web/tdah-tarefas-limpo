import { ok, report } from "./test-helpers.ts";
import {
  atalhosDePrazo, validarTarefa, validarMeta, validarObjetivo,
  corpoTarefa, corpoMeta, gravarObjetivo,
  type FormTarefa, type FormObjetivo,
} from "../lib/novo.ts";

const a = atalhosDePrazo("2026-12-07"); // segunda
ok(a.hoje === "2026-12-07", "hoje");
ok(a.amanha === "2026-12-08", "amanhã");
ok(a.sexta === "2026-12-11", "sexta da semana");
ok(atalhosDePrazo("2026-12-11").sexta === "2026-12-11", "na sexta, sexta é hoje");
ok(atalhosDePrazo("2026-12-12").sexta === "2026-12-18", "no sábado, a próxima sexta");

const t: FormTarefa = {
  title: " Ligar ", workspace: "pessoal", deadline: "2026-12-11", goalId: "", parentId: "",
  description: "", plannedFor: "", plannedTime: "", estimateMin: "", priority: "", dependsOnId: "",
};
ok(validarTarefa(t, null) === null, "tarefa mínima é válida");
ok(validarTarefa({ ...t, title: "  " }, null) !== null, "sem título não passa");
ok(validarTarefa({ ...t, deadline: "" }, null) !== null, "sem prazo não passa");
ok(validarTarefa({ ...t, plannedFor: "2026-12-12" }, null) !== null, "dia planejado após o prazo não passa");
ok(validarTarefa(t, "2026-12-10") !== null, "etapa não passa do prazo da mãe");
ok(validarTarefa({ ...t, estimateMin: "abc" }, null) !== null, "duração não numérica não passa");

const c = corpoTarefa(t);
ok(c.title === "Ligar" && c.deadline === "2026-12-11", "corpo com título aparado");
ok(!("goalId" in c) && !("priority" in c) && !("estimateMin" in c), "campo vazio não vai");
ok(corpoTarefa({ ...t, estimateMin: "30" }).estimateMin === 30, "duração vai como número");

ok(validarMeta({ title: "", description: "", parentGoalId: "" }) !== null, "meta sem título não passa");
const m = corpoMeta({ title: "Curso", description: "", parentGoalId: "" });
ok(m.title === "Curso" && !("parentGoalId" in m), "corpo da meta sem vazios");

const o: FormObjetivo = {
  title: "Lançar curso", workspace: "comercial", deadline: "2026-12-20", goalId: "g1",
  description: "", emSequencia: true,
  etapas: [{ title: "Roteiro", deadline: "2026-12-10" }, { title: "Gravar", deadline: "" }],
};
ok(validarObjetivo(o) === null, "objetivo válido");
ok(validarObjetivo({ ...o, etapas: [{ title: " ", deadline: "" }] }) !== null, "sem etapa não passa");
ok(validarObjetivo({ ...o, etapas: [{ title: "x", deadline: "2026-12-21" }] }) !== null, "etapa após o prazo não passa");
ok(validarObjetivo({ ...o, etapas: [{ title: "", deadline: "2026-12-10" }, ...o.etapas] }) === null, "linha sem título é ignorada");

const enviados: Record<string, unknown>[] = [];
let n = 0;
let falharNa = 3;
const post = async (_url: string, corpo: Record<string, unknown>) => {
  if (++n === falharNa) throw new Error("falhou");
  enviados.push(corpo);
  return `id${n}`;
};

const p1 = await gravarObjetivo(o, { raizId: null, etapaIds: [] }, post);
ok(p1.erro === "falhou", "devolve o erro");
ok(p1.progresso.raizId === "id1" && p1.progresso.etapaIds.length === 1, "guarda o que já criou");

falharNa = 0;
const p2 = await gravarObjetivo(o, p1.progresso, post);
ok(p2.erro === null && p2.progresso.etapaIds.length === 2, "retoma e termina");
ok(enviados.length === 3, "não duplica nada");
ok(enviados[1].parentId === "id1" && enviados[1].deadline === "2026-12-10", "etapa 1 filha da mãe");
ok(!("dependsOnId" in enviados[1]), "etapa 1 não depende da mãe");
ok(enviados[2].dependsOnId === "id2", "etapa 2 depende da etapa 1");
ok(enviados[2].deadline === "2026-12-20" && enviados[2].goalId === "g1" && enviados[2].workspace === "comercial", "etapa herda");

report();
