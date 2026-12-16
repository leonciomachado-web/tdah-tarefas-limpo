"use client";

import { useDroppable } from "@dnd-kit/core";
import type { CSSProperties } from "react";
import TarefaCard from "./TarefaCard";
import ResizeHandle from "./ResizeHandle";
import type { Lanes, LaneNome, Suggestion, TarefaAgenda } from "./agendaTypes";
import { CORES } from "./agendaUtils";

// The UI's only dark-background panel, on purpose (see identity note in
// agendaUtils.ts). Home of the three structural lanes (Overdue/No
// date/Waiting): the design pass's "signature" element, meant to feel like
// the physical board of an operations room, always visible next to the
// light-themed agenda. Color is NOT set on the <aside> to cascade; each
// text element below explicitly picks its own color, because the
// TarefaCard inside the lanes keeps a light background (card on top of the
// board) and depends on inheriting `CORES.texto`, not `CORES.papel`.
const rotuloStyle: CSSProperties = {
  fontFamily: "var(--font-mono)",
  fontSize: 11,
  fontWeight: 700,
  letterSpacing: "0.05em",
  textTransform: "uppercase",
  color: CORES.papel,
};

interface LaneSectionProps {
  titulo: string;
  laneNome: LaneNome;
  tarefas: TarefaAgenda[];
  destaqueVermelho?: boolean;
  // Cards in the side lanes (Overdue/No date/This week/Waiting) don't have
  // a fixed "day" like an agenda column; and by design (§3.1/§7.1, see
  // app/api/tasks/route.ts::naoRecorrente) a recurring task never shows up
  // here (only via shouldDo() on the day it's due), so there's no need to
  // thread a date through: just pass the whole task along.
  onComplete: (tarefa: TarefaAgenda) => void;
  onAdiar?: (tarefa: TarefaAgenda) => void;
  acaoExtra?: { label: string; onClick: () => void };
  suggestionsByTask: Record<string, Suggestion[]>;
  onDecidirSugestao: (sugestao: Suggestion, aceitar: boolean) => Promise<string | null>;
  onAbrirDetalhe: (id: string) => void;
  ultima?: boolean;
}

function LaneSection({
  titulo,
  laneNome,
  tarefas,
  destaqueVermelho,
  onComplete,
  onAdiar,
  acaoExtra,
  suggestionsByTask,
  onDecidirSugestao,
  onAbrirDetalhe,
  ultima,
}: LaneSectionProps) {
  // Same drop interface as a day column; a "fake day" (§6.1), a pattern
  // explicitly cited from Super Productivity (OVERDUE_LIST_ID /
  // ADD_TASK_PANEL_ID).
  const { setNodeRef, isOver } = useDroppable({
    id: `lane:${laneNome}`,
    data: { tipo: "lane", lane: laneNome },
  });

  const contagemAtiva = tarefas.length > 0;
  const corContagem = destaqueVermelho && contagemAtiva ? CORES.vermelho : CORES.inkBorda;

  return (
    <section
      ref={setNodeRef}
      style={{
        padding: "10px 2px",
        borderBottom: ultima ? "none" : `1px solid ${CORES.inkBorda}`,
        borderLeft: isOver ? `2px solid ${CORES.ambar}` : "2px solid transparent",
        paddingLeft: isOver ? 10 : 12,
        background: isOver ? CORES.inkSuave : "transparent",
      }}
    >
      <header style={{ display: "flex", justifyContent: "space-between", alignItems: "center", marginBottom: 8 }}>
        <h2 style={{ ...rotuloStyle, margin: 0, display: "flex", alignItems: "center", gap: 6 }}>
          {titulo}
          <span
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 10,
              fontWeight: 700,
              padding: "1px 6px",
              borderRadius: 8,
              background: contagemAtiva ? corContagem : "transparent",
              color: contagemAtiva ? CORES.papel : CORES.textoMaisClaro,
              border: contagemAtiva ? "none" : `1px solid ${CORES.inkBorda}`,
            }}
          >
            {tarefas.length}
          </span>
        </h2>
        {acaoExtra && tarefas.length > 0 ? (
          <button
            onClick={acaoExtra.onClick}
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 10,
              fontWeight: 600,
              textTransform: "uppercase",
              letterSpacing: "0.02em",
              padding: "2px 7px",
              borderRadius: 3,
              border: `1px solid ${CORES.ambar}`,
              color: CORES.ambar,
              background: "transparent",
            }}
          >
            {acaoExtra.label}
          </button>
        ) : null}
      </header>
      {tarefas.length === 0 ? (
        <p style={{ fontSize: 12, color: CORES.textoMaisClaro, margin: 0 }}>empty</p>
      ) : (
        tarefas.map((t) => (
          <TarefaCard
            key={t.id}
            tarefa={t}
            onComplete={onComplete}
            onAdiar={onAdiar}
            sugestoes={suggestionsByTask[t.id]}
            onDecidirSugestao={onDecidirSugestao}
            onAbrirDetalhe={onAbrirDetalhe}
          />
        ))
      )}
    </section>
  );
}

