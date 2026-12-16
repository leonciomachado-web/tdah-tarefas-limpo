"use client";

// The /sessoes page (Phase 6, design 2026-08-23 §6): "who's who" among the
// Claude Code windows opened by this app, and how much each one consumed.
// Only consumes the response shape of GET /api/sessoes (which already
// embeds meta5hUsd/meta7dUsd/metaTokens5h coming from Settings via
// lib/sessoes.ts, see the big note below on the name reconciliation) and
// never imports lib/sessoes.ts directly (same convention as LinhaSessao.tsx
// and app/metricas/page.tsx: lib/sessoes.ts drags in node:child_process,
// node:os and Prisma, which can't go into the client bundle; and an API
// shape that changes has to break the local type here, not vanish into an
// `any`).

import { useEffect, useRef, useState, type CSSProperties } from "react";
import Link from "next/link";
import { CORES, corWorkspace, estiloBotao } from "../components/agendaUtils";
import { useZoomNivel, NIVEIS_ZOOM } from "../components/useZoomNivel";
import CardSessao, {
  formatarTokens,
  formatarUsd,
  FORA_DOS_WORKSPACES_TXT,
  type SessaoDashboard,
  type EstadoSessao,
} from "../components/CardSessao";

interface UsoTokens {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite5m: number;
  cacheWrite1h: number;
  serviceTier?: string;
}

interface JanelaConsumo {
  tokens: number;
  custoUsd: number | null;
  modelosNaoTabelados: string[];
  porModelo: Record<string, UsoTokens>;
  rotulo: string;
}

interface DiagnosticoAnomaliasTranscript {
  linhasDescartadas: number;
  linhasSemChave: number;
  arquivosComErro: number;
  divergenciasSessionId: number;
  linhasSemQuebraDeCache: number;
  tokensCacheSemQuebra: number;
}

interface DiagnosticoSessoes {
  identidadeErro: number;
  identidadeRejeitada: number;
  semSpawnPidRegistrado: number;
  rebootInvalidouPid: number;
  anomaliasTranscript: DiagnosticoAnomaliasTranscript;
  raizTranscriptsAcessivel: boolean;
}

// Name reconciliation (checked against lib/sessoes.ts, not assumed):
// Settings uses metaCusto5hUsd/metaCusto7dUsd/metaTokens5h (GET/PATCH
// /api/settings/metas), but JanelasDeConsumoResultado (what THIS route
// returns) already exposes those same 3 values RENAMED (meta5hUsd/
// meta7dUsd/metaTokens5h) in the `janelasDeConsumo` function in
// lib/sessoes.ts. In other words: the reconciliation already happened on
// the server, and this page doesn't need (nor should) fetch
// /api/settings/metas in parallel: a single fetch of /api/sessoes already
// brings the 3 fields with the right names for this screen.
interface JanelasDeConsumoResultado {
  cincoHoras: JanelaConsumo;
  seteDias: JanelaConsumo;
  parcial: true;
  dataTabelaPrecos: string;
  meta5hUsd: number | null;
  meta7dUsd: number | null;
  metaTokens5h: number | null;
  anomaliasTranscript: DiagnosticoAnomaliasTranscript;
  raizTranscriptsAcessivel: boolean;
}

interface SessoesResponse {
  sessoes: SessaoDashboard[];
  diagnostico: DiagnosticoSessoes;
  janelas: JanelasDeConsumoResultado;
}

// 20s (design §6, v2 review fix): a Claude Code session's state changes on
// a scale of MINUTES, not seconds. SSE was considered and dropped since it
// requires stream state in a server.mjs that today only does origin
// gating, to gain latency nobody needs. With lib/transcripts.ts's
// incremental read cache, polling at steady state costs one stat() per
// recent file and nothing else.
const INTERVALO_POLL_MS = 20_000;

function somarUsoTokens(uso: UsoTokens): number {
  return uso.input + uso.output + uso.cacheRead + uso.cacheWrite5m + uso.cacheWrite1h;
}

const ESTILO_SEM_DADO: CSSProperties = {
  fontFamily: "var(--font-mono)",
  fontSize: 12,
  color: CORES.textoSecundario,
  fontStyle: "italic",
  lineHeight: 1.35,
};

