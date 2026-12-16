// Pure, UI-only agenda utilities. Deliberately separate from lib/today.ts
// and lib/capacity.ts (the domain layer, tested and already reviewed in
// earlier tasks); nothing here is reused outside app/components.

import type { CSSProperties } from "react";
import { WORKSPACES_CONFIG } from "@/lib/config";
import type { ValorNewTask, ValorNewGoal } from "./agendaTypes";

// Named palette, "operations panel" identity (design pass from 07/30 via
// the frontend-design skill): the agenda exists to show deadline/load in a
// legible way under pressure, the same function as a schedule board; hence
// the dark panel in the side lane (§ the one "signature" element, see
// LaneLateral.tsx) and the numbers in Plex Mono across the rest of the UI.
// Purple stays 100% reserved for AI signaling (⟡ marker, suggestion tray);
// no other element uses that tone, so "if it's purple, it's the AI
// talking." Import in any app/ component, never in lib/. Values are
// `var(--cor-*)`, defined in app/globals.css for light theme (`:root`) and
// dark theme (`:root[data-tema="escuro"]`); switching themes (see
// ThemeToggle/layout.tsx) only changes the attribute on `<html>`; no
// component using `CORES.x` needs to know which theme is active.
export const CORES = {
  roxo: "var(--cor-roxo)",
  roxoEscuro: "var(--cor-roxo-escuro)",
  roxoBordaClara: "var(--cor-roxo-borda-clara)",
  roxoFundoClaro: "var(--cor-roxo-fundo-claro)",
  roxoDivisor: "var(--cor-roxo-divisor)",

  vermelho: "var(--cor-vermelho)", // overdue / hard deadline; "rust", a schedule-board red, not a form-error red
  verde: "var(--cor-verde)", // completed / within load
  ambar: "var(--cor-ambar)", // high load / attention
  azul: "var(--cor-azul)", // only the "musica" workspace's identity; desaturated to fit the warm palette
  azulFundoClaro: "var(--cor-azul-fundo-claro)", // "landing zone" background while dragging a task (pale amber tone, not blue)
  rosa: "var(--cor-rosa)",
  esmeralda: "var(--cor-esmeralda)",

  texto: "var(--cor-texto)",
  textoSecundario: "var(--cor-texto-secundario)",
  textoMuted: "var(--cor-texto-muted)",
  textoMaisClaro: "var(--cor-texto-mais-claro)",
  borda: "var(--cor-borda)",
  fundoNeutro: "var(--cor-fundo-neutro)",
  branco: "var(--cor-branco)",
  fundoPrazo: "var(--cor-fundo-prazo)",

  // Dark panel of the side lane (Overdue/No date/Waiting); the only place
  // with a dark background in the UI under the light theme, on purpose
  // (see comment above). Under the dark theme it stays darker than the
  // rest of the page (see globals.css), to keep standing out as a panel.
  ink: "var(--cor-ink)",
  inkSuave: "var(--cor-ink-suave)",
  inkBorda: "var(--cor-ink-borda)",
  // Always light under both themes; it's the text/label on top of the ink
  // board, which is already dark on its own (don't confuse with
  // fundoPagina, below).
  papel: "var(--cor-papel)",
  // Background of the whole <body>; this one DOES invert between themes.
  // A separate key from `papel` because the two happened to coincide under
  // the light theme (same hex), but they're different concepts: one is
  // "text on top of the dark board" (fixed), the other is "page
  // background" (varies with the theme).
  fundoPagina: "var(--cor-fundo-pagina)",
} as const;

// Action button (◀▶ nav, Day/Week, "pull all", Accept/Discard): small
// caps in Plex Mono, near-square corners. Deliberately different from
// `estiloEtiqueta`'s shape (pill); the two used to be a native <button>
// with no styling and were indistinguishable from a tag/value.
export function estiloBotao(opts?: { ativo?: boolean; cor?: string }): CSSProperties {
  const cor = opts?.cor ?? CORES.texto;
  const ativo = opts?.ativo ?? false;
  return {
    fontFamily: "var(--font-mono)",
    fontSize: 11,
    fontWeight: 600,
    letterSpacing: "0.03em",
    textTransform: "uppercase",
    padding: "4px 10px",
    borderRadius: 3,
    border: `1px solid ${cor}`,
    background: ativo ? cor : "transparent",
    color: ativo ? CORES.branco : cor,
  };
}

// Navigation link between pages (History, Metrics, Sessions, Roadmap):
// same typography as estiloBotao (mono, small caps; the header's visual
// family), but no border or fill, with an underline. These links used to
// use estiloBotao and were indistinguishable from a real action ("Today",
// "↻ refresh"); the shape now signals "this takes you somewhere else,"
// not "this does something here."
export function estiloLink(): CSSProperties {
  return {
    fontFamily: "var(--font-mono)",
    fontSize: 11,
    fontWeight: 600,
    letterSpacing: "0.03em",
    textTransform: "uppercase",
    padding: "4px 2px",
    color: CORES.textoSecundario,
    textDecoration: "underline",
    textUnderlineOffset: "3px",
  };
}

