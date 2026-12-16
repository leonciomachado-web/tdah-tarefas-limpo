"use client";

import type { Ref } from "react";
import { useDroppable } from "@dnd-kit/core";
import TarefaCard from "./TarefaCard";
import QuickAdd from "./QuickAdd";
import ResizeHandle from "./ResizeHandle";
import type { DiaAgenda, Suggestion, TarefaAgenda } from "./agendaTypes";
import { formatarData, formatarMin, CORES } from "./agendaUtils";

const COR_BARRA: Record<DiaAgenda["cor"], string> = {
  verde: CORES.verde,
  ambar: CORES.ambar,
  vermelho: CORES.vermelho,
};

interface AgendaColunaProps {
  dia: DiaAgenda;
  // Tasks whose `deadline` falls on this day (computed by the page, needs
  // the combined pool of all visible days/lanes, see comment in page.tsx)
  // and rendered here as a non-draggable flag.
  prazosFatais: TarefaAgenda[];
  destacarHoje?: boolean;
  largura: number;
  onResizeLargura: (deltaX: number) => void;
  altura: number;
  onResizeAltura: (deltaY: number) => void;
  // Receives the whole task + THIS day's date (`dia.data`, already
  // available here); page.tsx (handleComplete) uses `dia.data` as the
  // PATCH's `date` (`{ ocorrencia: {...} }`) when the task is recurring.
  // See Problem 1 of the ad-hoc task "wire UI to occurrence PATCH".
  onComplete: (tarefa: TarefaAgenda, diaData: string) => void;
  // Snooze (Task 7) doesn't need `diaData`; unlike `onComplete` (a
  // recurring occurrence needs to know WHICH day to complete), the server
  // (adiarTask) decides the effect on its own by looking only at
  // `tarefa.recorrente`, so the signature is already ready to pass
  // straight through to TarefaCard.
  onAdiar?: (tarefa: TarefaAgenda) => void;
  // Week mode (UI/UX decision, 2026-09): columns are too narrow for the
  // Executada/Adiar button text, which was truncating. Instead of shrinking
  // the text, Week mode drops those two actions entirely (still draggable,
  // still shows suggestions/QuickAdd); acting on a task goes back to Day
  // mode. Day mode is unaffected (omitted/false).
  somenteLeitura?: boolean;
  onQuickAdd: (texto: string, dataDaColuna: string) => void;
  quickAddRef?: Ref<HTMLInputElement>;
  // Pending suggestions grouped by `taskId` (Task 16); passed to
  // TarefaCard only for the `⟡ N` marker; never influences the
  // fluxoDoDia/comHora/prazosFatais grouping above, which keeps looking
  // only at the tasks' own `plannedTime`/`deadline`.
  suggestionsByTask: Record<string, Suggestion[]>;
  onDecidirSugestao: (sugestao: Suggestion, aceitar: boolean) => Promise<string | null>;
  onAbrirDetalhe: (id: string) => void;
}

