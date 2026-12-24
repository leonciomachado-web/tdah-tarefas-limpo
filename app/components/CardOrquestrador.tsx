"use client";

// Card do quadro do orquestrador (Fatia 1: espelho so de leitura). Ideias de
// layout inspiradas em quadros Kanban de agentes (vibe-kanban e afins): so a
// ideia de coluna + card + painel lateral, nenhum codigo copiado. Estilo
// inline e CORES, como em CardSessao.tsx. Sem arrastar: o card nao muda de
// coluna pela UI, so o orquestrador move.

import type { CSSProperties } from "react";
import { CORES } from "./agendaUtils";

// Fatia 2: o que os arquivos do Claude Code mostram do subagente.
export interface Atividade {
  agenteId: string;
  descricao: string | null;
  modelo: string | null;
  estado: "ativo" | "ocioso" | "parado";
  ultimaAtividadeEm: string;
  ultimaFerramenta: string | null;
  ultimaFerramentaEm: string | null;
  duracaoMs: number | null;
  ferramentas: number | null;
}

export function LinhaAtividade({ a, agora }: { a: Atividade; agora: number }) {
  const cor = a.estado === "ativo" ? CORES.roxo : a.estado === "ocioso" ? CORES.ambar : CORES.textoMuted;
  const partes: string[] = [a.estado];
  if (a.ultimaFerramenta) {
    const ha = tempoNaColuna(a.ultimaFerramentaEm ?? a.ultimaAtividadeEm, agora);
    partes.push(ha ? `${a.ultimaFerramenta} (${ha})` : a.ultimaFerramenta);
  }
  if (a.ferramentas != null) partes.push(`${a.ferramentas} ferramentas`);
  if (a.duracaoMs != null) partes.push(`durou ${Math.round(a.duracaoMs / 60_000)} min`);
  return <div style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: cor }}>{partes.join(" · ")}</div>;
}

export interface ItemQuadro {
  atividade?: Atividade;
  id: string;
  chave: string;
  taskId: string | null;
  titulo: string;
  grupo: string;
  coluna: string;
  onda: number | null;
  agente: string | null;
  agenteId: string | null;
  modelo: string | null;
  passo: string | null;
  arquivo: string | null;
  acao: string | null;
  decisao: string | null;
  horaMarcada: string | null;
  colunaDesde: string;
  atualizadoEm: string;
  status: string | null;
  deadline: string | null;
  plannedFor: string | null;
  workspace: string | null;
  sourcePath: string | null;
}

const ROTULO_GRUPO: Record<string, string> = {
  "1": "Grupo 1",
  "2": "Grupo 2",
  "3": "Grupo 3",
  no_dia: "No dia",
  fora: "Fora",
};

export function tempoNaColuna(desde: string, agora: number): string {
  const ms = agora - new Date(desde).getTime();
  if (!Number.isFinite(ms) || ms < 0) return "";
  const min = Math.floor(ms / 60_000);
  if (min < 1) return "agora";
  if (min < 60) return `${min} min`;
  const h = Math.floor(min / 60);
  return h < 24 ? `${h} h ${min % 60} min` : `${Math.floor(h / 24)} d`;
}

// "Vencido ou de hoje": compara so a data (AAAA-MM-DD) do prazo com a de hoje.
export function prazoUrgente(deadline: string | null, agora: number): boolean {
  if (!deadline) return false;
  const hoje = new Date(agora).toISOString().slice(0, 10);
  return deadline.slice(0, 10) <= hoje;
}

const SELO: CSSProperties = {
  fontFamily: "var(--font-mono)",
  fontSize: 10,
  fontWeight: 600,
  letterSpacing: "0.03em",
  textTransform: "uppercase",
  padding: "1px 6px",
  borderRadius: 3,
  border: `1px solid ${CORES.borda}`,
  color: CORES.textoSecundario,
  whiteSpace: "nowrap",
};

export default function CardOrquestrador({
  item,
  agora,
  selecionado,
  onAbrir,
  onAbrirPasta,
}: {
  item: ItemQuadro;
  agora: number;
  selecionado: boolean;
  onAbrir: () => void;
  onAbrirPasta: (taskId: string) => void;
}) {
  const urgente = prazoUrgente(item.deadline, agora);
  const decidiu = !!item.decisao;
  return (
    <div
      role="button"
      tabIndex={0}
      onClick={onAbrir}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onAbrir();
        }
      }}
      style={{
        border: `1px solid ${selecionado ? CORES.roxo : CORES.borda}`,
        background: CORES.branco,
        borderRadius: 4,
        padding: "8px 10px",
        display: "flex",
        flexDirection: "column",
        gap: 5,
        cursor: "pointer",
      }}
    >
      <div style={{ fontSize: 13, lineHeight: 1.3, color: CORES.texto, wordBreak: "break-word" }}>{item.titulo}</div>
      <div style={{ display: "flex", flexWrap: "wrap", gap: 4 }}>
        <span style={SELO}>{ROTULO_GRUPO[item.grupo] ?? item.grupo}</span>
        {item.onda != null && <span style={SELO}>onda {item.onda}</span>}
        {decidiu && <span style={{ ...SELO, color: CORES.roxo, borderColor: CORES.roxo }}>Decidi por você</span>}
        {item.horaMarcada && <span style={{ ...SELO, color: CORES.ambar, borderColor: CORES.ambar }}>às {item.horaMarcada}</span>}
        {item.deadline && (
          <span
            style={{ ...SELO, color: urgente ? CORES.vermelho : CORES.textoSecundario, borderColor: urgente ? CORES.vermelho : CORES.borda }}
          >
            prazo {item.deadline.slice(0, 10)}
          </span>
        )}
      </div>
      {(item.agente || item.modelo) && (
        <div style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoSecundario }}>
          {[item.agente, item.modelo].filter(Boolean).join(" · ")}
        </div>
      )}
      {item.passo && <div style={{ fontSize: 12, color: CORES.textoSecundario, lineHeight: 1.3 }}>{item.passo}</div>}
      {item.atividade && <LinhaAtividade a={item.atividade} agora={agora} />}
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 6 }}>
        <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoMuted }}>
          {tempoNaColuna(item.colunaDesde, agora)}
        </span>
        {item.taskId && item.sourcePath && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onAbrirPasta(item.taskId as string);
            }}
            style={{ ...SELO, background: "transparent", cursor: "pointer" }}
            title="Abre a pasta da tarefa no Explorer"
          >
            abrir pasta
          </button>
        )}
      </div>
    </div>
  );
}