// Pill-shaped tag: workspace, lane count, suggestion marker. Round on
// purpose; signals "this is a value/tag," never an action.
export function estiloEtiqueta(opts?: { ativo?: boolean; cor?: string }): CSSProperties {
  const cor = opts?.cor ?? CORES.texto;
  const ativo = opts?.ativo ?? false;
  return {
    fontFamily: "var(--font-mono)",
    fontSize: 11,
    fontWeight: 600,
    padding: "2px 9px",
    borderRadius: 10,
    border: `1px solid ${cor}`,
    background: ativo ? cor : CORES.branco,
    color: ativo ? CORES.branco : cor,
  };
}

// Derived from WORKSPACES_CONFIG (lib/config.ts); the single source for
// the list of workspaces and each one's color. This list used to be
// duplicated here AND in lib/validation.ts, with a real risk of drifting
// apart; now it's a direct copy.
const CORES_WORKSPACE: Record<string, string> = Object.fromEntries(
  WORKSPACES_CONFIG.map((w) => [w.id, w.cor]),
);

export function corWorkspace(workspace: string): string {
  return CORES_WORKSPACE[workspace] ?? CORES.textoMaisClaro;
}

const DIAS_SEMANA = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

export function formatarData(data: string): string {
  const d = new Date(`${data}T12:00:00`);
  const dd = String(d.getDate()).padStart(2, "0");
  const mm = String(d.getMonth() + 1).padStart(2, "0");
  return `${DIAS_SEMANA[d.getDay()]} ${dd}/${mm}`;
}

// Always "XhYY" (never switches to "XXmin" when h=0, and never omits the
// minutes when m=0); finding from the 07/30 design audit: the unit
// switching between columns ("2h45" vs "1h" vs "45min" vs "0min") read as
// inconsistent at a glance, even though it was internally correct.
export function formatarMin(min: number): string {
  const h = Math.floor(min / 60);
  const m = min % 60;
  return `${h}h${String(m).padStart(2, "0")}`;
}

// Shifts a calendar date (YYYY-MM-DD) by `delta` days (positive or
// negative). Local getters, not `toISOString()`; same reason documented in
// lib/bucket.ts (endOfWeek) and lib/today.ts (proximoDiaCivil): UTC can
// push the date to the wrong day depending on the process's timezone.
export function deslocarDiaCivil(data: string, delta: number): string {
  const d = new Date(`${data}T00:00:00`);
  d.setDate(d.getDate() + delta);
  const ano = d.getFullYear();
  const mes = String(d.getMonth() + 1).padStart(2, "0");
  const dia = String(d.getDate()).padStart(2, "0");
  return `${ano}-${mes}-${dia}`;
}

// Display labels for a Suggestion's `kind` (Task 14/16); only used in
// Task 16's two UI surfaces (inline marker + tray), never in the domain
// layer.
const ROTULOS_KIND_SUGESTAO: Record<string, string> = {
  plannedFor: "planned date",
  deadline: "deadline",
  priority: "priority",
  dependsOn: "depends on",
  parent: "parent task",
  order: "order",
  breakdown: "break into subtasks",
  newTask: "new task",
  newGoal: "new goal",
  linkGoal: "link to goal",
};

export function rotuloKindSugestao(kind: string): string {
  return ROTULOS_KIND_SUGESTAO[kind] ?? kind;
}

// Defensive parse of Suggestion.value when kind === "newTask"; the JSON was
// written by the app itself (lib/suggestions.ts::proposeNewTask), but never
// blindly trust data coming from the database in the UI layer: a missing
// or malformed title/workspace becomes null instead of crashing the screen.
export function parseValorNewTask(value: string): ValorNewTask | null {
  try {
    const v = JSON.parse(value);
    if (typeof v?.title !== "string" || typeof v?.workspace !== "string") return null;
    return v as ValorNewTask;
  } catch {
    return null;
  }
}

// Defensive parse of Suggestion.value when kind === "newGoal"; same spirit
// as parseValorNewTask above. No workspace: Goal is cross-workspace.
export function parseValorNewGoal(value: string): ValorNewGoal | null {
  try {
    const v = JSON.parse(value);
    if (typeof v?.title !== "string") return null;
    return v as ValorNewGoal;
  } catch {
    return null;
  }
}

// Describes Suggestion.value for display (Task 1, Phase D, finding I-4).
// kind="breakdown" stores a JSON array of titles
// (mcp-server/tools.ts::handleProposeBreakdown, `value: JSON.stringify(args.titles)`),
// not a scalar value like the other kinds; without this the UI showed the
// raw JSON ('["part 1","part 2"]') to the user. Conditional JSON.parse only
// for that kind; the others keep showing `value` as-is (a plain string,
// already readable: a date, a priority, an id).
export function descreverValorSugestao(kind: string, value: string): string {
  if (kind !== "breakdown") return value;
  try {
    const titulos = JSON.parse(value);
    if (!Array.isArray(titulos)) return value;
    return titulos.join(" · ");
  } catch {
    return value;
  }
}
