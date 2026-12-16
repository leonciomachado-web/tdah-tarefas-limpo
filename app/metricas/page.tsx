"use client";

import { useEffect, useMemo, useState } from "react";
import Link from "next/link";
import { CORES, corWorkspace, estiloBotao, estiloEtiqueta, formatarMin } from "../components/agendaUtils";
import { useZoomNivel, NIVEIS_ZOOM } from "../components/useZoomNivel";

// Mirrors MetricaCaso (lib/casos.ts): deliberately a local interface, not
// an `import type` from lib/, same convention as WorkLogTurno in
// app/worklog/page.tsx. This page only consumes the API response shape
// (GET /api/metricas), never imports lib/ directly (see the import
// direction rule documented at the top of lib/casos.ts, which isn't about
// app/, but the spirit: 1 source of truth in JSON, not 2 copies of the
// same type coupled by import); if the API's shape changes, the error
// shows up here, not silently in an `any` field.
interface MetricaCaso {
  raizId: string;
  titulo: string;
  workspace: string;
  processo: string | null;
  abertoAt: string;
  iniciadoAt: string | null;
  entregueAt: string | null;
  tempoDecorridoMs: number | null;
  tempoTrabalhoAtivoMs: number;
  temTimer: boolean;
  qtdTarefas: number;
  etapasConcluidas: number;
}

type CriterioOrdenacao = "decorrido" | "ativo";

