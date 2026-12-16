// Teste das funções puras de ordem e paginação por cursor (lib/paginacaoTarefas.ts). Sem banco.
import { ok, report } from "./test-helpers.ts";
import {
  CursorInvalidoError,
  LIMITE_MAXIMO,
  LIMITE_PADRAO,
  codificarCursor,
  comparar,
  decodificarCursor,
  limiteEfetivo,
  listarComTeto,
  ordenar,
  paginar,
  type ChaveOrdenacao,
} from "../lib/paginacaoTarefas.ts";

const t0 = Date.UTC(2026, 0, 1);
function tarefa(i: number, extra: Partial<ChaveOrdenacao> = {}): ChaveOrdenacao {
  return {
    id: `id-${String(i).padStart(4, "0")}`,
    status: "todo",
    plannedFor: `2026-12-${String((i % 28) + 1).padStart(2, "0")}`,
    deadline: null,
    order: i % 3,
    createdAt: new Date(t0 + i * 1000),
    ...extra,
  };
}
const lista = Array.from({ length: 95 }, (_, i) => tarefa(i));
// empates totais de data, ordem e criação: o id desempata
const empates = [tarefa(1, { id: "b", plannedFor: "2026-12-01", order: 0, createdAt: new Date(t0) }), tarefa(2, { id: "a", plannedFor: "2026-12-01", order: 0, createdAt: new Date(t0) })];

console.log("\n[ordem]");
ok(ordenar(empates)[0].id === "a", "empate total: o id desempata");
ok(comparar(tarefa(1, { status: "done" }), tarefa(2)) > 0, "concluída vem depois de não concluída");
ok(comparar(tarefa(1, { plannedFor: null }), tarefa(2, { plannedFor: "2026-12-31" })) > 0, "sem data planejada vem por último");
const embaralhada = [...lista].reverse();
ok(JSON.stringify(ordenar(embaralhada).map((t) => t.id)) === JSON.stringify(ordenar(lista).map((t) => t.id)), "a ordem não depende da ordem de entrada");
ok(lista.length === 95 && ordenar(lista) !== lista, "ordenar devolve cópia (não muda a lista original)");

console.log("\n[limite]");
ok(limiteEfetivo(undefined) === LIMITE_PADRAO && LIMITE_PADRAO === 50, "limite padrão é 50");
ok(limiteEfetivo(1000) === LIMITE_MAXIMO && LIMITE_MAXIMO === 200, "limite acima do teto vira 200");
ok(limiteEfetivo(0) === LIMITE_PADRAO && limiteEfetivo(-3) === LIMITE_PADRAO && limiteEfetivo(2.5) === LIMITE_PADRAO, "limite inválido cai no padrão");

console.log("\n[cursor]");
const c = codificarCursor(tarefa(7, { deadline: "2027-01-02" }));
const d = decodificarCursor(c);
ok(d.id === "id-0007" && d.deadline === "2027-01-02" && d.createdAt.getTime() === t0 + 7000 && d.order === 1, "o cursor volta com a mesma chave");
const falha = (txt: string) => {
  try {
    decodificarCursor(txt);
    return false;
  } catch (e) {
    return e instanceof CursorInvalidoError;
  }
};
ok(falha("lixo"), "texto qualquer é recusado");
ok(falha(Buffer.from("[1,2]").toString("base64url")), "lista de tamanho errado é recusada");
ok(falha(Buffer.from(JSON.stringify([0, "x", null, 0, 0, "i"])).toString("base64url")), "data fora do formato é recusada");
ok(falha(Buffer.from(JSON.stringify([2, null, null, 0, 0, "i"])).toString("base64url")), "marca de concluída diferente de 0 ou 1 é recusada");
ok(falha(Buffer.from(JSON.stringify([0, null, null, "a", 0, "i"])).toString("base64url")), "ordem não numérica é recusada");
ok(falha(Buffer.from(JSON.stringify([0, null, null, 0, 0, "x".repeat(65)])).toString("base64url")), "id grande demais é recusado");

