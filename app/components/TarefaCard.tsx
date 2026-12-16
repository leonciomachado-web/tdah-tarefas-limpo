"use client";

import { useDraggable } from "@dnd-kit/core";
import { useState, type CSSProperties } from "react";
import type { Suggestion, TarefaAgenda } from "./agendaTypes";
import { corWorkspace, estiloBotao, rotuloKindSugestao, descreverValorSugestao, CORES } from "./agendaUtils";
import IconePasta from "./IconePasta";
import IconeTerminal from "./IconeTerminal";
import { abrirPasta } from "./abrirPasta";
import { abrirClaude } from "./abrirClaude";

interface TarefaCardProps {
  tarefa: TarefaAgenda;
  // Fatal deadlines (design §6.1/§6.3) are a little flag, NOT draggable;
  // it's the plan line itself (if it exists on another day) that moves.
  arrastavel?: boolean;
  // Receives the whole task (not just the id); the caller (AgendaColuna/
  // LaneLateral) decides, by looking at `tarefa.recorrente`, whether the
  // completion PATCH is `{ ocorrencia: {...} }` (just today's occurrence) or
  // `{ complete: true }` (archives the rule); see handleComplete in page.tsx.
  onComplete?: (tarefa: TarefaAgenda) => void;
  // Postpone (Task 7, design §9.9 / phase 3 "time tracking"): always
  // `{ adiar: true }`; the server (adiarTask, Task 6) decides on its own, by
  // looking at `tarefa.recorrente`, whether besides closing the open
  // TimeEntry it also moves `plannedFor` to the next day (non-recurring) or
  // just stops the timer (recurring, the rule keeps applying to the next
  // days). The UI doesn't replicate that distinction; that's why the button
  // shows up in both cases.
  onAdiar?: (tarefa: TarefaAgenda) => void;
  destacarPrazo?: boolean;
  // PENDING suggestions for this task (Task 16, design §6.7). Core rule: the
  // task row doesn't change AT ALL because of this; only the `⟡ N` marker
  // shows up next to the title. Nothing here touches `style`/position/drag.
  sugestoes?: Suggestion[];
  onDecidirSugestao?: (sugestao: Suggestion, aceitar: boolean) => Promise<string | null>;
  onAbrirDetalhe?: (id: string) => void;
}

