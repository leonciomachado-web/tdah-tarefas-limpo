"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import Link from "next/link";
import { DndContext, PointerSensor, useSensor, useSensors, type DragEndEvent } from "@dnd-kit/core";
import AgendaColuna from "./components/AgendaColuna";
import LaneLateral from "./components/LaneLateral";
import TarefaDetalhe from "./components/TarefaDetalhe";
import NovoPainel from "./components/NovoPainel";
import { useResizableWidth } from "./components/useResizableWidth";
import { useZoomNivel, NIVEIS_ZOOM } from "./components/useZoomNivel";
import type { AgendaResponse, AlvoDrop, Suggestion, TarefaAgenda } from "./components/agendaTypes";
import {
  corWorkspace,
  deslocarDiaCivil,
  estiloBotao,
  estiloEtiqueta,
  estiloLink,
  formatarData,
  formatarMin,
  parseValorNewTask,
  parseValorNewGoal,
  rotuloKindSugestao,
  descreverValorSugestao,
  CORES,
} from "./components/agendaUtils";
import { todayCivilDate } from "@/lib/today";
import { percentualCarga, corDaCarga } from "@/lib/capacity";
import { parseQuickAdd } from "@/lib/quickAdd";
import { WORKSPACES, isValidWorkspace, type Workspace } from "@/lib/validation";

type Modo = "dia" | "semana";