console.log("\n[paginar]");
function percorrer(l: ChaveOrdenacao[], limite: number): { ids: string[]; paginas: number } {
  const ids: string[] = [];
  let cursor: string | undefined;
  let paginas = 0;
  for (;;) {
    const p = paginar(l, { limite, cursor });
    paginas++;
    ids.push(...p.itens.map((t) => t.id));
    if (p.restantes === 0) break;
    cursor = p.cursores[p.itens.length - 1];
  }
  return { ids, paginas };
}
const tudo = percorrer(lista, 20);
ok(tudo.ids.length === 95 && new Set(tudo.ids).size === 95 && tudo.paginas === 5, "95 tarefas em páginas de 20: 5 páginas, todas, sem repetir");
ok(JSON.stringify(tudo.ids) === JSON.stringify(ordenar(lista).map((t) => t.id)), "a concatenação das páginas é a lista ordenada");
const um = percorrer(lista, 1);
ok(um.ids.length === 95 && um.paginas === 95, "páginas de 1 também percorrem tudo");
const primeira = paginar(lista, { limite: 10 });
ok(primeira.restantes === 85 && primeira.itens.length === 10 && primeira.cursores.length === 10, "primeira página: 10 itens, restam 85");
const vazia = paginar([], { limite: 10 });
ok(vazia.itens.length === 0 && vazia.restantes === 0, "lista vazia: página vazia");
const alemDoFim = paginar(lista, { limite: 10, cursor: codificarCursor(tarefa(999, { plannedFor: "2999-01-01", status: "done" })) });
ok(alemDoFim.itens.length === 0 && alemDoFim.restantes === 0, "cursor depois do último item: página vazia, sem erro");

console.log("\n[estabilidade entre páginas]");
const ord = ordenar(lista);
const pg1 = paginar(lista, { limite: 30 });
const marca = pg1.cursores[pg1.itens.length - 1];
const semMarca = lista.filter((t) => t.id !== pg1.itens[pg1.itens.length - 1].id);
const depoisDeApagar = paginar(semMarca, { limite: 30, cursor: marca });
ok(depoisDeApagar.itens[0].id === ord[30].id, "se a tarefa do cursor sumir (apagada ou concluída), a próxima página continua certa");
const nova = tarefa(500, { id: "id-nova", plannedFor: "2026-12-01", order: -1 }); // cai antes da marca
const depoisDeInserir = paginar([...lista, nova], { limite: 30, cursor: marca });
ok(depoisDeInserir.itens[0].id === ord[30].id, "tarefa nova que cai ANTES da marca não repete nem desloca a página seguinte");
const novaDepois = tarefa(501, { id: "id-nova-depois", plannedFor: "2026-12-28", order: 9 });
const comNovaDepois = percorrer([...lista, novaDepois], 30);
ok(comNovaDepois.ids.includes("id-nova-depois") && comNovaDepois.ids.length === 96, "tarefa nova que cai DEPOIS da marca aparece nas páginas seguintes");

console.log("\n[teto de caracteres]");
const itens = Array.from({ length: 10 }, (_, i) => ({ n: i, texto: "x".repeat(100) }));
const cur = itens.map((_, i) => `cursor-${i}`);
const r1 = listarComTeto(itens, 10, "tarefas", 50, 1_000_000, { cursores: cur, restantes: 0 });
ok(r1.retornadas === 10 && r1.truncado === false && r1.proximoCursor === undefined && r1.aviso === undefined, "tudo cabe e é a última página: sem aviso nem cursor");
const r2 = listarComTeto(itens, 10, "tarefas", 50, 450, { cursores: cur, restantes: 0 });
const n2 = r2.retornadas as number;
ok(n2 > 0 && n2 < 10 && r2.truncado === true && r2.proximoCursor === `cursor-${n2 - 1}` && JSON.stringify(r2).length <= 450, `o teto de caracteres encurta a página (${n2} itens) e o cursor aponta para o último devolvido`);
const r3 = listarComTeto(itens, 40, "tarefas", 50, 1_000_000, { cursores: cur, restantes: 30 });
ok(r3.truncado === true && r3.proximoCursor === "cursor-9" && r3.total === 40, "página cheia com mais itens depois: truncado true, cursor do último, total do filtro inteiro");
const r4 = listarComTeto(itens, 10, "tarefas", 4, 1_000_000, { cursores: cur, restantes: 0 });
ok(r4.retornadas === 4 && r4.truncado === true && r4.proximoCursor === "cursor-3", "limite de linhas menor que a lista: corta e aponta o cursor");
const r5 = listarComTeto(itens, 10, "tarefas", 50, 10, { cursores: cur, restantes: 0 });
ok(r5.retornadas === 0 && r5.truncado === true && r5.proximoCursor === undefined, "nem o primeiro item cabe: lista vazia, sem cursor (não há como avançar)");
const r6 = listarComTeto(itens, 10, "objetivos", 4, 1_000_000);
ok(r6.truncado === true && r6.retornadas === 4 && r6.proximoCursor === undefined && typeof r6.aviso === "string", "sem paginação (objetivos): corta com aviso e sem cursor, como antes");

report();