const ESTILO_TH: CSSProperties = {
  fontFamily: "var(--font-mono)",
  fontSize: 12,
  fontWeight: 600,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: CORES.textoSecundario,
  textAlign: "left",
  padding: "0 10px 6px",
  borderBottom: `1px solid ${CORES.borda}`,
  whiteSpace: "nowrap",
};

// The "Sessions opened by Tarefas" board (design 2026-08-26): 4 fixed
// columns, one per EstadoSessao, in the same "alive first" priority order
// that the old sort (ordenarSessoesDoApp, removed) already used. No null
// here: every SessaoDashboard with origemApp true has a state filled in
// (classificarEstado always returns one of the 4 values for a known
// session; only an orphan session, which never shows up in this list, has
// a null state).
const ESTADOS_BOARD: Exclude<EstadoSessao, null>[] = ["aberta", "aberta_parada", "indeterminada", "encerrada"];

const ROTULO_ESTADO_COLUNA: Record<Exclude<EstadoSessao, null>, string> = {
  aberta: "Open",
  aberta_parada: "Open, stalled",
  indeterminada: "Not sure, probably closed",
  encerrada: "Closed",
};

// Same color that CardSessao.tsx used for each row's dot (green/amber/"no
// life") before this feature; the legend already existed for the user, it just
// now applies to the whole column instead of the per-row dot.
const COR_TOPO_COLUNA: Record<Exclude<EstadoSessao, null>, string> = {
  aberta: CORES.verde,
  aberta_parada: CORES.ambar,
  indeterminada: CORES.textoMaisClaro,
  encerrada: CORES.textoMaisClaro,
};

function ordenarPorSpawnedAtDesc(sessoes: SessaoDashboard[]): SessaoDashboard[] {
  function spawnedMs(s: SessaoDashboard): number {
    return s.spawnedAt !== null ? new Date(s.spawnedAt).getTime() : 0;
  }
  return [...sessoes].sort((a, b) => spawnedMs(b) - spawnedMs(a));
}

// Visual adapted from vibe-kanban (BloopAI/vibe-kanban, Apache License 2.0,
// commit 3918b33, packages/ui/src/components/KanbanBoard.tsx): flat columns
// split only by a thin line, sticky header with a colored dot, cards flush
// against each other. CHANGED from the original: Tailwind classes rewritten
// as inline styles on this app's CORES palette; no "+" button (sessions are
// not created from this board); no drag and drop (a session's state is
// computed, never moved by hand). Evaluation:
// E:\work\_quarentena\avaliacoes\vibe-kanban-avaliacao-2026-11-30.md
function ColunaSessoes({
  estado,
  sessoes,
  agora,
  primeira,
}: {
  estado: Exclude<EstadoSessao, null>;
  sessoes: SessaoDashboard[];
  agora: Date;
  primeira: boolean;
}) {
  return (
    <div
      style={{
        // Width comes from the parent grid (repeat(4, minmax(200px, 1fr))),
        // so the 4 columns always share the content box exactly; the old
        // fixed 288px + gaps arithmetic is gone.
        minWidth: 0,
        borderLeft: primeira ? "none" : `1px solid ${CORES.borda}`,
        background: CORES.branco,
        display: "flex",
        flexDirection: "column",
        maxHeight: 560,
      }}
      role="region"
      aria-label={`Column: ${ROTULO_ESTADO_COLUNA[estado]} (${sessoes.length})`}
    >
      <div
        style={{
          position: "sticky",
          top: 0,
          zIndex: 1,
          display: "flex",
          alignItems: "center",
          gap: 8,
          padding: "8px 12px",
          background: CORES.fundoNeutro,
          borderBottom: `1px solid ${CORES.borda}`,
        }}
      >
        <span
          aria-hidden="true"
          style={{ width: 8, height: 8, borderRadius: "50%", flexShrink: 0, background: COR_TOPO_COLUNA[estado] }}
        />
        <span style={{ flex: 1, minWidth: 0, fontSize: 13, color: CORES.texto, whiteSpace: "nowrap", overflow: "hidden", textOverflow: "ellipsis" }}>
          {ROTULO_ESTADO_COLUNA[estado]}
        </span>
        <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoSecundario, fontVariantNumeric: "tabular-nums" }}>
          {sessoes.length}
        </span>
      </div>
      <div style={{ flex: 1, minHeight: 0, overflowY: "auto" }}>
        {sessoes.length === 0 ? (
          <p style={{ color: CORES.textoSecundario, fontSize: 12, textAlign: "center", margin: "20px 0" }}>
            No sessions here.
          </p>
        ) : (
          sessoes.map((sessao) => <CardSessao key={sessao.claudeSessionId} sessao={sessao} agora={agora} />)
        )}
      </div>
    </div>
  );
}