interface LaneLateralProps {
  lanes: Lanes;
  largura: number;
  onResizeLargura: (deltaX: number) => void;
  altura: number;
  onResizeAltura: (deltaY: number) => void;
  onComplete: (tarefa: TarefaAgenda) => void;
  onAdiar?: (tarefa: TarefaAgenda) => void;
  onPuxarTodosParaHoje: () => void;
  suggestionsByTask: Record<string, Suggestion[]>;
  onDecidirSugestao: (sugestao: Suggestion, aceitar: boolean) => Promise<string | null>;
  onAbrirDetalhe: (id: string) => void;
}

export default function LaneLateral({
  lanes,
  largura,
  onResizeLargura,
  altura,
  onResizeAltura,
  onComplete,
  onAdiar,
  onPuxarTodosParaHoje,
  suggestionsByTask,
  onDecidirSugestao,
  onAbrirDetalhe,
}: LaneLateralProps) {
  return (
    <aside
      style={{
        width: largura,
        height: altura,
        flexShrink: 0,
        marginRight: 10,
        position: "relative",
        background: CORES.ink,
        borderRadius: 4,
        overflow: "hidden",
        display: "flex",
        flexDirection: "column",
      }}
    >
      {/* overflow:hidden above clips the default drag strip (which sits
          half outside the border); offset 0 keeps the whole strip inside. */}
      <ResizeHandle onResize={onResizeLargura} eixo="x" offset={0} />
      <ResizeHandle onResize={onResizeAltura} eixo="y" offset={0} />
      <div
        style={{
          ...rotuloStyle,
          color: CORES.textoMaisClaro,
          padding: "8px 12px",
          borderBottom: `1px solid ${CORES.inkBorda}`,
          flexShrink: 0,
        }}
      >
        Board
      </div>
      <div style={{ flex: 1, minHeight: 0, overflowY: "auto" }}>
        <LaneSection
          titulo="Overdue"
          laneNome="atrasado"
          tarefas={lanes.atrasado}
          destaqueVermelho
          onComplete={onComplete}
          onAdiar={onAdiar}
          acaoExtra={{ label: "pull to today", onClick: onPuxarTodosParaHoje }}
          suggestionsByTask={suggestionsByTask}
          onDecidirSugestao={onDecidirSugestao}
          onAbrirDetalhe={onAbrirDetalhe}
        />
        <LaneSection
          titulo="No date"
          laneNome="semData"
          tarefas={lanes.semData}
          onComplete={onComplete}
          onAdiar={onAdiar}
          suggestionsByTask={suggestionsByTask}
          onDecidirSugestao={onDecidirSugestao}
          onAbrirDetalhe={onAbrirDetalhe}
        />
        {/* Architectural finding (HANDOFF, pending item #2.1): a
            deadline-only task (no plannedFor) due this calendar week, but
            outside the range of days currently on screen (e.g. "Day" mode,
            or after navigating to another week); without this lane it had
            nowhere at all to show up. */}
        <LaneSection
          titulo="This week"
          laneNome="estaSemana"
          tarefas={lanes.estaSemana}
          onComplete={onComplete}
          onAdiar={onAdiar}
          suggestionsByTask={suggestionsByTask}
          onDecidirSugestao={onDecidirSugestao}
          onAbrirDetalhe={onAbrirDetalhe}
        />
        <LaneSection
          titulo="Waiting"
          laneNome="aguardando"
          tarefas={lanes.aguardando}
          onComplete={onComplete}
          onAdiar={onAdiar}
          suggestionsByTask={suggestionsByTask}
          onDecidirSugestao={onDecidirSugestao}
          onAbrirDetalhe={onAbrirDetalhe}
          ultima
        />
      </div>
    </aside>
  );
}
