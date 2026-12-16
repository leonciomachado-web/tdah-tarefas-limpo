// Funções PURAS: projeção de campos, corte de texto, ordem e teto de tamanho.
// Não importa Prisma. Quem toca o banco é dados.ts.
import { type ChaveOrdenacao, listarComTeto as listarComTetoBase, ordenar } from "../lib/paginacaoTarefas.ts";
import { TETO_CARACTERES, LIMITE_LINHAS } from "./config.ts";

export type { ChaveOrdenacao };

export interface TarefaBruta {
  id: string;
  title: string;
  description: string | null;
  workspace: string;
  status: string;
  plannedFor: string | null;
  plannedTime: string | null;
  deadline: string | null;
  deadlineTime: string | null;
  priority: string | null;
  sourcePath: string | null;
  sourceSessionId: string | null;
}

export interface TarefaSaida {
  id: string;
  title: string;
  status: string;
  workspace: string;
  plannedFor?: string;
  plannedTime?: string;
  deadline?: string;
  deadlineTime?: string;
  priority?: string;
  description?: string;
  descriptionTruncada?: true;
  sourcePath?: string;
  sourceSessionId?: string;
}

export interface FiltroTarefas {
  workspace?: string;
  status?: string; // sem status: só NÃO concluídas (padrão do conector)
  dueBefore?: string;
}

export interface OpcoesPagina {
  limite?: number;
  cursor?: string;
}

export interface PaginaTarefas {
  total: number; // todas as tarefas do filtro, em qualquer página
  tarefas: TarefaBruta[];
  cursores: string[]; // cursores[i] leva à página que começa depois de tarefas[i]
  restantes: number; // quantas vêm depois da última tarefa desta página
}

export interface NoObjetivo {
  id: string;
  title: string;
  status: string;
  parentGoalId: string | null;
  totalTasks: number;
  tasksConcluidas: number;
}

// Contrato com o banco. Implementado em dados.ts (e, se um dia precisar, por um falso em teste).
export interface Dados {
  listarTarefas(filtro: FiltroTarefas, workspacesPermitidos: string[], pagina?: OpcoesPagina): Promise<PaginaTarefas>;
  verTarefa(id: string, workspacesPermitidos: string[]): Promise<TarefaBruta | null>;
  listarObjetivos(workspacesPermitidos: string[]): Promise<NoObjetivo[]>;
}

// Corta por quantidade de caracteres (unidades UTF-16) sem deixar meio par substituto no fim.
export function cortarTexto(texto: string, max: number): { texto: string; truncado: boolean } {
  if (texto.length <= max) return { texto, truncado: false };
  let corte = texto.slice(0, max);
  const ultimo = corte.charCodeAt(corte.length - 1);
  if (ultimo >= 0xd800 && ultimo <= 0xdbff) corte = corte.slice(0, -1);
  return { texto: corte, truncado: true };
}

// Projeção POR LISTA POSITIVA: monta o objeto campo a campo. Nunca espalha a linha do banco.
// Campo nulo não sai (sourcePath e sourceSessionId só aparecem nas tarefas que os têm).
export function projetarTarefa(t: TarefaBruta, corteDescricao: number): TarefaSaida {
  const saida: TarefaSaida = { id: t.id, title: t.title, status: t.status, workspace: t.workspace };
  if (t.plannedFor !== null) saida.plannedFor = t.plannedFor;
  if (t.plannedTime !== null) saida.plannedTime = t.plannedTime;
  if (t.deadline !== null) saida.deadline = t.deadline;
  if (t.deadlineTime !== null) saida.deadlineTime = t.deadlineTime;
  if (t.priority !== null) saida.priority = t.priority;
  if (t.description !== null && t.description !== "") {
    const d = cortarTexto(t.description, corteDescricao);
    saida.description = d.texto;
    if (d.truncado) saida.descriptionTruncada = true;
  }
  if (t.sourcePath !== null) saida.sourcePath = t.sourcePath;
  if (t.sourceSessionId !== null) saida.sourceSessionId = t.sourceSessionId;
  return saida;
}

// A ordem das tarefas é única e mora em lib/paginacaoTarefas.ts (a mesma do cursor).
export function ordenarTarefas<T extends ChaveOrdenacao>(lista: T[]): T[] {
  return ordenar(lista);
}

// Pré-ordem da árvore de Goals, em lista plana. Sem tasks, sem descrição, sem datas.
export interface NoArvore extends NoObjetivo {
  subGoals: NoArvore[];
}
export function achatarObjetivos(arvore: NoArvore[]): NoObjetivo[] {
  const saida: NoObjetivo[] = [];
  const visitar = (nos: NoArvore[]) => {
    for (const n of nos) {
      saida.push({
        id: n.id,
        title: n.title,
        status: n.status,
        parentGoalId: n.parentGoalId,
        totalTasks: n.totalTasks,
        tasksConcluidas: n.tasksConcluidas,
      });
      visitar(n.subGoals);
    }
  };
  visitar(arvore);
  return saida;
}

// Montagem da resposta com teto de linhas e de caracteres: código único em lib/paginacaoTarefas.ts.
export function listarComTeto<T>(
  itens: T[],
  total: number,
  chave: "tarefas" | "objetivos",
  limiteLinhas: number = LIMITE_LINHAS,
  teto: number = TETO_CARACTERES,
  paginacao?: { cursores: string[]; restantes: number },
): Record<string, unknown> {
  return listarComTetoBase(itens, total, chave, limiteLinhas, teto, paginacao);
}