// Goal meter (design §7 rule 3): only exists when the corresponding goal
// isn't null. A null goal draws no bar at all: it shows the absolute
// number and the calibration sentence, because a made-up ceiling (even
// "suggested") turns into fact in the reader's eyes.
function Medidor({ valor, meta, unidade, rotulo }: { valor: number; meta: number; unidade: string; rotulo: string }) {
  const percentual = meta > 0 ? Math.min(100, Math.round((valor / meta) * 100)) : 0;
  return (
    <div style={{ marginTop: 12 }}>
      <div
        style={{
          display: "flex",
          justifyContent: "space-between",
          alignItems: "baseline",
          fontFamily: "var(--font-mono)",
          fontSize: 12,
          color: CORES.textoSecundario,
          marginBottom: 5,
        }}
      >
        <span>
          {percentual}% of <strong style={{ color: CORES.texto, fontWeight: 600 }}>{rotulo}</strong>
        </span>
      </div>
      <div
        role="img"
        aria-label={`${valor.toLocaleString("pt-BR")} out of a goal of ${meta.toLocaleString("pt-BR")} ${unidade}, or ${percentual} percent`}
        style={{
          position: "relative",
          height: 10,
          borderRadius: 3,
          background: `color-mix(in oklab, ${CORES.ambar} 20%, ${CORES.branco})`,
          overflow: "hidden",
        }}
      >
        <div style={{ height: "100%", borderRadius: "3px 0 0 3px", background: CORES.ambar, width: `${percentual}%` }} />
      </div>
    </div>
  );
}

// "Null goal" box (design §7 rule 3, same decision as the mockup): no bar,
// just the text explaining why it doesn't exist and how to calibrate.
function SemMeta({ campo }: { campo: string }) {
  return (
    <div
      style={{
        marginTop: 12,
        border: `1px dashed ${CORES.borda}`,
        borderRadius: 3,
        padding: "9px 11px",
        fontSize: 13,
        color: CORES.textoSecundario,
        lineHeight: 1.5,
      }}
    >
      You haven't calibrated this goal yet, so there's no bar here: without a goal, a bar would need a ceiling, and the
      ceiling could only be made up. Set{" "}
      <code
        style={{
          fontFamily: "var(--font-mono)",
          fontSize: 12,
          background: CORES.fundoNeutro,
          padding: "1px 4px",
          borderRadius: 2,
          color: CORES.texto,
        }}
      >
        {campo}
      </code>{" "}
      whenever you want to compare it with what the official app shows you.
    </div>
  );
}