const FORMATADOR_DATA = new Intl.DateTimeFormat("pt-BR", {
  timeZone: "America/Sao_Paulo",
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

function formatarData(iso: string): string {
  return FORMATADOR_DATA.format(new Date(iso));
}

// Formats milliseconds as "Xd Yh" past 1 day, or "XhYY" (same format as
// formatarMin/agendaUtils.ts) within a day; display formatting only, no
// business calculation (the ms already comes ready from the API; this
// function doesn't add or subtract anything beyond a unit conversion).
function formatarDuracaoMs(ms: number): string {
  const totalMin = Math.round(ms / 60000);
  const dias = Math.floor(totalMin / (60 * 24));
  if (dias > 0) {
    const horasRestantes = Math.floor((totalMin % (60 * 24)) / 60);
    return `${dias}d ${horasRestantes}h`;
  }
  return formatarMin(totalMin);
}

// The THREE non-negotiable honesties of the design (§2.1/§2.4, mirrored in
// lib/casos.ts); each one becomes an isolated `if` here, never a generic
// fallback like `?? "0h"`, precisely so it can't silently degenerate into a
// lie if the field comes back undefined by mistake.
function textoTempoDecorrido(caso: MetricaCaso): string {
  if (caso.entregueAt === null) return "in progress";
  if (caso.tempoDecorridoMs === null) return "in progress"; // redundant defense; should never happen with entregueAt filled in
  return formatarDuracaoMs(caso.tempoDecorridoMs);
}

function textoTempoTrabalhoAtivo(caso: MetricaCaso): string {
  if (!caso.temTimer) return "no timer logged";
  return formatarDuracaoMs(caso.tempoTrabalhoAtivoMs);
}

function textoMarco(iso: string | null): string {
  if (iso === null) return "—";
  return formatarData(iso);
}

function ordenarCasos(casos: MetricaCaso[], criterio: CriterioOrdenacao): MetricaCaso[] {
  const campo: keyof MetricaCaso = criterio === "decorrido" ? "tempoDecorridoMs" : "tempoTrabalhoAtivoMs";
  return [...casos].sort((a, b) => {
    const aMs = a[campo] as number | null;
    const bMs = b[campo] as number | null;
    if (aMs === null && bMs === null) return 0;
    if (aMs === null) return 1; // null (in progress / no timer) always last
    if (bMs === null) return -1;
    return bMs - aMs;
  });
}

export default function MetricasPage() {
  const [nivelZoom] = useZoomNivel();
  const [casos, setCasos] = useState<MetricaCaso[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [criterio, setCriterio] = useState<CriterioOrdenacao>("decorrido");

  useEffect(() => {
    let cancelado = false;
    async function carregar() {
      try {
        const res = await fetch("/api/metricas");
        if (!res.ok) {
          if (!cancelado) setErro("Could not load metrics.");
          return;
        }
        const body: { casos: MetricaCaso[] } = await res.json();
        if (!cancelado) {
          setCasos(body.casos);
          setErro(null);
        }
      } catch {
        if (!cancelado) setErro("Could not load metrics.");
      }
    }
    carregar();
    return () => {
      cancelado = true;
    };
  }, []);

  const casosOrdenados = useMemo(() => (casos ? ordenarCasos(casos, criterio) : []), [casos, criterio]);

  return (
    <main style={{ maxWidth: 800, margin: "0 auto", padding: "1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
      <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", marginBottom: 4 }}>
        Case metrics
      </h1>
      <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 12 }}>
        <Link href="/" style={{ color: CORES.textoMuted, textDecoration: "underline" }}>
          ← back to agenda
        </Link>
      </p>

      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 14 }}>
        <span style={{ fontSize: 12, color: CORES.textoMuted }}>Sort by:</span>
        <button onClick={() => setCriterio("decorrido")} style={estiloBotao({ ativo: criterio === "decorrido" })}>
          Elapsed time
        </button>
        <button onClick={() => setCriterio("ativo")} style={estiloBotao({ ativo: criterio === "ativo" })}>
          Active work time
        </button>
      </div>

      {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}

      {!casos && !erro ? <p>Loading…</p> : null}

      {casos && casos.length === 0 ? (
        <p style={{ color: CORES.textoMuted }}>No cases yet; a case needs at least one subtask.</p>
      ) : null}

      {casos && casos.length > 0 ? (
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {casosOrdenados.map((caso) => (
            <div key={caso.raizId} style={{ border: `1px solid ${CORES.borda}`, borderRadius: 8, padding: "10px 14px" }}>
              <div style={{ display: "flex", alignItems: "baseline", gap: 8, flexWrap: "wrap", marginBottom: 8 }}>
                <strong style={{ fontSize: 14 }}>{caso.titulo}</strong>
                {caso.processo ? (
                  <span style={{ fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoMuted }}>
                    {caso.processo}
                  </span>
                ) : null}
                <span style={estiloEtiqueta({ cor: corWorkspace(caso.workspace) })}>{caso.workspace}</span>
              </div>

              {/* Decomposition progress (Task 1, Phase D); etapasConcluidas
                  counts the root itself if it's done (same convention as
                  qtdTarefas, see lib/casos.ts). Link to the decomposition
                  detail screen, reusing raizDoCaso/tarefasDoCaso as-is. */}
              <div style={{ display: "flex", alignItems: "center", gap: 10, marginBottom: 8, fontSize: 12 }}>
                <span style={{ color: CORES.textoSecundario }}>
                  {caso.etapasConcluidas} of {caso.qtdTarefas} steps done
                </span>
                <Link href={`/objetivos/${caso.raizId}`} style={{ color: CORES.roxo, textDecoration: "underline" }}>
                  view steps →
                </Link>
              </div>

              {/* The two numbers side by side, unambiguously named; never
                  merged into one generic label like "time", which would
                  invite confusing "how much elapsed" with "how much work
                  was done". */}
              <div style={{ display: "flex", gap: 24, marginBottom: 10 }}>
                <div>
                  <div style={{ fontSize: 11, color: CORES.textoMuted, textTransform: "uppercase", letterSpacing: "0.03em" }}>
                    Elapsed time
                  </div>
                  <div style={{ fontFamily: "var(--font-mono)", fontSize: 16 }}>{textoTempoDecorrido(caso)}</div>
                </div>
                <div>
                  <div style={{ fontSize: 11, color: CORES.textoMuted, textTransform: "uppercase", letterSpacing: "0.03em" }}>
                    Active work time
                  </div>
                  <div style={{ fontFamily: "var(--font-mono)", fontSize: 16 }}>{textoTempoTrabalhoAtivo(caso)}</div>
                </div>
              </div>

              {/* Timeline of the 3 milestones. "Found the request" carries the
                  proxy note permanently alongside it, in the UI itself, not
                  just in a code comment (lib/casos.ts honesty 1), because
                  it's `raiz.createdAt`, and the real detection happens
                  earlier, in the external integration. */}
              <ol
                style={{
                  display: "flex",
                  flexDirection: "column",
                  gap: 3,
                  fontSize: 12,
                  paddingLeft: 16,
                  margin: 0,
                  color: CORES.textoSecundario,
                }}
              >
                <li>
                  opened: <span style={{ fontFamily: "var(--font-mono)" }}>{textoMarco(caso.abertoAt)}</span>{" "}
                  <span style={{ color: CORES.textoMuted, fontStyle: "italic" }}>
                    (proxy: this task's creation date in the app; the real detection happens earlier, in the integration)
                  </span>
                </li>
                <li>
                  started: <span style={{ fontFamily: "var(--font-mono)" }}>{textoMarco(caso.iniciadoAt)}</span>
                </li>
                <li>
                  {/* Timeline uses an explicit "—" when missing (the "non
                      negotiable" rule from Step 1/2 of the brief), not "in
                      progress"; that text already lives in the "Elapsed
                      time" stat above. Here, same "—" convention as the
                      other two milestones, via textoMarco. */}
                  delivered: <span style={{ fontFamily: "var(--font-mono)" }}>{textoMarco(caso.entregueAt)}</span>
                </li>
              </ol>
            </div>
          ))}
        </div>
      ) : null}

      {/* Fixed footer note (not conditional on any specific case);
          "active work time" is a FLOOR, not a complete measurement
          (lib/casos.ts honesty 2): only what went through "resume in
          Claude Code". */}
      <p style={{ fontSize: 11, color: CORES.textoMuted, marginTop: 16, borderTop: `1px solid ${CORES.borda}`, paddingTop: 10 }}>
        &quot;Active work time&quot; is a floor, not a complete measurement: it only counts what went through
        &quot;resume in Claude Code&quot;. Reading PDFs, calls, and writing outside the app aren't included in the sum.
      </p>
    </main>
  );
}