export default function TarefaCard({
  tarefa,
  arrastavel = true,
  onComplete,
  onAdiar,
  destacarPrazo = false,
  sugestoes = [],
  onDecidirSugestao,
  onAbrirDetalhe,
}: TarefaCardProps) {
  // Problem 2/3 (ad-hoc task "link UI to the occurrence PATCH"): a recurring
  // task should never have `plannedFor` set (design §3.1/§7.1); dragging it
  // to another day would violate that invariant for no reason the user would
  // understand (it reappears on its due days regardless). An external event
  // (`externo:true`) isn't a real Task in the database; there's nothing to
  // move. Both conditions disable dragging independently of the `arrastavel`
  // received from the caller (which today is only `false` for a pure fatal
  // deadline).
  const podeArrastar = arrastavel && !tarefa.recorrente && !tarefa.frequency && !tarefa.externo;

  const { attributes, listeners, setNodeRef, transform, isDragging } = useDraggable({
    id: tarefa.id,
    data: { task: tarefa },
    disabled: !podeArrastar,
  });

  const [expandido, setExpandido] = useState(false);
  const [confirmacao, setConfirmacao] = useState<string | null>(null);
  const [emAndamento, setEmAndamento] = useState<string | null>(null);
  const [erroPasta, setErroPasta] = useState<string | null>(null);
  // Finding from the review of the duplicate-session warning mini-task:
  // without this, two quick clicks on the same button (the real incident
  // that motivated the feature) both arrive before the first POST's
  // response, both read "0 open sessions", and both open a window. The
  // warning already covers two clicks a few seconds apart; this covers the
  // faster version of the same incident. Same pattern already used in
  // TarefaDetalhe.tsx.
  const [abrindoClaude, setAbrindoClaude] = useState(false);

  async function handleAbrirPasta(e: React.MouseEvent) {
    e.stopPropagation();
    if (!tarefa.sourcePath) return;
    const resultado = await abrirPasta(tarefa.id);
    if (!resultado.ok) {
      setErroPasta(resultado.error ?? "could not open the folder");
      setTimeout(() => setErroPasta(null), 6000);
    }
  }

  async function handleAbrirClaude(e: React.MouseEvent) {
    e.stopPropagation();
    if (!tarefa.sourcePath || abrindoClaude) return;
    setAbrindoClaude(true);
    try {
      const resultado = await abrirClaude(tarefa.id);
      if (!resultado.ok) {
        setErroPasta(resultado.error ?? "could not open Claude Code");
        setTimeout(() => setErroPasta(null), 6000);
      }
    } finally {
      setAbrindoClaude(false);
    }
  }

  const style: CSSProperties = {
    display: "flex",
    alignItems: "center",
    gap: 6,
    padding: "4px 6px",
    borderLeft: `3px solid ${corWorkspace(tarefa.workspace)}`,
    background: destacarPrazo ? CORES.fundoPrazo : CORES.branco,
    borderRadius: 4,
    fontSize: 13,
    opacity: isDragging ? 0.4 : 1,
    cursor: podeArrastar ? "grab" : "default",
    transform: transform ? `translate3d(${transform.x}px, ${transform.y}px, 0)` : undefined,
    boxShadow: isDragging ? "0 2px 8px rgba(0,0,0,0.15)" : undefined,
    position: isDragging ? "relative" : undefined,
    zIndex: isDragging ? 10 : undefined,
    touchAction: "none",
  };

  async function decidir(sugestao: Suggestion, aceitar: boolean) {
    if (!onDecidirSugestao || emAndamento) return;
    setEmAndamento(sugestao.id);
    try {
      const mensagem = await onDecidirSugestao(sugestao, aceitar);
      if (aceitar && mensagem) {
        setConfirmacao(mensagem);
        setTimeout(() => setConfirmacao(null), 6000);
      }
    } finally {
      setEmAndamento(null);
    }
  }

  return (
    <div style={{ marginBottom: 4 }}>
      <div
        ref={setNodeRef}
        style={style}
        // Problem 3: an external event isn't a real Task in the database;
        // there's no detail panel to open (TarefaDetalhe/handleSalvarDetalhe
        // would PATCH a synthetic "externo:..." id that doesn't exist in the
        // Task table). Suppresses opening the panel in that case.
        onClick={() => {
          if (!tarefa.externo) onAbrirDetalhe?.(tarefa.id);
        }}
        {...(podeArrastar ? attributes : {})}
        {...(podeArrastar ? listeners : {})}
      >
        {destacarPrazo ? (
          <span
            title={`fatal deadline: ${tarefa.deadline ?? ""}`}
            aria-label="fatal deadline"
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 9,
              fontWeight: 700,
              letterSpacing: "0.03em",
              color: CORES.vermelho,
              border: `1px solid ${CORES.vermelho}`,
              borderRadius: 2,
              padding: "0 3px",
              flexShrink: 0,
            }}
          >
            DEADLINE
          </span>
        ) : null}
        {onComplete && !tarefa.externo ? (
          <button
            onClick={(e) => {
              e.stopPropagation();
              onComplete(tarefa);
            }}
            onPointerDown={(e) => e.stopPropagation()}
            title="mark as done"
            aria-label={`mark ${tarefa.title} as done`}
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 12,
              fontWeight: 700,
              lineHeight: 1,
              padding: "3px 5px",
              borderRadius: 3,
              border: `1px solid ${CORES.verde}`,
              color: CORES.verde,
              flexShrink: 0,
            }}
          >
            ✓
          </button>
        ) : null}
        {onAdiar && !tarefa.externo ? (
          <button
            onClick={(e) => {
              e.stopPropagation();
              onAdiar(tarefa);
            }}
            onPointerDown={(e) => e.stopPropagation()}
            title="postpone to the next day (stops the timer)"
            aria-label="postpone to the next day (stops the timer)"
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 12,
              fontWeight: 700,
              lineHeight: 1,
              padding: "3px 5px",
              borderRadius: 3,
              border: `1px solid ${CORES.ambar}`,
              color: CORES.ambar,
              flexShrink: 0,
            }}
          >
            →
          </button>
        ) : null}
        {tarefa.plannedTime ? (
          <small style={{ fontFamily: "var(--font-mono)", color: CORES.textoSecundario }}>{tarefa.plannedTime}</small>
        ) : null}
        <span style={{ flex: 1, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{tarefa.title}</span>
        {sugestoes.length > 0 ? (
          <button
            onClick={(e) => {
              e.stopPropagation();
              setExpandido((v) => !v);
            }}
            onPointerDown={(e) => e.stopPropagation()}
            title={`${sugestoes.length} pending AI suggestion(s)`}
            aria-label="pending AI suggestions"
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 11,
              fontWeight: 700,
              padding: 0,
              color: CORES.roxo,
            }}
          >
            ⟡ {sugestoes.length}
          </button>
        ) : null}
        {tarefa.sourcePath ? (
          <button
            onClick={handleAbrirPasta}
            onPointerDown={(e) => e.stopPropagation()}
            title={`open folder: ${tarefa.sourcePath}`}
            aria-label="open task folder"
            style={{ padding: 0, color: CORES.textoMuted, flexShrink: 0, display: "flex" }}
          >
            <IconePasta />
          </button>
        ) : null}
        {tarefa.sourcePath ? (
          <button
            onClick={handleAbrirClaude}
            onPointerDown={(e) => e.stopPropagation()}
            disabled={abrindoClaude}
            title="resume in Claude Code (new session, from the handoff)"
            aria-label="resume in Claude Code"
            style={{ padding: 0, color: CORES.textoMuted, flexShrink: 0, display: "flex" }}
          >
            <IconeTerminal />
          </button>
        ) : null}
        <small style={{ fontFamily: "var(--font-mono)", color: CORES.textoSecundario, fontSize: 12 }}>
          {tarefa.estimateMin ?? 30}m
        </small>
      </div>

      {confirmacao ? (
        <div style={{ fontSize: 11, color: CORES.verde, padding: "2px 6px" }}>{confirmacao}</div>
      ) : null}
      {erroPasta ? (
        <div style={{ fontSize: 11, color: CORES.vermelho, padding: "2px 6px" }}>{erroPasta}</div>
      ) : null}

      {expandido && sugestoes.length > 0 ? (
        <div
          style={{
            border: `1px solid ${CORES.roxoBordaClara}`,
            borderRadius: 4,
            padding: 6,
            background: CORES.roxoFundoClaro,
            fontSize: 12,
          }}
        >
          {sugestoes.map((s) => (
            <div key={s.id} style={{ marginBottom: 6 }}>
              <div style={{ fontFamily: "var(--font-mono)", fontWeight: 600, color: CORES.roxoEscuro }}>
                {rotuloKindSugestao(s.kind)}: {descreverValorSugestao(s.kind, s.value)}
              </div>
              <p style={{ margin: "2px 0", color: CORES.textoSecundario }}>{s.rationale}</p>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  disabled={emAndamento === s.id}
                  onClick={() => decidir(s, true)}
                  style={estiloBotao({ ativo: true, cor: CORES.roxo })}
                >
                  Accept
                </button>
                <button
                  disabled={emAndamento === s.id}
                  onClick={() => decidir(s, false)}
                  style={estiloBotao({ cor: CORES.textoMuted })}
                >
                  Discard
                </button>
              </div>
            </div>
          ))}
        </div>
      ) : null}
    </div>
  );
}