function CartaoJanela({
  titulo,
  janela,
  metaCustoUsd,
  metaTokens,
  dataTabelaPrecos,
  raizAcessivel,
}: {
  titulo: string;
  janela: JanelaConsumo;
  metaCustoUsd: number | null;
  // undefined = this window has no token goal at all in Settings (only the
  // 5h one has one, design §4.1); in that case it draws neither a bar nor
  // a calibration box for tokens, because there's no field to calibrate.
  metaTokens: number | null | undefined;
  dataTabelaPrecos: string;
  // Finding 3 from the Task 11 gate (2026-09-08): false when the
  // transcripts root couldn't even be listed on this call. "0 tokens" in
  // that case isn't a measurement, it's the absence of one, and the screen
  // needs to say so instead of showing a number that looks real.
  raizAcessivel: boolean;
}) {
  const porModelo = Object.entries(janela.porModelo)
    .map(([modelo, uso]) => ({ modelo, tokens: somarUsoTokens(uso) }))
    .sort((a, b) => b.tokens - a.tokens);

  return (
    <div style={{ background: CORES.branco, border: `1px solid ${CORES.borda}`, borderRadius: 4, padding: "14px 16px 12px" }}>
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline", gap: 10, marginBottom: 10 }}>
        <span
          style={{
            fontFamily: "var(--font-mono)",
            fontSize: 12,
            fontWeight: 600,
            letterSpacing: "0.05em",
            textTransform: "uppercase",
            color: CORES.textoSecundario,
          }}
        >
          {titulo}
        </span>
        {/* Label states the quantization (design §5.4/§10 finding 9): the
            sum is over full hour/day buckets, and the label never promises
            precision the number doesn't have; text comes ready from the
            server, not recalculated here. */}
        <span style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoSecundario }}>{janela.rotulo}</span>
      </div>

      {/* Tokens in var(--font-mono) (brief Step 5, explicit): a MEASURED
          number, no caveat at all, except when there's no measurement at
          all to show (finding 3 from the Task 11 gate, root inaccessible),
          in which case "0" would lie by omission. */}
      {raizAcessivel ? (
        <div style={{ fontFamily: "var(--font-mono)", fontSize: 30, fontWeight: 600, color: CORES.texto, lineHeight: 1 }}>
          {formatarTokens(janela.tokens)}
          <span style={{ fontSize: 14, fontWeight: 500, color: CORES.textoSecundario, marginLeft: 6 }}>tokens</span>
        </div>
      ) : (
        <div style={ESTILO_SEM_DADO}>no data (transcripts root inaccessible on this refresh)</div>
      )}
      <div style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoSecundario, marginTop: 5 }}>
        measured from your transcripts
      </div>

      <div style={{ fontFamily: "var(--font-mono)", fontSize: 13, color: CORES.texto, marginTop: 9 }}>
        {!raizAcessivel ? null : janela.custoUsd !== null ? (
          <>
            {formatarUsd(janela.custoUsd)}{" "}
            <span style={{ fontSize: 12, color: CORES.textoSecundario, fontWeight: 500 }}>estimated cost</span>
          </>
        ) : (
          <span style={ESTILO_SEM_DADO}>
            cost not estimable
            {janela.modelosNaoTabelados.length > 0 ? ` (${janela.modelosNaoTabelados.join(", ")})` : ""}
          </span>
        )}
      </div>

      {/* Cost meter: only when the cost IS estimable (a percentage bar for
          a number the line above already refused to compute makes no
          sense) AND the corresponding goal isn't null. Also never when the
          root is inaccessible (finding 3): the value behind the bar would
          be the same measurement-less "0". */}
      {raizAcessivel && janela.custoUsd !== null ? (
        metaCustoUsd !== null ? (
          <Medidor valor={janela.custoUsd} meta={metaCustoUsd} unidade="dollars" rotulo={`your cost goal (${titulo.toLowerCase()})`} />
        ) : (
          <SemMeta campo="metaCusto5hUsd / metaCusto7dUsd" />
        )
      ) : null}

      {/* Token meter: only exists for the 5h window (the only one with a
          token goal in Settings, design §4.1); metaTokens === undefined for
          7d means "this field doesn't exist", not "null goal", so neither
          the bar nor the calibration box appears. */}
      {raizAcessivel && metaTokens !== undefined ? (
        metaTokens !== null ? (
          <Medidor valor={janela.tokens} meta={metaTokens} unidade="tokens" rotulo="your token goal (5h)" />
        ) : (
          <SemMeta campo="metaTokens5h" />
        )
      ) : null}

      {porModelo.length > 0 ? (
        <div style={{ marginTop: 14 }}>
          <div
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 12,
              fontWeight: 600,
              letterSpacing: "0.05em",
              textTransform: "uppercase",
              color: CORES.textoSecundario,
              marginBottom: 6,
            }}
          >
            By model, in this window
          </div>
          {porModelo.map((linha) => (
            <div
              key={linha.modelo}
              style={{
                display: "flex",
                justifyContent: "space-between",
                fontFamily: "var(--font-mono)",
                fontSize: 12,
                color: CORES.texto,
                padding: "3px 0",
                borderBottom: `1px solid ${CORES.borda}`,
              }}
            >
              <span>{linha.modelo}</span>
              <span style={{ fontVariantNumeric: "tabular-nums" }}>{formatarTokens(linha.tokens)}</span>
            </div>
          ))}
        </div>
      ) : null}

      <div
        style={{
          fontFamily: "var(--font-mono)",
          fontSize: 12,
          color: CORES.textoSecundario,
          lineHeight: 1.6,
          marginTop: 12,
          paddingTop: 10,
          borderTop: `1px solid ${CORES.borda}`,
        }}
      >
        <p style={{ margin: "0 0 4px" }}>Reference prices: {dataTabelaPrecos}. Cost in dollars is always an estimate, never a charge.</p>
        <p style={{ margin: 0 }}>
          Partial sum: only this machine's transcripts. A web session, another machine's session, or another account's
          session aren't included, so this total doesn't exactly match the official app.
        </p>
      </div>
    </div>
  );
}

