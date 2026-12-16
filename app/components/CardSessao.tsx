"use client";

// A card from /sessoes (kanban-style board, design 2026-08-26). Used to be a
// table row (`LinhaSessao.tsx`, Phase 6); renamed and rewritten to become a
// compact card inside a column keyed by `estado`
// (docs/superpowers/specs/2026-08-26-painel-sessoes-kanban-design.md). The
// named exports below (formatting helpers, types) stay the same as before;
// the collapsed table "outside the app" in app/sessoes/page.tsx still
// imports several of them. Deliberately does NOT import types from
// lib/sessoes.ts: same convention as app/metricas/page.tsx and
// app/worklog/page.tsx: this page only consumes GET /api/sessoes's response
// shape, never the lib directly (lib/sessoes.ts also imports
// node:child_process/node:os/Prisma, which can't go into the client
// bundle). If the API shape changes, the error shows up here, not silently
// in an `any` field.

import { useState, type CSSProperties } from "react";
import { CORES, corWorkspace } from "./agendaUtils";
import IconePasta from "./IconePasta";
import IconeTerminal from "./IconeTerminal";
import { abrirPasta } from "./abrirPasta";
import { abrirClaude } from "./abrirClaude";

export type EstadoSessao = "aberta" | "aberta_parada" | "encerrada" | "indeterminada" | null;

export type MotivoClassificacao =
  | "encerrada_no_banco"
  | "sem_spawn_pid_registrado"
  | "reboot_invalidou_pid"
  | "identidade_falhou_ferramenta"
  | "identidade_rejeitada"
  | "identidade_confirmada_mtime_recente"
  | "identidade_confirmada_mtime_ausente"
  | "identidade_confirmada_mtime_antigo"
  | null;

// Dates arrive as ISO strings (JSON has no Date type), always converted
// with `new Date(...)` at the point of use, never stored as Date in state.
export interface SessaoDashboard {
  claudeSessionId: string;
  origemApp: boolean;
  taskId: string | null;
  tituloJanela: string | null;
  cwd: string | null;
  workspace: string;
  spawnedAt: string | null;
  encerradaEm: string | null;
  estado: EstadoSessao;
  motivo: MotivoClassificacao;
  ressalva: string | null;
  // Non-null while the session sits on a permission prompt (lib/sessoes.ts
  // avaliarAguardandoAprovacao). Independent of `estado`.
  aguardandoAprovacao: { desde: string; mensagem: string | null } | null;
  ultimoTurnoEm: string | null;
  turnos: number | null;
  ultimoTurnoResumo: string | null;
  tokens: number | null;
  tokensSubagentes: number | null;
  custoUsd: number | null;
  modelosNaoTabelados: string[];
}

// Same literal text as FORA_DOS_WORKSPACES in lib/sessoes.ts, duplicated on
// purpose (not imported, see the note at the top of the file) instead of
// compared against a shared constant. NOT translated: it's compared against
// the value lib/sessoes.ts actually produces, and must stay byte-identical.
export const FORA_DOS_WORKSPACES_TXT = "fora dos workspaces";

const FUSO_UI = "America/Sao_Paulo";

const FORMATADOR_HORA = new Intl.DateTimeFormat("pt-BR", {
  timeZone: FUSO_UI,
  hour: "2-digit",
  minute: "2-digit",
});

export function formatarHora(iso: string): string {
  return FORMATADOR_HORA.format(new Date(iso));
}

export function formatarTokens(n: number): string {
  return n.toLocaleString("pt-BR");
}

const FORMATADOR_USD = new Intl.NumberFormat("pt-BR", { style: "currency", currency: "USD" });

export function formatarUsd(v: number): string {
  return FORMATADOR_USD.format(v);
}

// "XhYY" for less than 1 day (same format as formatarMin/agendaUtils.ts,
// never a third duration format in the same app), "Xd YYh" from 1 day
// onward (review finding: no real session lasts that long, but the Duration
// column can receive this for an "indeterminada" session with a very old
// signal).
export function formatarDuracaoMs(ms: number): string {
  const totalMin = Math.max(0, Math.round(ms / 60000));
  const dias = Math.floor(totalMin / (60 * 24));
  const h = Math.floor((totalMin % (60 * 24)) / 60);
  const m = totalMin % 60;
  if (dias > 0) {
    return `${dias}d ${String(h).padStart(2, "0")}h`;
  }
  return `${h}h${String(m).padStart(2, "0")}`;
}

