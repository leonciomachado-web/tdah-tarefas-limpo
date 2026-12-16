// Ordem estável e paginação por cursor para listas de tarefas (funções PURAS, sem Prisma).
// Usado pelo conector remoto (mcp-remoto/) e pelo list_tasks do MCP local (mcp-server/).
// O cursor é opaco para quem chama: guarda a chave de ordenação da última tarefa entregue, então a página
// seguinte continua certa mesmo se tarefas forem criadas, concluídas ou apagadas entre uma página e outra.

export const LIMITE_PADRAO = 50;
export const LIMITE_MAXIMO = 200;

export interface ChaveOrdenacao {
  id: string;
  status: string;
  plannedFor: string | null;
  deadline: string | null;
  order: number;
  createdAt: Date;
}

const SEM_DATA = "9999-99-99";

// Ordem: tarefas NÃO concluídas primeiro; depois data planejada (mais cedo primeiro, sem data por último);
// depois prazo (idem); depois `order`, criação e id (desempate total, por isso o cursor é exato).
export function comparar(a: ChaveOrdenacao, b: ChaveOrdenacao): number {
  const concluida = (a.status === "done" ? 1 : 0) - (b.status === "done" ? 1 : 0);
  if (concluida !== 0) return concluida;
  const pa = (a.plannedFor ?? SEM_DATA).localeCompare(b.plannedFor ?? SEM_DATA);
  if (pa !== 0) return pa;
  const da = (a.deadline ?? SEM_DATA).localeCompare(b.deadline ?? SEM_DATA);
  if (da !== 0) return da;
  if (a.order !== b.order) return a.order - b.order;
  const c = a.createdAt.getTime() - b.createdAt.getTime();
  if (c !== 0) return c;
  return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
}

export function ordenar<T extends ChaveOrdenacao>(lista: T[]): T[] {
  return [...lista].sort(comparar);
}

export class CursorInvalidoError extends Error {
  constructor() {
    super("Cursor inválido.");
    this.name = "CursorInvalidoError";
  }
}

export function codificarCursor(c: ChaveOrdenacao): string {
  const dados = [c.status === "done" ? 1 : 0, c.plannedFor, c.deadline, c.order, c.createdAt.getTime(), c.id];
  return Buffer.from(JSON.stringify(dados), "utf8").toString("base64url");
}

export function decodificarCursor(cursor: string): ChaveOrdenacao {
  try {
    const d: unknown = JSON.parse(Buffer.from(cursor, "base64url").toString("utf8"));
    if (!Array.isArray(d) || d.length !== 6) throw new Error();
    const [feito, plannedFor, deadline, order, criadaEm, id] = d;
    const dataOuNulo = (v: unknown) => v === null || (typeof v === "string" && /^\d{4}-\d{2}-\d{2}$/.test(v));
    if ((feito !== 0 && feito !== 1) || !dataOuNulo(plannedFor) || !dataOuNulo(deadline)) throw new Error();
    if (typeof order !== "number" || !Number.isFinite(order)) throw new Error();
    if (typeof criadaEm !== "number" || !Number.isFinite(criadaEm)) throw new Error();
    if (typeof id !== "string" || id.length === 0 || id.length > 64) throw new Error();
    return {
      id,
      status: feito === 1 ? "done" : "todo", // só importa se é "done" ou não (a comparação não usa outro valor)
      plannedFor: plannedFor as string | null,
      deadline: deadline as string | null,
      order,
      createdAt: new Date(criadaEm),
    };
  } catch {
    throw new CursorInvalidoError();
  }
}

export interface Pagina<T> {
  itens: T[];
  // cursores[i] é o cursor que leva à página que COMEÇA DEPOIS de itens[i].
  cursores: string[];
  // Quantas ainda vêm depois do último item desta página (já descontado o que o cursor pulou).
  restantes: number;
}

export function limiteEfetivo(limite: number | undefined): number {
  if (limite === undefined) return LIMITE_PADRAO;
  if (!Number.isInteger(limite) || limite < 1) return LIMITE_PADRAO;
  return Math.min(limite, LIMITE_MAXIMO);
}

export function paginar<T extends ChaveOrdenacao>(lista: T[], opcoes: { limite?: number; cursor?: string }): Pagina<T> {
  const limite = limiteEfetivo(opcoes.limite);
  const ordenada = ordenar(lista);
  let inicio = 0;
  if (opcoes.cursor) {
    const marca = decodificarCursor(opcoes.cursor);
    // Primeira posição estritamente depois da marca (a marca pode já nem existir mais na lista).
    inicio = ordenada.findIndex((t) => comparar(t, marca) > 0);
    if (inicio === -1) inicio = ordenada.length;
  }
  const itens = ordenada.slice(inicio, inicio + limite);
  return {
    itens,
    cursores: itens.map(codificarCursor),
    restantes: ordenada.length - (inicio + itens.length),
  };
}

const AVISO_CORTE = "Resultado cortado. Refine o filtro (workspace, status, dueBefore) para ver o resto.";
const AVISO_CORTE_PAGINA = "Há mais resultados. Peça a próxima página com cursor=proximoCursor, ou refine o filtro.";

// Monta a resposta com no máximo `limiteLinhas` itens E no máximo `teto` caracteres do JSON final.
// Se nem o primeiro item cabe, devolve lista vazia com o aviso.
// Sem `paginacao`: `total` é o total da lista e `truncado` = a lista foi cortada (ex.: objetivos).
// Com `paginacao`: `total` é o total do filtro (todas as páginas), `truncado` = ainda há itens depois desta página,
// e `proximoCursor` aponta para depois do ÚLTIMO item realmente devolvido (o teto de caracteres pode encurtar a página).
export function listarComTeto<T>(
  itens: T[],
  total: number,
  chave: string,
  limiteLinhas: number,
  teto: number,
  paginacao?: { cursores: string[]; restantes: number },
): Record<string, unknown> {
  const montar = (lista: T[]): Record<string, unknown> => {
    const base: Record<string, unknown> = { total, retornadas: lista.length };
    if (paginacao) {
      const maisDepois = lista.length < itens.length || paginacao.restantes > 0;
      base.truncado = maisDepois;
      if (maisDepois) {
        base.aviso = AVISO_CORTE_PAGINA;
        if (lista.length > 0) base.proximoCursor = paginacao.cursores[lista.length - 1];
      }
    } else {
      base.truncado = lista.length < total;
      if (lista.length < total) base.aviso = AVISO_CORTE;
    }
    base[chave] = lista;
    return base;
  };
  const escolhidos: T[] = [];
  for (const item of itens.slice(0, limiteLinhas)) {
    const candidato = [...escolhidos, item];
    if (JSON.stringify(montar(candidato)).length > teto) break;
    escolhidos.push(item);
  }
  return montar(escolhidos);
}