export default function SessoesPage() {
  const [nivelZoom] = useZoomNivel();
  const [dados, setDados] = useState<SessoesResponse | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  // Order of the two sections, chosen by the user (2026-09-16 request): default
  // is "sessions first" (used to always be Consumption first, fixed in
  // JSX). Persisted in localStorage, same convention as
  // tarefas:nivelZoom/tarefas:tema in app/page.tsx; read once on mount to
  // avoid an SSR mismatch.
  const [ordemSecoes, setOrdemSecoes] = useState<"sessoes" | "consumo">("sessoes");
  useEffect(() => {
    const salvo = window.localStorage.getItem("tarefas:sessoesOrdemSecoes");
    if (salvo === "sessoes" || salvo === "consumo") setOrdemSecoes(salvo);
  }, []);
  function definirOrdemSecoes(nova: "sessoes" | "consumo") {
    setOrdemSecoes(nova);
    window.localStorage.setItem("tarefas:sessoesOrdemSecoes", nova);
  }

  // 20s polling, only with the tab visible, with an AbortController on
  // unmount (brief Step 7 / design §6, v2 review fix. Note the precedent:
  // app/worklog/page.tsx uses ONLY the `cancelado` flag on a single load,
  // no AbortController, no polling, no visibilitychange. The three pieces
  // below are NEW in this phase, written from scratch, not copied from a
  // place where they don't exist.
  useEffect(() => {
    let cancelado = false;

    async function carregar() {
      if (document.visibilityState !== "visible") return;
      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;
      try {
        const res = await fetch("/api/sessoes", { signal: controller.signal });
        if (!res.ok) {
          if (!cancelado) setErro("Could not load sessions.");
          return;
        }
        const body: SessoesResponse = await res.json();
        if (!cancelado) {
          setDados(body);
          setErro(null);
        }
      } catch (err) {
        if (cancelado) return;
        if (err instanceof DOMException && err.name === "AbortError") return; // the next poll already took over, not a failure
        setErro("Could not load sessions.");
      }
    }

    carregar();
    const intervalId = setInterval(carregar, INTERVALO_POLL_MS);

    function onVisibilityChange() {
      if (document.visibilityState === "visible") carregar();
    }
    document.addEventListener("visibilitychange", onVisibilityChange);

    return () => {
      cancelado = true;
      abortRef.current?.abort();
      clearInterval(intervalId);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, []);

  const agora = new Date();
  const sessoesDoApp = dados ? dados.sessoes.filter((s) => s.origemApp) : [];
  const sessoesForaDoApp = dados ? dados.sessoes.filter((s) => !s.origemApp) : [];

  return (
    <main style={{ maxWidth: 1240, margin: "0 auto", padding: "1rem 1.25rem 3rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
      <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 19, fontWeight: 600, letterSpacing: "0.02em", margin: "4px 0 2px" }}>
        Claude Code sessions
      </h1>
      <p style={{ fontSize: 12, color: CORES.textoSecundario, marginBottom: 4 }}>
        <Link href="/" style={{ color: CORES.textoSecundario, textDecoration: "underline" }}>
          ← back to agenda
        </Link>
      </p>
      <p style={{ color: CORES.textoSecundario, fontSize: 13, margin: "0 0 12px", maxWidth: "74ch" }}>
        Who's who among the windows opened by this app, and how much each one consumed. Tokens are read from this
        machine's transcripts. Cost in dollars is estimated from a price table, and always labeled as such.
      </p>

      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 18 }}>
        <span style={{ fontFamily: "var(--font-mono)", fontSize: 11, color: CORES.textoMuted, textTransform: "uppercase", letterSpacing: "0.04em" }}>
          Section order
        </span>
        <div style={{ display: "flex", border: `1px solid ${CORES.texto}`, borderRadius: 3, overflow: "hidden" }}>
          <button
            onClick={() => definirOrdemSecoes("sessoes")}
            style={{ ...estiloBotao({ ativo: ordemSecoes === "sessoes" }), border: "none", borderRadius: 0 }}
          >
            Sessions first
          </button>
          <button
            onClick={() => definirOrdemSecoes("consumo")}
            style={{
              ...estiloBotao({ ativo: ordemSecoes === "consumo" }),
              border: "none",
              borderRadius: 0,
              borderLeft: `1px solid ${CORES.texto}`,
            }}
          >
            Consumption first
          </button>
        </div>
      </div>

      {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}

      {!dados && !erro ? (
        // Skeleton the same size as the real content (the Consumption
        // section's 1.15fr/1fr grid + the Sessions section's column strip);
        // avoids the layout jump that a "Loading…" placeholder would cause
        // when the data arrives. No animation: prefers-reduced-motion is
        // already respected in the rest of the app (globals.css) and there
        // isn't one here to disrespect.
        <div aria-busy="true" aria-label="Loading sessions" style={{ display: "flex", flexDirection: "column", gap: 26 }}>
          {(() => {
            const skeletonConsumo = (
              <div key="consumo" style={{ display: "grid", gridTemplateColumns: "1.15fr 1fr", gap: 14 }}>
                <div style={{ height: 220, borderRadius: 6, background: CORES.fundoNeutro }} />
                <div style={{ height: 220, borderRadius: 6, background: CORES.fundoNeutro }} />
              </div>
            );
            const skeletonSessoes = (
              <div key="sessoes" style={{ height: 280, border: `1px solid ${CORES.borda}`, background: CORES.fundoNeutro }} />
            );
            return ordemSecoes === "sessoes" ? [skeletonSessoes, skeletonConsumo] : [skeletonConsumo, skeletonSessoes];
          })()}
        </div>
      ) : null}

      {dados ? (
        // flex-column container: the visual ORDER comes from the CSS
        // `order` property on each <section> (below), not the order in
        // JSX; avoids duplicating or moving the two sections' content just
        // to swap who appears first.
        <div style={{ display: "flex", flexDirection: "column", gap: 26 }}>
          <section aria-labelledby="h-consumo" style={{ order: ordemSecoes === "consumo" ? 0 : 1 }}>
            <h2
              id="h-consumo"
              style={{
                fontFamily: "var(--font-mono)",
                fontSize: 13,
                fontWeight: 600,
                letterSpacing: "0.06em",
                textTransform: "uppercase",
                color: CORES.textoSecundario,
                margin: "0 0 10px",
              }}
            >
              Consumption
            </h2>
            <div style={{ display: "grid", gridTemplateColumns: "1.15fr 1fr", gap: 14, alignItems: "stretch" }}>
              <CartaoJanela
                titulo="5-hour window"
                janela={dados.janelas.cincoHoras}
                metaCustoUsd={dados.janelas.meta5hUsd}
                metaTokens={dados.janelas.metaTokens5h}
                dataTabelaPrecos={dados.janelas.dataTabelaPrecos}
                raizAcessivel={dados.janelas.raizTranscriptsAcessivel}
              />
              <CartaoJanela
                titulo="Last 7 days"
                janela={dados.janelas.seteDias}
                metaCustoUsd={dados.janelas.meta7dUsd}
                metaTokens={undefined}
                dataTabelaPrecos={dados.janelas.dataTabelaPrecos}
                raizAcessivel={dados.janelas.raizTranscriptsAcessivel}
              />
            </div>
          </section>

          <section aria-labelledby="h-sessoes" style={{ order: ordemSecoes === "sessoes" ? 0 : 1 }}>
            <h2
              id="h-sessoes"
              style={{
                fontFamily: "var(--font-mono)",
                fontSize: 13,
                fontWeight: 600,
                letterSpacing: "0.06em",
                textTransform: "uppercase",
                color: CORES.textoSecundario,
                margin: "0 0 10px",
              }}
            >
              Sessions opened by Tarefas
            </h2>

            {sessoesDoApp.length === 0 ? (
              <p style={{ color: CORES.textoSecundario, fontSize: 13 }}>No session opened by this app yet.</p>
            ) : (
              <div
                style={{
                  display: "grid",
                  gridTemplateColumns: `repeat(${ESTADOS_BOARD.length}, minmax(200px, 1fr))`,
                  border: `1px solid ${CORES.borda}`,
                  overflowX: "auto",
                }}
              >
                {ESTADOS_BOARD.map((estado, i) => (
                  <ColunaSessoes
                    key={estado}
                    primeira={i === 0}
                    estado={estado}
                    sessoes={ordenarPorSpawnedAtDesc(sessoesDoApp.filter((s) => s.estado === estado))}
                    agora={agora}
                  />
                ))}
              </div>
            )}

            {/* Collapsed group (brief Step 6 / design §6): native
                <details>/<summary>: free accessibility semantics, exactly
                the element's use case. */}
            <details style={{ marginTop: 18, border: `1px solid ${CORES.borda}`, borderRadius: 4, background: CORES.branco }}>
              <summary
                style={{
                  cursor: "pointer",
                  padding: "10px 14px",
                  fontFamily: "var(--font-mono)",
                  fontSize: 12,
                  fontWeight: 600,
                  letterSpacing: "0.04em",
                  textTransform: "uppercase",
                  color: CORES.textoSecundario,
                }}
              >
                Sessions not opened by Tarefas ({sessoesForaDoApp.length})
              </summary>
              <div style={{ padding: "0 14px 12px" }}>
                <p style={{ fontSize: 13, color: CORES.textoSecundario, margin: "0 0 10px", maxWidth: "78ch" }}>
                  Sessions that showed up in the transcripts without going through this app, for example opened by hand in
                  a terminal. There's no task or window state for them, just the folder and consumption. They show up
                  here because they spend from the same budget: hidden, the totals above wouldn't add up.
                </p>
                {sessoesForaDoApp.length === 0 ? (
                  <p style={{ color: CORES.textoSecundario, fontSize: 13 }}>None right now.</p>
                ) : (
                  <div style={{ overflowX: "auto" }}>
                    <table style={{ width: "100%", borderCollapse: "collapse", minWidth: 720 }}>
                      <caption style={{ position: "absolute", width: 1, height: 1, overflow: "hidden", clip: "rect(0 0 0 0)" }}>
                        Sessions outside the app
                      </caption>
                      <thead>
                        <tr>
                          <th scope="col" style={ESTILO_TH}>Folder</th>
                          <th scope="col" style={ESTILO_TH}>Workspace</th>
                          <th scope="col" style={ESTILO_TH}>Last turn</th>
                          <th scope="col" style={{ ...ESTILO_TH, textAlign: "right" }}>Turns</th>
                          <th scope="col" style={{ ...ESTILO_TH, textAlign: "right" }}>Tokens</th>
                          <th scope="col" style={{ ...ESTILO_TH, textAlign: "right" }}>Est. cost</th>
                        </tr>
                      </thead>
                      <tbody>
                        {sessoesForaDoApp.map((sessao) => (
                          <tr key={sessao.claudeSessionId}>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top" }}>
                              {sessao.cwd ? (
                                <span style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoSecundario, wordBreak: "break-all" }}>
                                  {sessao.cwd}
                                </span>
                              ) : (
                                <span style={ESTILO_SEM_DADO}>no data</span>
                              )}
                            </td>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top" }}>
                              {sessao.workspace === FORA_DOS_WORKSPACES_TXT ? (
                                <span style={ESTILO_SEM_DADO}>{sessao.workspace}</span>
                              ) : (
                                <div style={{ display: "flex", alignItems: "center", gap: 6, whiteSpace: "nowrap" }}>
                                  <span
                                    aria-hidden="true"
                                    style={{ width: 9, height: 9, borderRadius: 2, flexShrink: 0, background: corWorkspace(sessao.workspace) }}
                                  />
                                  <span style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoSecundario }}>
                                    {sessao.workspace}
                                  </span>
                                </div>
                              )}
                            </td>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top" }}>
                              {sessao.ultimoTurnoResumo !== null ? (
                                <span style={{ fontSize: 13, color: CORES.textoSecundario, lineHeight: 1.4 }}>{sessao.ultimoTurnoResumo}</span>
                              ) : (
                                <span style={ESTILO_SEM_DADO}>no turn logged yet</span>
                              )}
                            </td>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top", textAlign: "right" }}>
                              {sessao.turnos !== null ? (
                                <span style={{ fontFamily: "var(--font-mono)", fontSize: 13, fontVariantNumeric: "tabular-nums" }}>{sessao.turnos}</span>
                              ) : (
                                <span style={ESTILO_SEM_DADO}>no data</span>
                              )}
                            </td>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top", textAlign: "right" }}>
                              {sessao.tokens !== null ? (
                                <>
                                  <span style={{ fontFamily: "var(--font-mono)", fontSize: 13, fontVariantNumeric: "tabular-nums" }}>
                                    {formatarTokens(sessao.tokens)}
                                  </span>
                                  {sessao.tokensSubagentes !== null && sessao.tokensSubagentes > 0 ? (
                                    <span
                                      style={{
                                        display: "block",
                                        fontFamily: "var(--font-mono)",
                                        fontSize: 12,
                                        color: CORES.textoSecundario,
                                        marginTop: 2,
                                      }}
                                    >
                                      {formatarTokens(sessao.tokensSubagentes)} in subagents
                                    </span>
                                  ) : null}
                                </>
                              ) : (
                                <span style={ESTILO_SEM_DADO}>no data</span>
                              )}
                            </td>
                            <td style={{ padding: "9px 10px", borderBottom: `1px solid ${CORES.borda}`, verticalAlign: "top", textAlign: "right" }}>
                              {sessao.custoUsd !== null ? (
                                <span style={{ fontFamily: "var(--font-mono)", fontSize: 13, fontVariantNumeric: "tabular-nums" }}>
                                  {formatarUsd(sessao.custoUsd)}
                                </span>
                              ) : sessao.modelosNaoTabelados.length > 0 ? (
                                <span style={ESTILO_SEM_DADO}>model not tabulated</span>
                              ) : (
                                <span style={ESTILO_SEM_DADO}>cost not estimable</span>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            </details>

            <footer
              style={{
                marginTop: 26,
                paddingTop: 12,
                borderTop: `1px solid ${CORES.borda}`,
                fontFamily: "var(--font-mono)",
                fontSize: 12,
                color: CORES.textoSecundario,
                lineHeight: 1.65,
              }}
            >
              <p style={{ margin: "0 0 3px" }}>
                The 4 columns are the possible states: Open (confirmed live process) · Open, stalled (live process, no
                response for over 30min) · Not sure, probably closed (no reliable PID, or a reboot happened) · Closed
                (the process disappeared, or its number was recycled by another process).
              </p>
              <p style={{ margin: "0 0 3px" }}>
                The muted line under the folder path on each card is the evidence behind the state, always with an absolute time (never
                &quot;Xh ago&quot;): for example &quot;live process, no response since HH:MM&quot; or &quot;detected
                closed at HH:MM&quot;.
              </p>
              <p style={{ margin: "0 0 3px" }}>
                &quot;Open&quot; only shows up when the host process is checked by identity, never just by existence: the
                process number has to exist, be a powershell.exe, and have been born in the minute this session opened.
              </p>
              <p style={{ margin: "0 0 3px" }}>
                Each session's tokens already include what its subagents spent (separate files). The slice shows up
                below the number when it exists, disappears when it's zero.
              </p>
              <p style={{ margin: "0 0 3px" }}>
                {dados.diagnostico.anomaliasTranscript.linhasDescartadas} line(s) discarded while reading transcripts
                on this refresh. The counter stays visible on purpose: if it grows, the parser is wrong.
              </p>
              {/* Finding 6 from the Task 11 gate (2026-09-08): the other 6 anomaly
                  counters already existed in the payload (same "counted error"
                  promise, design §5.3) but died at this edge; only
                  linhasDescartadas reached the screen. A single line, no visual
                  alarm: these are low-volume counters, not errors that demand
                  immediate attention; the norm is the same as linhasDescartadas
                  above, "if it grows, look". */}
              <p style={{ margin: 0 }}>
                Other counters from this refresh: {dados.diagnostico.anomaliasTranscript.arquivosComErro} file(s) with a
                read error · {dados.diagnostico.anomaliasTranscript.divergenciasSessionId} sessionId mismatch(es)
                between subagent and parent · {dados.diagnostico.anomaliasTranscript.tokensCacheSemQuebra} cache
                token(s) without a 5m/1h split (cost slightly underestimated on those) ·{" "}
                {dados.diagnostico.identidadeErro} process identity error(s) ·{" "}
                {dados.diagnostico.semSpawnPidRegistrado} session(s) with no PID logged ·{" "}
                {dados.diagnostico.rebootInvalidouPid} session(s) invalidated by a reboot.
              </p>
            </footer>
          </section>
        </div>
      ) : null}
    </main>
  );
}