export default function AgendaColuna({
  dia,
  prazosFatais,
  destacarHoje = false,
  largura,
  onResizeLargura,
  altura,
  onResizeAltura,
  onComplete,
  onAdiar,
  somenteLeitura = false,
  onQuickAdd,
  quickAddRef,
  suggestionsByTask,
  onDecidirSugestao,
  onAbrirDetalhe,
}: AgendaColunaProps) {
  const { setNodeRef, isOver } = useDroppable({
    id: `dia:${dia.data}`,
    data: { tipo: "dia", data: dia.data },
  });

  // TarefaCard only knows the task, not the day it's being rendered on (the
  // same card, if recurring, shows up on different days over time); this
  // column is the one that knows `dia.data`, so it closes over it here.
  function completar(tarefa: TarefaAgenda) {
    onComplete(tarefa, dia.data);
  }
  const onCompleteCard = somenteLeitura ? undefined : completar;
  const onAdiarCard = somenteLeitura ? undefined : onAdiar;

  // Tasks with status "waiting" belong to the "Waiting" lane (§6.1:
  // "visible, outside capacity"); filtered here only for presentation; the
  // API (Task 7, already reviewed) includes them in `dia.tarefas` whenever
  // `plannedFor` matches, and that isn't changed here.
  const ativas = dia.tarefas.filter((t) => t.status !== "waiting");

  // A task with `deadline === dia.data` AND `plannedFor === dia.data`
  // (deadline and plan on the SAME day) is excluded from
  // `comHora`/`fluxoDoDia` below (de-dup, Task 9) and only survives in
  // `prazosFatais`. Without this distinction it fell into the
  // `arrastavel={false}` branch with no checkbox/drag/suggestions; a task
  // planned for today became fully non-interactive just because it ALSO
  // had a deadline today. We split the two cases: overlap (plannedFor is
  // also today) renders the same as comHora/fluxoDoDia (same interactive
  // props); a "pure" deadline (no plan for today) stays the usual
  // read-only flag.
  const prazosSobrepostos = prazosFatais.filter((t) => t.plannedFor === dia.data);
  const prazosPuros = prazosFatais.filter((t) => t.plannedFor !== dia.data);
  const comHora = [...ativas]
    .filter((t) => t.plannedTime)
    .filter((t) => t.deadline !== dia.data)
    .sort((a, b) => (a.plannedTime! < b.plannedTime! ? -1 : a.plannedTime! > b.plannedTime! ? 1 : 0));
  // Excludes same-day deadline from the regular list, to avoid duplicating
  // the row (it already shows up flagged in `prazosFatais`).
  const fluxoDoDia = ativas
    .filter((t) => !t.plannedTime)
    .filter((t) => t.deadline !== dia.data)
    .sort((a, b) => a.order - b.order);

  return (
    <div
      ref={setNodeRef}
      style={{
        width: largura,
        height: altura,
        flexShrink: 0,
        position: "relative",
        border: destacarHoje ? `1.5px solid ${CORES.texto}` : `1px solid ${CORES.borda}`,
        borderRadius: 4,
        padding: 8,
        background: isOver ? CORES.azulFundoClaro : CORES.branco,
        display: "flex",
        flexDirection: "column",
      }}
    >
      <ResizeHandle onResize={onResizeLargura} eixo="x" />
      <ResizeHandle onResize={onResizeAltura} eixo="y" />
      <header style={{ marginBottom: 8 }}>
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline" }}>
          <h2
            style={{
              margin: 0,
              fontFamily: "var(--font-mono)",
              fontSize: 12,
              fontWeight: 700,
              letterSpacing: "0.04em",
              textTransform: "uppercase",
              color: CORES.texto,
            }}
          >
            {formatarData(dia.data)}
            {destacarHoje ? (
              <span style={{ marginLeft: 6, color: CORES.ambar }}>· today</span>
            ) : null}
          </h2>
          <span
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 11,
              color: dia.percentual > 95 ? CORES.vermelho : CORES.textoMuted,
            }}
          >
            {formatarMin(dia.cargaMin)}/{formatarMin(dia.capacidadeMin)}
            {dia.percentual > 95 ? " !" : ""}
          </span>
        </div>
        <div style={{ height: 4, borderRadius: 2, background: CORES.borda, marginTop: 5, overflow: "hidden" }}>
          <div
            style={{
              height: "100%",
              width: `${Math.min(dia.percentual, 100)}%`,
              background: COR_BARRA[dia.cor],
            }}
          />
        </div>
      </header>

      {prazosFatais.length > 0 ? (
        <div style={{ marginBottom: 6 }}>
          {prazosPuros.map((t) => (
            <TarefaCard
              key={`prazo-${t.id}`}
              tarefa={t}
              arrastavel={false}
              destacarPrazo
              onComplete={onCompleteCard}
              onAdiar={onAdiarCard}
              onAbrirDetalhe={onAbrirDetalhe}
            />
          ))}
          {prazosSobrepostos.map((t) => (
            <TarefaCard
              key={`prazo-${t.id}`}
              tarefa={t}
              destacarPrazo
              onComplete={onCompleteCard}
              onAdiar={onAdiarCard}
              sugestoes={suggestionsByTask[t.id]}
              onDecidirSugestao={onDecidirSugestao}
              onAbrirDetalhe={onAbrirDetalhe}
            />
          ))}
        </div>
      ) : null}

      {comHora.length > 0 ? (
        <div style={{ marginBottom: 6 }}>
          {comHora.map((t) => (
            <TarefaCard
              key={t.id}
              tarefa={t}
              onComplete={onCompleteCard}
              onAdiar={onAdiarCard}
              sugestoes={suggestionsByTask[t.id]}
              onDecidirSugestao={onDecidirSugestao}
              onAbrirDetalhe={onAbrirDetalhe}
            />
          ))}
        </div>
      ) : null}

      <div style={{ flex: 1, minHeight: 0, overflowY: "auto" }}>
        {fluxoDoDia.map((t) => (
          <TarefaCard
            key={t.id}
            tarefa={t}
            onComplete={onCompleteCard}
            onAdiar={onAdiarCard}
            sugestoes={suggestionsByTask[t.id]}
            onDecidirSugestao={onDecidirSugestao}
            onAbrirDetalhe={onAbrirDetalhe}
          />
        ))}
      </div>

      <QuickAdd ref={quickAddRef} onSubmit={(texto) => onQuickAdd(texto, dia.data)} />
    </div>
  );
}