export default function AgendaPage() {
  const [modo, setModo] = useState<Modo>("semana");
  const [anchor, setAnchor] = useState<string>(() => todayCivilDate());
  const [data, setData] = useState<AgendaResponse | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [selecionados, setSelecionados] = useState<Set<Workspace>>(new Set());
  const [suggestions, setSuggestions] = useState<Suggestion[]>([]);
  const [bandejaAberta, setBandejaAberta] = useState(false);
  const [bandejaNewTaskAberta, setBandejaNewTaskAberta] = useState(false);
  const [bandejaNewGoalAberta, setBandejaNewGoalAberta] = useState(false);
  const [tarefaSelecionadaId, setTarefaSelecionadaId] = useState<string | null>(null);
  const [atualizando, setAtualizando] = useState(false);
  const [novoAberto, setNovoAberto] = useState(false);
  const [avisoCriado, setAvisoCriado] = useState<string | null>(null);
  // Estável: o painel registra o Esc num efeito que depende desta função.
  const fecharNovo = useCallback(() => setNovoAberto(false), []);

  const quickAddRefs = useRef<Record<string, HTMLInputElement | null>>({});

  // Widths/heights adjustable by hand (dragging the edge; see
  // ResizeHandle) and persisted in localStorage by key. Week/Day have their
  // own width because they already had different defaults (190/420) before
  // this manual adjustment existed; height is a single one, shared by both
  // modes (there was no prior distinction to preserve).
  const [larguraLane, ajustarLane] = useResizableWidth("tarefas:larguraLane", 256, 180, 480);
  const [larguraColunaSemana, ajustarColunaSemana] = useResizableWidth("tarefas:larguraColunaSemana", 260, 140, 520);
  const [larguraColunaDia, ajustarColunaDia] = useResizableWidth("tarefas:larguraColunaDia", 420, 250, 800);
  const [alturaLane, ajustarAlturaLane] = useResizableWidth("tarefas:alturaLane", 560, 240, 1400);
  const [alturaColuna, ajustarAlturaColuna] = useResizableWidth("tarefas:alturaColuna", 560, 240, 1400);

  const [nivelZoom, ajustarZoom] = useZoomNivel();

  // Light/dark theme; the inline script in layout.tsx already applied the
  // attribute before paint (avoids a flash); here it just syncs React's
  // state with what's already in the DOM, so the button starts with the
  // right icon.
  const [temaEscuro, setTemaEscuro] = useState(false);
  useEffect(() => {
    setTemaEscuro(document.documentElement.getAttribute("data-tema") === "escuro");
  }, []);
  function alternarTema() {
    setTemaEscuro((atual) => {
      const novo = !atual;
      if (novo) document.documentElement.setAttribute("data-tema", "escuro");
      else document.documentElement.removeAttribute("data-tema");
      window.localStorage.setItem("tarefas:tema", novo ? "escuro" : "claro");
      return novo;
    });
  }

  // External .ics URL (Task 14); minimal config in the header; read/write
  // via app/api/settings/ics (Task 14), consumed by the external event
  // cache in lib/icsCache.ts (Task 13). UI/UX decision 2026-09-23: was a
  // <details> with the "External calendar" label always visible in the
  // toolbar, reserving width all day; now an icon-only toggle whose popover
  // only exists in the DOM while open.
  const [calendarioExternoAberto, setCalendarioExternoAberto] = useState(false);
  const [icsUrlInput, setIcsUrlInput] = useState("");
  useEffect(() => {
    fetch("/api/settings/ics")
      .then((r) => r.json())
      .then((b) => setIcsUrlInput(b.url ?? ""))
      .catch(() => {});
  }, []);

  async function salvarIcsUrl() {
    await fetch("/api/settings/ics", {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ url: icsUrlInput }),
    });
  }

  const { from, to } = useMemo(() => {
    const to = modo === "semana" ? deslocarDiaCivil(anchor, 6) : anchor;
    return { from: anchor, to };
  }, [modo, anchor]);

  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));

  async function refresh() {
    try {
      const res = await fetch(`/api/tasks?view=agenda&from=${from}&to=${to}`);
      if (!res.ok) {
        const body = await res.json().catch(() => null);
        setErro(body?.error ?? "Could not load the agenda.");
        return;
      }
      const body: AgendaResponse = await res.json();
      setData(body);
      setErro(null);
    } catch {
      setErro("Could not load the agenda.");
    }
  }

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [from, to]);

  // Pending suggestions (Task 16); read independently of the agenda route
  // (Task 7 wasn't changed; see `app/api/suggestions/route.ts`). Fetched
  // once on mount and again after any accept/reject; doesn't depend on
  // `from`/`to` because a suggestion can target a task outside the
  // currently shown range (it still only COUNTS in the tray if the target
  // task is visible; see `sugestoesVisiveis` below).
  async function refreshSuggestions() {
    try {
      const res = await fetch(`/api/suggestions?status=pending`);
      if (!res.ok) return;
      const body: { suggestions: Suggestion[] } = await res.json();
      setSuggestions(body.suggestions);
    } catch {
      // silent; worst case, the marker/tray simply don't show up
    }
  }

  useEffect(() => {
    refreshSuggestions();
  }, []);

  // Failed routine job alerts (Task 10); independent read, same pattern as
  // `refreshSuggestions` above: fetch once on mount, silent failure (worst
  // case, the banner simply doesn't show up).
  const [alertasJob, setAlertasJob] = useState<Array<{ jobName: string; scheduledFor: string; detail: string | null }>>([]);

  async function refreshAlertasJob() {
    try {
      const res = await fetch("/api/jobruns?nao-resolvidos=1");
      if (!res.ok) return;
      const body = await res.json();
      setAlertasJob(body.alertas ?? []);
    } catch {
      // silent; worst case, the banner simply doesn't show up
    }
  }

  useEffect(() => {
    refreshAlertasJob();
  }, []);

  // "Open and stalled session" badge in the header (Task 9b, design §6.1);
  // same pattern as refreshAlertasJob above: fetch once on mount, no
  // polling of its own (the agenda doesn't stay open and stalled without
  // attention the way /sessoes can), and 100% silent failure. The agenda
  // is the app's most used page and this badge can NEVER slow it down or
  // break it: the fetch runs outside the render, and any failure (route
  // down, unexpected body, missing transcripts folder) just leaves the
  // count at 0, which is exactly the state where the badge doesn't show up
  // (the "zero draws nothing" rule, brief Step 2).
  const [contagemAbertaParada, setContagemAbertaParada] = useState(0);

  useEffect(() => {
    let cancelado = false;
    // ?resumo=contagem: só o número do selo, não os ~1 MB da lista de sessões.
    fetch("/api/sessoes?resumo=contagem")
      .then((r) => (r.ok ? r.json() : null))
      .then((body: { contagemAbertaParada?: number } | null) => {
        if (cancelado || !body || typeof body.contagemAbertaParada !== "number") return;
        setContagemAbertaParada(body.contagemAbertaParada);
      })
      .catch(() => {
        // silent; worst case, the badge simply doesn't show up (§6.1)
      });
    return () => {
      cancelado = true;
    };
  }, []);

  // Manual refresh button; nothing here reacts on its own to changes made
  // FROM OUTSIDE this tab (another Claude Code session creating/editing a
  // task via MCP), so without this the screen only reflects the database
  // again if something inside the page itself triggers a refresh (drag,
  // complete, accept suggestion, etc.).
  async function handleAtualizar() {
    setAtualizando(true);
    try {
      await Promise.all([refresh(), refreshSuggestions(), refreshAlertasJob()]);
    } finally {
      setAtualizando(false);
    }
  }

  // Keyboard shortcuts (§6.3, minimal scope requested by Task 9; `N` and
  // `Esc` only; ←/→/1..7 navigation is left for a later iteration).
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      const alvo = e.target as HTMLElement | null;
      const emCampo = !!alvo && (alvo.tagName === "INPUT" || alvo.tagName === "TEXTAREA");
      if (e.key === "Escape") {
        if (emCampo) alvo!.blur();
        return;
      }
      if ((e.key === "n" || e.key === "N") && !emCampo) {
        e.preventDefault();
        quickAddRefs.current[todayCivilDate()]?.focus();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  function irAnterior() {
    setAnchor((a) => deslocarDiaCivil(a, modo === "semana" ? -7 : -1));
  }
  function irProximo() {
    setAnchor((a) => deslocarDiaCivil(a, modo === "semana" ? 7 : 1));
  }
  function irHoje() {
    setAnchor(todayCivilDate());
  }
  function toggleWorkspace(w: Workspace) {
    setSelecionados((prev) => {
      const next = new Set(prev);
      if (next.has(w)) next.delete(w);
      else next.add(w);
      return next;
    });
  }

  async function patchTask(id: string, body: Record<string, unknown>) {
    try {
      const res = await fetch(`/api/tasks/${id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      });
      if (!res.ok) {
        const b = await res.json().catch(() => null);
        setErro(b?.error ?? "Could not update the task.");
        return false;
      }
      setErro(null);
      return true;
    } catch {
      setErro("Could not update the task.");
      return false;
    }
  }

  // Problem 1 (ad-hoc task "wire UI to occurrence PATCH"): before this,
  // this handler always sent `{ complete: true }`, which, per the design
  // (§7.1), means "archive the recurring task's RULE forever" (status:
  // done), not "I completed today's occurrence". Clicking "Done" on a
  // recurring card stopped the recurrence from generating new occurrences:
  // destructive and irreversible from the UI.
  //
  // `tarefa.recorrente` (Task 12, `GET view=agenda`) tells the two cases
  // apart: recurring uses the occurrence PATCH that's existed since Task 12
  // (`{ ocorrencia: { date, completed: true } }`, via marcarOcorrencia;
  // only writes to TaskOcorrencia, never touches `status`); a normal task
  // stays exactly as before. `diaData` comes from the caller (AgendaColuna
  // knows `dia.data`; LaneLateral passes nothing, but a recurring task
  // never shows up in the lanes, see `naoRecorrente` in
  // app/api/tasks/route.ts; the fallback to today is just a defense, it
  // shouldn't be exercised in practice).
  async function handleComplete(tarefa: TarefaAgenda, diaData?: string) {
    if (tarefa.recorrente) {
      const date = diaData ?? todayCivilDate();
      if (await patchTask(tarefa.id, { ocorrencia: { date, completed: true } })) await refresh();
      return;
    }
    if (await patchTask(tarefa.id, { complete: true })) await refresh();
  }

  // Postpone (Task 7): always `{ adiar: true }`, no check on
  // `tarefa.recorrente` here; unlike handleComplete above, the
  // recurring/non-recurring distinction lives only on the server (adiarTask,
  // Task 6), on purpose: both cases close the open TimeEntry with
  // `endReason: "adiada"`, and only the non-recurring one also moves
  // `plannedFor` to the next day.
  async function handleAdiar(tarefa: TarefaAgenda) {
    if (await patchTask(tarefa.id, { adiar: true })) await refresh();
  }

  // Used by the details panel (TarefaDetalhe); each field saves itself on
  // edit, so this handler just forwards to the existing PATCH and reloads
  // the agenda to reflect the change on cards/lanes. Doesn't reuse
  // patchTask() (used by handleComplete/handlePuxarTodosParaHoje as a
  // boolean, checked with `if (await patchTask(...))`); TarefaDetalhe needs
  // the real error message to show in the panel, not just success/failure,
  // and changing patchTask's contract would affect everyone who already
  // relies on it returning a boolean.
  async function handleSalvarDetalhe(
    id: string,
    patch: Record<string, unknown>,
  ): Promise<{ ok: boolean; error?: string }> {
    try {
      const res = await fetch(`/api/tasks/${id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch),
      });
      if (!res.ok) {
        const b = await res.json().catch(() => null);
        const mensagem = b?.error ?? "Could not save.";
        setErro(mensagem);
        return { ok: false, error: mensagem };
      }
      setErro(null);
      await refresh();
      return { ok: true };
    } catch {
      const mensagem = "Could not save.";
      setErro(mensagem);
      return { ok: false, error: mensagem };
    }
  }

  // User decision on a Suggestion (Task 16, design §6.7); called both by
  // the inline `⟡ N` marker and by the header tray. Accepting changes the
  // Task's real field (via `acceptSuggestion`, Task 14) and returns the
  // inline confirmation text; rejecting just marks the suggestion as
  // "rejected" (doesn't delete the row, see `lib/suggestions.ts`) and has
  // no confirmation; the suggestion simply disappears from the pending list.
  async function handleDecidirSugestao(sugestao: Suggestion, aceitar: boolean): Promise<string | null> {
    try {
      const res = await fetch(`/api/suggestions/${sugestao.id}`, {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(aceitar ? { accept: true } : { reject: true }),
      });
      if (!res.ok) {
        const b = await res.json().catch(() => null);
        setErro(b?.error ?? "Could not decide the suggestion.");
        return null;
      }
      setErro(null);
      await Promise.all([refresh(), refreshSuggestions()]);
      if (!aceitar) return null;
      // Built from the local suggestion (kind/value already known), not
      // from the API response, which returns the whole updated Task, with
      // no field label. descreverValorSugestao handles kind="breakdown"
      // (value is a JSON array of titles, not a scalar value).
      return `${rotuloKindSugestao(sugestao.kind)} set: ${descreverValorSugestao(sugestao.kind, sugestao.value)}, suggested by AI, accepted now`;
    } catch {
      setErro("Could not decide the suggestion.");
      return null;
    }
  }

  async function handleQuickAdd(texto: string, dataDaColuna: string) {
    // The brief asks for `parseQuickAdd(texto, dataDaColuna)`; the date
    // used as the "today" reference for the parser is the column's OWN
    // date (so `@tomorrow` typed in Friday's column resolves to Saturday,
    // not to the day after the actual today). If the parser doesn't
    // extract `plannedFor`, it falls back to the contextual default: the
    // date of the column where it was typed.
    const parsed = parseQuickAdd(texto, dataDaColuna);
    const workspace: Workspace = parsed.workspace && isValidWorkspace(parsed.workspace) ? parsed.workspace : "pessoal";
    try {
      const res = await fetch("/api/tasks", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          title: parsed.title,
          workspace,
          plannedFor: parsed.plannedFor ?? dataDaColuna,
          deadline: parsed.deadline,
          estimateMin: parsed.estimateMin,
        }),
      });
      if (!res.ok) {
        const b = await res.json().catch(() => null);
        setErro(b?.error ?? "Could not add the task.");
        return;
      }
      setErro(null);
      await refresh();
    } catch {
      setErro("Could not add the task.");
    }
  }

  async function handlePuxarTodosParaHoje() {
    if (!data) return;
    const hoje = todayCivilDate();
    // Uses `lanesFiltradas.atrasado` (the same workspace-filtered list the
    // button itself shows in "Overdue (N)"), NOT `data.lanes.atrasado` (all
    // workspaces). Before, with `#financas` selected showing "Overdue (2)",
    // the click rescheduled ALL overdue tasks from ALL workspaces, not just
    // the 2 visible ones.
    const resultados = await Promise.all(lanesFiltradas.atrasado.map((t) => patchTask(t.id, { plannedFor: hoje })));
    if (resultados.some(Boolean)) await refresh();
  }

  async function handleDragEnd(event: DragEndEvent) {
    const { active, over } = event;
    if (!over || !data) return;
    const task = (active.data.current as { task?: TarefaAgenda } | undefined)?.task;
    const alvo = over.data.current as AlvoDrop | undefined;
    if (!task || !alvo) return;

    if (alvo.tipo === "lane") {
      if (alvo.lane === "semData") {
        if (task.plannedFor === null) return; // already has no date, no-op
        if (await patchTask(task.id, { plannedFor: null })) await refresh();
      }
      // "Overdue" and "Waiting" are structural drop targets (same interface
      // as day columns, §6.1), but Task 9 only defines a mutation for day
      // columns and "No date" (brief, Step 2); dropping there has no
      // effect yet; see Concerns in the report.
      return;
    }

    // alvo.tipo === "dia"
    if (task.plannedFor === alvo.data) return; // dropped on its own column, no-op
    const vizinhos = data.dias
      .find((d) => d.data === alvo.data)
      ?.tarefas.filter((t) => t.id !== task.id && t.status !== "waiting" && !t.plannedTime && t.deadline !== alvo.data) ?? [];
    const novaOrder = vizinhos.length > 0 ? Math.max(...vizinhos.map((t) => t.order)) + 1000 : 1000;
    // Core rule (§6.3): never send `deadline` on a drag between columns;
    // only `plannedFor`/`order` change.
    if (await patchTask(task.id, { plannedFor: alvo.data, order: novaOrder })) await refresh();
  }

  const pool = useMemo(() => {
    if (!data) return [] as TarefaAgenda[];
    const mapa = new Map<string, TarefaAgenda>();
    for (const d of data.dias) for (const t of d.tarefas) mapa.set(t.id, t);
    for (const t of data.lanes.atrasado) mapa.set(t.id, t);
    for (const t of data.lanes.semData) mapa.set(t.id, t);
    for (const t of data.lanes.estaSemana) mapa.set(t.id, t);
    for (const t of data.lanes.aguardando) mapa.set(t.id, t);
    return [...mapa.values()];
  }, [data]);

  function passaFiltro(t: TarefaAgenda): boolean {
    return selecionados.size === 0 || selecionados.has(t.workspace as Workspace);
  }

  function prazosFataisDoDia(diaData: string): TarefaAgenda[] {
    return pool.filter((t) => t.deadline === diaData && t.status !== "waiting" && passaFiltro(t));
  }

  const diasFiltrados = data?.dias.map((d) => ({ ...d, tarefas: d.tarefas.filter(passaFiltro) })) ?? [];
  const lanesFiltradas = data
    ? {
        atrasado: data.lanes.atrasado.filter(passaFiltro),
        semData: data.lanes.semData.filter(passaFiltro),
        estaSemana: data.lanes.estaSemana.filter(passaFiltro),
        aguardando: data.lanes.aguardando.filter(passaFiltro),
      }
    : { atrasado: [], semData: [], estaSemana: [], aguardando: [] };

  // Grouping by taskId for the inline `⟡ N` marker (Task 16); just that,
  // never used to decide where/how a task is rendered. kind="newTask"
  // suggestions have no taskId (no task exists yet); they're left out of
  // this grouping on purpose, they have their own tray (see
  // sugestoesNewTask below).
  const suggestionsByTask = useMemo(() => {
    const mapa: Record<string, Suggestion[]> = {};
    for (const s of suggestions) {
      if (!s.taskId) continue;
      (mapa[s.taskId] ??= []).push(s);
    }
    return mapa;
  }, [suggestions]);

  // NEW task suggestions (kind="newTask", proposed by the email/calendar
  // scanning routine; see HANDOFF 07/08); their own tray in the header,
  // since there's no existing task/card to anchor an inline ⟡ marker to.
  const sugestoesNewTask = useMemo(() => suggestions.filter((s) => s.kind === "newTask"), [suggestions]);

  // NEW goal suggestions (kind="newGoal", proposed by the AI when
  // decomposing a Goal, Goal/Roadmap design §2); same own-tray logic as
  // newTask above: no existing task/card to anchor an inline ⟡ marker to.
  const sugestoesNewGoal = useMemo(() => suggestions.filter((s) => s.kind === "newGoal"), [suggestions]);

  const tarefaPorId = useMemo(() => new Map(pool.map((t) => [t.id, t])), [pool]);
  const tarefaSelecionada = tarefaSelecionadaId ? (tarefaPorId.get(tarefaSelecionadaId) ?? null) : null;

  // Header tray: lists EVERY pending suggestion that targets an existing
  // task (newTask/newGoal have their own trays), whether or not that task is
  // in the current agenda window. Before (13/11/2026) it counted only tasks
  // visible on screen, so the tray said 0 while the Claude mod, which counts
  // all pending, said 3: suggestions on far-off tasks could not be seen or
  // decided anywhere in the app. Kept the name for the JSX below.
  const sugestoesVisiveis = suggestions.filter((s) => s.taskId !== null);

  const totalCarga = data ? data.dias.reduce((s, d) => s + d.cargaMin, 0) : 0;
  const totalCapacidade = data ? data.dias.reduce((s, d) => s + d.capacidadeMin, 0) : 0;
  const totalPercentual = percentualCarga(totalCarga, totalCapacidade);
  const hoje = todayCivilDate();

  return (
    <DndContext sensors={sensors} onDragEnd={handleDragEnd}>
      <main style={{ maxWidth: 1400, margin: "0 auto", padding: "0.75rem 1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
        <h1 style={{ position: "absolute", width: 1, height: 1, overflow: "hidden", clip: "rect(0 0 0 0)" }}>
          Tasks — Agenda
        </h1>
        <header
          style={{
            display: "flex",
            alignItems: "center",
            gap: 14,
            flexWrap: "wrap",
            padding: "10px 0",
            marginBottom: 12,
            borderBottom: `1px solid ${CORES.borda}`,
          }}
        >
          <span
            aria-hidden="true"
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 13,
              fontWeight: 700,
              letterSpacing: "0.08em",
              color: CORES.texto,
            }}
          >
            TASKS
          </span>
          <button onClick={() => { setAvisoCriado(null); setNovoAberto(true); }} style={estiloBotao({ ativo: true })}>
            + New
          </button>
          {avisoCriado ? <span role="status" style={{ fontSize: 12, color: CORES.verde }}>{avisoCriado}</span> : null}

          <div style={{ display: "flex", alignItems: "center", gap: 3 }}>
            <button onClick={irAnterior} aria-label="previous" style={estiloBotao()}>
              ◀
            </button>
            <button onClick={irHoje} style={estiloBotao({ ativo: anchor === hoje })}>
              Today
            </button>
            <button onClick={irProximo} aria-label="next" style={estiloBotao()}>
              ▶
            </button>
          </div>

          <div style={{ display: "flex", border: `1px solid ${CORES.texto}`, borderRadius: 3, overflow: "hidden" }}>
            <button
              onClick={() => setModo("dia")}
              style={{ ...estiloBotao({ ativo: modo === "dia" }), border: "none", borderRadius: 0 }}
            >
              Day
            </button>
            <button
              onClick={() => setModo("semana")}
              style={{
                ...estiloBotao({ ativo: modo === "semana" }),
                border: "none",
                borderRadius: 0,
                borderLeft: `1px solid ${CORES.texto}`,
              }}
            >
              Week
            </button>
          </div>

          <div style={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
            {WORKSPACES.map((w) => (
              <button
                key={w}
                onClick={() => toggleWorkspace(w)}
                style={estiloEtiqueta({ ativo: selecionados.has(w), cor: corWorkspace(w) })}
              >
                {w}
              </button>
            ))}
          </div>

          <div style={{ display: "flex", alignItems: "center", border: `1px solid ${CORES.texto}`, borderRadius: 3, overflow: "hidden" }}>
            <button
              onClick={() => ajustarZoom(-1)}
              disabled={nivelZoom === 0}
              aria-label="decrease font size"
              title="Decrease font size"
              style={{ ...estiloBotao(), border: "none", borderRadius: 0, opacity: nivelZoom === 0 ? 0.4 : 1 }}
            >
              A-
            </button>
            <button
              onClick={() => ajustarZoom(1)}
              disabled={nivelZoom === NIVEIS_ZOOM.length - 1}
              aria-label="increase font size"
              title="Increase font size"
              style={{
                ...estiloBotao(),
                border: "none",
                borderRadius: 0,
                borderLeft: `1px solid ${CORES.texto}`,
                opacity: nivelZoom === NIVEIS_ZOOM.length - 1 ? 0.4 : 1,
              }}
            >
              A+
            </button>
          </div>

          <button
            onClick={alternarTema}
            aria-label={temaEscuro ? "switch to light theme" : "switch to dark theme"}
            title={temaEscuro ? "Light theme" : "Dark theme"}
            style={estiloBotao()}
          >
            {temaEscuro ? "☀" : "☾"}
          </button>

          {/* External .ics URL config (Task 14). UI/UX decision 2026-09-23:
              icon-only toggle instead of a <details> whose "External
              calendar" label sat in the toolbar all day; the popover only
              mounts while open. */}
          <div style={{ position: "relative" }}>
            <button
              onClick={() => setCalendarioExternoAberto((v) => !v)}
              aria-label="External calendar settings"
              title="External calendar (.ics URL)"
              style={estiloBotao({ ativo: calendarioExternoAberto })}
            >
              📅
            </button>
            {calendarioExternoAberto ? (
              <div
                style={{
                  position: "absolute",
                  top: "calc(100% + 4px)",
                  right: 0,
                  zIndex: 10,
                  display: "flex",
                  gap: 6,
                  padding: 6,
                  background: CORES.branco,
                  border: `1px solid ${CORES.texto}`,
                  borderRadius: 3,
                }}
              >
                <input
                  type="text"
                  value={icsUrlInput}
                  onChange={(e) => setIcsUrlInput(e.target.value)}
                  placeholder="Private .ics URL (Google Calendar, etc.)"
                  style={{ width: 280, fontSize: 12 }}
                />
                <button onClick={salvarIcsUrl} style={estiloBotao()}>Save</button>
              </div>
            ) : null}
          </div>

          <button
            onClick={handleAtualizar}
            disabled={atualizando}
            aria-label="refresh tasks"
            title="Reloads tasks and suggestions; use if another Claude session changed something"
            style={estiloBotao()}
          >
            {atualizando ? "refreshing…" : "↻ refresh"}
          </button>

          {/* Tela feita em Rust (rust/tarefas-tela), fora do Next: por isso <a>, e não <Link>. */}
          <a href="/agora" style={estiloLink()}>
            Now
          </a>

          <Link href="/historico" style={estiloLink()}>
            History
          </Link>

          <Link href="/metricas" style={estiloLink()}>
            Metrics
          </Link>

          <Link href="/sessoes" style={estiloLink()}>
            Sessions
          </Link>

          <Link href="/orquestrador" style={estiloLink()}>
            Orchestrator
          </Link>

          <Link href="/roadmap" style={estiloLink()}>
            Roadmap
          </Link>

          <Link href="/email" style={estiloLink()}>
            Email
          </Link>

          {/* "Open and stalled session" badge (Task 9b, design §6.1); only
              exists in the DOM when there's a forgotten window; zero draws
              nothing, not "0", not an empty pill. Amber color (same as the
              `aberta_parada` row in the /sessoes table): a forgotten window
              is a reminder, not an error, hence never red. Text is the
              whole sentence; a bare number in a badge is a riddle. */}
          {contagemAbertaParada > 0 ? (
            <Link
              href="/sessoes"
              style={{ ...estiloEtiqueta({ ativo: true, cor: CORES.ambar }), textDecoration: "none" }}
            >
              {contagemAbertaParada} {contagemAbertaParada === 1 ? "session open and stalled" : "sessions open and stalled"}
            </Link>
          ) : null}

          {/* "AI suggestions" tray (Task 16, design §6.7); sums only pending
              suggestions whose task is visible on screen right now. */}
          <button
            onClick={() => setBandejaAberta((v) => !v)}
            style={estiloEtiqueta({ ativo: sugestoesVisiveis.length > 0, cor: CORES.roxo })}
          >
            ⟡ AI suggestions ({sugestoesVisiveis.length})
          </button>

          {/* Tray of proposed NEW tasks (kind="newTask"); separate from the
              tray above because there's no existing task/card to anchor to
              (see HANDOFF 07/08: this closed the "phantom counter" found
              by the review gate; before, the digest counted this and there
              was nowhere to see or clear it). */}
          <button
            onClick={() => setBandejaNewTaskAberta((v) => !v)}
            style={estiloEtiqueta({ ativo: sugestoesNewTask.length > 0, cor: CORES.roxo })}
          >
            ✚ Proposed tasks ({sugestoesNewTask.length})
          </button>

          {/* Tray of proposed NEW goals (kind="newGoal", Goal/Roadmap design
              §2/§4); same own-tray reason as the tasks one above: no
              existing Goal/card to anchor an inline ⟡ marker to. */}
          <button
            onClick={() => setBandejaNewGoalAberta((v) => !v)}
            style={estiloEtiqueta({ ativo: sugestoesNewGoal.length > 0, cor: CORES.roxo })}
          >
            ◎ Proposed goals ({sugestoesNewGoal.length})
          </button>

          {data ? (
            <span
              style={{
                marginLeft: "auto",
                fontFamily: "var(--font-mono)",
                fontSize: 12,
                color:
                  corDaCarga(totalPercentual) === "vermelho"
                    ? CORES.vermelho
                    : corDaCarga(totalPercentual) === "ambar"
                      ? CORES.ambar
                      : CORES.textoMuted,
              }}
            >
              load for the period: {formatarMin(totalCarga)} / {formatarMin(totalCapacidade)} ({totalPercentual}%)
            </span>
          ) : null}
        </header>

        {erro ? (
          <p
            style={{
              color: CORES.vermelho,
              background: CORES.fundoPrazo,
              border: `1px solid ${CORES.vermelho}`,
              borderRadius: 3,
              padding: "6px 10px",
              fontSize: 13,
              fontWeight: 600,
            }}
          >
            {erro}
          </p>
        ) : null}

        {alertasJob.length > 0 ? (
          <p
            style={{
              color: CORES.ambar,
              background: CORES.fundoPrazo,
              border: `1px solid ${CORES.ambar}`,
              borderRadius: 3,
              padding: "6px 10px",
              fontSize: 13,
              fontWeight: 600,
            }}
          >
            ⚠ {alertasJob.length} routine job(s) with a problem: {alertasJob[0].detail ?? `${alertasJob[0].jobName} (${alertasJob[0].scheduledFor})`}
          </p>
        ) : null}

        {bandejaAberta ? (
          <div
            style={{
              border: `1px solid ${CORES.roxoBordaClara}`,
              borderRadius: 6,
              padding: 10,
              marginBottom: 10,
              background: CORES.roxoFundoClaro,
              fontSize: 13,
            }}
          >
            {sugestoesVisiveis.length === 0 ? (
              <p style={{ margin: 0, color: CORES.textoMuted }}>No pending suggestion.</p>
            ) : (
              sugestoesVisiveis.map((s) => {
                const tarefa = s.taskId ? tarefaPorId.get(s.taskId) : undefined;
                return (
                  <div key={s.id} style={{ marginBottom: 8, paddingBottom: 8, borderBottom: `1px solid ${CORES.roxoDivisor}` }}>
                    <strong>{tarefa?.title ?? s.taskTitle ?? s.taskId}</strong>
                    <div style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.roxoEscuro }}>
                      {rotuloKindSugestao(s.kind)}: {descreverValorSugestao(s.kind, s.value)}
                    </div>
                    <p style={{ margin: "2px 0", color: CORES.textoSecundario }}>{s.rationale}</p>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button onClick={() => handleDecidirSugestao(s, true)} style={estiloBotao({ ativo: true, cor: CORES.roxo })}>
                        Accept
                      </button>
                      <button onClick={() => handleDecidirSugestao(s, false)} style={estiloBotao({ cor: CORES.textoMuted })}>
                        Discard
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        ) : null}

        {bandejaNewTaskAberta ? (
          <div
            style={{
              border: `1px solid ${CORES.roxoBordaClara}`,
              borderRadius: 6,
              padding: 10,
              marginBottom: 10,
              background: CORES.roxoFundoClaro,
              fontSize: 13,
            }}
          >
            {sugestoesNewTask.length === 0 ? (
              <p style={{ margin: 0, color: CORES.textoMuted }}>No pending proposed new task.</p>
            ) : (
              sugestoesNewTask.map((s) => {
                const proposta = parseValorNewTask(s.value);
                return (
                  <div key={s.id} style={{ marginBottom: 8, paddingBottom: 8, borderBottom: `1px solid ${CORES.roxoDivisor}` }}>
                    {proposta ? (
                      <>
                        <strong>{proposta.title}</strong>{" "}
                        <span
                          style={{
                            fontFamily: "var(--font-mono)",
                            fontSize: 11,
                            color: corWorkspace(proposta.workspace),
                          }}
                        >
                          #{proposta.workspace}
                        </span>
                        {proposta.plannedFor ? (
                          <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoMuted }}>
                            {" "}
                            @{formatarData(proposta.plannedFor)}
                          </span>
                        ) : null}
                        {proposta.deadline ? (
                          <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.vermelho }}>
                            {" "}
                            !{formatarData(proposta.deadline)}
                          </span>
                        ) : null}
                        {proposta.description ? (
                          <p style={{ margin: "2px 0", color: CORES.textoSecundario }}>{proposta.description}</p>
                        ) : null}
                      </>
                    ) : (
                      // malformed value; shouldn't happen (only proposeNewTask
                      // itself writes this kind), but the UI must never break
                      // because of bad data in the database.
                      <strong style={{ color: CORES.vermelho }}>Proposal with invalid data ({s.id})</strong>
                    )}
                    <p style={{ margin: "2px 0", color: CORES.textoSecundario, fontStyle: "italic" }}>{s.rationale}</p>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button onClick={() => handleDecidirSugestao(s, true)} style={estiloBotao({ ativo: true, cor: CORES.roxo })}>
                        Accept (creates the task)
                      </button>
                      <button onClick={() => handleDecidirSugestao(s, false)} style={estiloBotao({ cor: CORES.textoMuted })}>
                        Discard
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        ) : null}

        {bandejaNewGoalAberta ? (
          <div
            style={{
              border: `1px solid ${CORES.roxoBordaClara}`,
              borderRadius: 6,
              padding: 10,
              marginBottom: 10,
              background: CORES.roxoFundoClaro,
              fontSize: 13,
            }}
          >
            {sugestoesNewGoal.length === 0 ? (
              <p style={{ margin: 0, color: CORES.textoMuted }}>No pending proposed new goal.</p>
            ) : (
              sugestoesNewGoal.map((s) => {
                const proposta = parseValorNewGoal(s.value);
                return (
                  <div key={s.id} style={{ marginBottom: 8, paddingBottom: 8, borderBottom: `1px solid ${CORES.roxoDivisor}` }}>
                    {proposta ? (
                      <>
                        <strong>{proposta.title}</strong>
                        {proposta.description ? (
                          <p style={{ margin: "2px 0", color: CORES.textoSecundario }}>{proposta.description}</p>
                        ) : null}
                      </>
                    ) : (
                      // malformed value; shouldn't happen (only proposeNewGoal
                      // itself writes this kind), but the UI must never break
                      // because of bad data in the database.
                      <strong style={{ color: CORES.vermelho }}>Proposal with invalid data ({s.id})</strong>
                    )}
                    <p style={{ margin: "2px 0", color: CORES.textoSecundario, fontStyle: "italic" }}>{s.rationale}</p>
                    <div style={{ display: "flex", gap: 6 }}>
                      <button onClick={() => handleDecidirSugestao(s, true)} style={estiloBotao({ ativo: true, cor: CORES.roxo })}>
                        Accept (creates the goal)
                      </button>
                      <button onClick={() => handleDecidirSugestao(s, false)} style={estiloBotao({ cor: CORES.textoMuted })}>
                        Discard
                      </button>
                    </div>
                  </div>
                );
              })
            )}
          </div>
        ) : null}

        <div style={{ display: "flex", alignItems: "flex-start" }}>
          <LaneLateral
            lanes={lanesFiltradas}
            largura={larguraLane}
            onResizeLargura={ajustarLane}
            altura={alturaLane}
            onResizeAltura={ajustarAlturaLane}
            onComplete={handleComplete}
            onAdiar={handleAdiar}
            onPuxarTodosParaHoje={handlePuxarTodosParaHoje}
            suggestionsByTask={suggestionsByTask}
            onDecidirSugestao={handleDecidirSugestao}
            onAbrirDetalhe={setTarefaSelecionadaId}
          />

          <div style={{ display: "flex", gap: 8, overflowX: "auto", paddingBottom: 8 }}>
            {diasFiltrados.map((d) => (
              <AgendaColuna
                key={d.data}
                dia={d}
                prazosFatais={prazosFataisDoDia(d.data)}
                destacarHoje={d.data === hoje}
                largura={modo === "dia" ? larguraColunaDia : larguraColunaSemana}
                onResizeLargura={modo === "dia" ? ajustarColunaDia : ajustarColunaSemana}
                altura={alturaColuna}
                onResizeAltura={ajustarAlturaColuna}
                onComplete={handleComplete}
                onAdiar={handleAdiar}
                somenteLeitura={modo === "semana"}
                onQuickAdd={handleQuickAdd}
                quickAddRef={(el) => {
                  quickAddRefs.current[d.data] = el;
                }}
                suggestionsByTask={suggestionsByTask}
                onDecidirSugestao={handleDecidirSugestao}
                onAbrirDetalhe={setTarefaSelecionadaId}
              />
            ))}
          </div>
        </div>

        {!data && !erro ? <p>Loading…</p> : null}

        {tarefaSelecionada ? (
          <TarefaDetalhe
            tarefa={tarefaSelecionada}
            todasTarefas={pool}
            onClose={() => setTarefaSelecionadaId(null)}
            onSave={handleSalvarDetalhe}
            onAbrirDetalhe={setTarefaSelecionadaId}
          />
        ) : null}
        {novoAberto ? (
          <NovoPainel
            onClose={fecharNovo}
            onCriado={(aviso) => {
              setAvisoCriado(aviso);
              // refresh() lê from/to do render atual.
              refresh();
            }}
          />
        ) : null}
      </main>
    </DndContext>
  );
}