// Secondary line (state-detail from the mockup): the EVIDENCE behind the
// `estado`, never a generic phrase. /clear caveat contract (Important from
// the Task 7/9 review): when `ressalva` isn't null, the row's
// `motivo`/`ultimoTurnoEm` still describe the PRE-caveat reality (the one
// that got superseded), so the caveat is checked FIRST and takes priority
// over any literal reading of `motivo`, otherwise the screen would print
// "Open" next to evidence that looks like "stalled for hours", with no
// explanation at all.
export function textoDetalheEstado(sessao: SessaoDashboard, agora: Date): string | null {
  if (sessao.ressalva !== null) {
    return `${sessao.ressalva}; the signal below is from before /clear, it doesn't reflect current activity`;
  }
  switch (sessao.motivo) {
    case "encerrada_no_banco":
    case "identidade_rejeitada":
      // "detected as closed at", never "closed at" (design §3.3/§10,
      // finding 10c): the time is from the poll that noticed it, not the
      // real end time.
      return sessao.encerradaEm !== null ? `detected as closed at ${formatarHora(sessao.encerradaEm)}` : null;
    case "sem_spawn_pid_registrado":
      return "no process record (session predates this panel, or capture failed)";
    case "reboot_invalidou_pid":
      return "there was a reboot after it opened";
    case "identidade_falhou_ferramenta":
      return "could not confirm the process right now";
    case "identidade_confirmada_mtime_recente":
      // Finding 6 from the Task 11 gate (2026-09-08): absolute time, not
      // relative; this page's footer promises "always with absolute time
      // (never 'Xh ago')" for this line, and "N min ago" flatly contradicted
      // that. The other two cases in this switch already used
      // `formatarHora`; this was the only one out of pattern.
      return sessao.ultimoTurnoEm !== null ? `responded at ${formatarHora(sessao.ultimoTurnoEm)}` : null;
    case "identidade_confirmada_mtime_ausente":
      // Deliberate distinction from "responded at HH:MM" (same `estado:
      // "aberta"`, same main text): here there's no turn at all yet.
      return "hasn't responded yet";
    case "identidade_confirmada_mtime_antigo":
      return sessao.ultimoTurnoEm !== null
        ? `process alive, no response since ${formatarHora(sessao.ultimoTurnoEm)}`
        : null;
    default:
      return null;
  }
}

// Duration column (brief Step 2 / design §6): fixed header, per-row
// qualifier. null when the data that would support the calculation doesn't
// exist (never makes up a duration): the cell then shows "no data".
export function celulaDuracao(sessao: SessaoDashboard, agora: Date): { valor: string; qualificador: string } | null {
  if (sessao.spawnedAt === null) return null;
  const spawnedMs = new Date(sessao.spawnedAt).getTime();
  if (sessao.estado === "aberta" || sessao.estado === "aberta_parada") {
    return { valor: formatarDuracaoMs(agora.getTime() - spawnedMs), qualificador: "open for" };
  }
  if (sessao.estado === "encerrada") {
    if (sessao.encerradaEm === null) return null;
    // Finding 5 from the Task 11 gate (2026-09-08): `encerradaEm` is the
    // instant the POLL detected the end, always >= the real end (design
    // §3.3/§10, finding 10c); the detail line already says "detected as
    // closed at" because of this, but the duration next to it was still
    // summing against that instant, inflating "lasted Xh" by the gap
    // between the real end and the detection (can be the whole night, if
    // the window closed in the small hours). When `ultimoTurnoEm` exists,
    // it's the closest signal to the real end, same pattern already used
    // for the "indeterminada" state right below.
    const fimReal = sessao.ultimoTurnoEm !== null ? new Date(sessao.ultimoTurnoEm).getTime() : new Date(sessao.encerradaEm).getTime();
    return { valor: formatarDuracaoMs(fimReal - spawnedMs), qualificador: "lasted" };
  }
  if (sessao.estado === "indeterminada") {
    if (sessao.ultimoTurnoEm === null) return null;
    return { valor: formatarDuracaoMs(new Date(sessao.ultimoTurnoEm).getTime() - spawnedMs), qualificador: "until last signal" };
  }
  return null;
}


const ESTILO_ACAO: CSSProperties = {
  display: "inline-flex",
  alignItems: "center",
  justifyContent: "center",
  width: 26,
  height: 26,
  border: `1px solid ${CORES.borda}`,
  borderRadius: 3,
  color: CORES.textoSecundario,
  background: CORES.branco,
};

export default function CardSessao({ sessao, agora }: { sessao: SessaoDashboard; agora: Date }) {
  const [erroAcao, setErroAcao] = useState<string | null>(null);
  // Same reason as always (TarefaCard.tsx, old LinhaSessao.tsx): without
  // this, two quick clicks on the resume button arrive before the first
  // POST's response and both open a window.
  const [abrindoClaude, setAbrindoClaude] = useState(false);
  const [expandido, setExpandido] = useState(false);
  // Hover/focus state for the vibe-kanban look (see the note on the return
  // below): inline styles have no :hover/:focus-within, so it lives here.
  const [sobMouse, setSobMouse] = useState(false);
  const [comFoco, setComFoco] = useState(false);

  async function handleAbrirPasta(e: React.MouseEvent) {
    e.stopPropagation();
    if (!sessao.taskId) return;
    const resultado = await abrirPasta(sessao.taskId);
    if (!resultado.ok) {
      setErroAcao(resultado.error ?? "could not open the folder");
      setTimeout(() => setErroAcao(null), 6000);
    }
  }

  async function handleAbrirClaude(e: React.MouseEvent) {
    e.stopPropagation();
    if (!sessao.taskId || abrindoClaude) return;
    setAbrindoClaude(true);
    try {
      const resultado = await abrirClaude(sessao.taskId);
      if (!resultado.ok) {
        setErroAcao(resultado.error ?? "could not open Claude Code");
        setTimeout(() => setErroAcao(null), 6000);
      }
    } finally {
      setAbrindoClaude(false);
    }
  }

  const detalhe = textoDetalheEstado(sessao, agora);
  const duracao = celulaDuracao(sessao, agora);
  // Stable id for the expanded panel, referenced by the title button's
  // aria-controls (final review finding: role="button" on the whole
  // wrapper, with two real action <button>s inside it, is the "interactive
  // descendants inside a button role" anti-pattern; the screen reader loses
  // the accessible name and the inner buttons get exposed inconsistently).
  // The whole card stays clickable for convenience (see onClick below), but
  // this button is the actually accessible way to do it.
  const detalheId = `card-detalhe-${sessao.claudeSessionId}`;

  // Card look adapted from vibe-kanban (BloopAI/vibe-kanban, Apache License
  // 2.0, commit 3918b33, packages/ui/src/components/KanbanBoard.tsx and
  // KanbanCardContent.tsx): flat card flush with its neighbours, a top line
  // in small muted mono, title, muted detail, actions that only show on
  // hover/focus, an inset ring when open. CHANGED from the original: inline
  // styles on CORES instead of Tailwind; the top line shows workspace and
  // duration (there is no issue id here); same content and actions as the
  // previous card, only the layout moved.
  const acoesVisiveis = sobMouse || comFoco || expandido;

  return (
    <div
      onClick={() => setExpandido((v) => !v)}
      onMouseEnter={() => setSobMouse(true)}
      onMouseLeave={() => setSobMouse(false)}
      onFocus={() => setComFoco(true)}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setComFoco(false);
      }}
      style={{
        display: "flex",
        flexDirection: "column",
        gap: 4,
        padding: "10px 12px",
        borderBottom: `1px solid ${CORES.borda}`,
        background: sobMouse && !expandido ? CORES.fundoNeutro : CORES.branco,
        boxShadow: expandido ? `inset 0 0 0 2px ${CORES.roxo}` : "none",
        cursor: "pointer",
        fontSize: 13,
      }}
    >
      <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8 }}>
        {sessao.workspace === FORA_DOS_WORKSPACES_TXT ? (
          <span
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 11,
              color: CORES.textoSecundario,
              fontStyle: "italic",
            }}
          >
            {sessao.workspace}
          </span>
        ) : (
          <div style={{ display: "flex", alignItems: "center", gap: 5, minWidth: 0 }}>
            <span
              aria-hidden="true"
              style={{
                width: 8,
                height: 8,
                borderRadius: 2,
                flexShrink: 0,
                background: corWorkspace(sessao.workspace),
              }}
            />
            <span
              style={{
                fontFamily: "var(--font-mono)",
                fontSize: 11,
                color: CORES.textoSecundario,
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              {sessao.workspace}
            </span>
          </div>
        )}
        {duracao ? (
          <span
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 11,
              color: CORES.textoSecundario,
              fontVariantNumeric: "tabular-nums",
              flexShrink: 0,
              whiteSpace: "nowrap",
            }}
          >
            {duracao.valor} {duracao.qualificador}
          </span>
        ) : null}
      </div>

      <div style={{ display: "flex", alignItems: "flex-start", gap: 6 }}>
      <button
        type="button"
        onClick={(e) => {
          // Without this the click would bubble to the card's onClick and
          // the toggle would happen twice (one canceling the other).
          e.stopPropagation();
          setExpandido((v) => !v);
        }}
        aria-expanded={expandido}
        aria-controls={detalheId}
        style={{
          display: "block",
          flex: 1,
          minWidth: 0,
          textAlign: "left",
          font: "inherit",
          fontSize: 14,
          fontWeight: 500,
          lineHeight: 1.35,
          color: CORES.texto,
          background: "none",
          border: "none",
          padding: 0,
          margin: 0,
          cursor: "pointer",
        }}
      >
        {sessao.tituloJanela ?? "(untitled)"}
      </button>
      {sessao.taskId ? (
        <div
          style={{
            display: "flex",
            gap: 4,
            flexShrink: 0,
            opacity: acoesVisiveis ? 1 : 0,
            transition: "opacity 120ms",
          }}
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
        >
          <button onClick={handleAbrirPasta} title="Open the folder" aria-label="Open the folder" style={ESTILO_ACAO}>
            <IconePasta />
          </button>
          <button
            onClick={handleAbrirClaude}
            disabled={abrindoClaude}
            title="Resume in Claude Code (new session, from the handoff)"
            aria-label="Resume in Claude Code (new session, from the handoff)"
            style={ESTILO_ACAO}
          >
            <IconeTerminal />
          </button>
        </div>
      ) : null}
      </div>

      {sessao.aguardandoAprovacao ? (
        <div
          role="status"
          title={sessao.aguardandoAprovacao.mensagem ?? undefined}
          style={{
            alignSelf: "flex-start",
            fontSize: 11,
            fontWeight: 600,
            padding: "2px 6px",
            borderRadius: 3,
            color: CORES.vermelho,
            border: `1px solid ${CORES.vermelho}`,
          }}
        >
          Waiting for approval since {formatarHora(sessao.aguardandoAprovacao.desde)}
        </div>
      ) : null}

      {sessao.cwd ? (
        <div
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: 11,
            color: CORES.textoSecundario,
            // One line with the full path on hover (vibe-kanban truncates
            // card text the same way); expanding the card shows it whole.
            ...(expandido
              ? { wordBreak: "break-all" as const }
              : { whiteSpace: "nowrap" as const, overflow: "hidden", textOverflow: "ellipsis" }),
          }}
          title={sessao.cwd}
        >
          {sessao.cwd}
        </div>
      ) : null}

      {detalhe ? (
        <div style={{ fontSize: 12, color: CORES.textoSecundario, lineHeight: 1.45 }}>
          {detalhe}
        </div>
      ) : null}

      {expandido ? (
        <div
          id={detalheId}
          style={{
            marginTop: 4,
            paddingTop: 6,
            borderTop: `1px solid ${CORES.borda}`,
            display: "flex",
            flexDirection: "column",
            gap: 4,
          }}
        >
          <div style={{ fontSize: 12, color: CORES.textoSecundario, lineHeight: 1.4 }}>
            {sessao.ultimoTurnoResumo ?? "no turn recorded yet"}
          </div>
          <div
            style={{
              display: "flex",
              gap: 10,
              flexWrap: "wrap",
              fontFamily: "var(--font-mono)",
              fontSize: 11,
              color: CORES.textoSecundario,
            }}
          >
            <span>{sessao.turnos !== null ? `${sessao.turnos} turn(s)` : "no turn data"}</span>
            {sessao.tokens !== null ? (
              <span>
                {formatarTokens(sessao.tokens)} tokens
                {sessao.tokensSubagentes !== null && sessao.tokensSubagentes > 0
                  ? ` (${formatarTokens(sessao.tokensSubagentes)} in subagents)`
                  : ""}
              </span>
            ) : null}
            {sessao.custoUsd !== null ? (
              <span>{formatarUsd(sessao.custoUsd)}</span>
            ) : sessao.modelosNaoTabelados.length > 0 ? (
              <span>model not in price table ({sessao.modelosNaoTabelados.join(", ")})</span>
            ) : (
              <span>cost not estimable</span>
            )}
          </div>
        </div>
      ) : null}

      {erroAcao ? <div style={{ color: CORES.vermelho, fontSize: 12, marginTop: 4 }}>{erroAcao}</div> : null}
    </div>
  );
}
