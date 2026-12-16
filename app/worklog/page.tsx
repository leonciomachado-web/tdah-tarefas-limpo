"use client";

import { useEffect, useState } from "react";
import { CORES } from "../components/agendaUtils";

interface WorkLogTurno {
  id: string;
  sessionId: string;
  promptId: string | null;
  cwd: string;
  workspace: string | null;
  summary: string;
  source: string;
  createdAt: string;
  promotedTaskId: string | null;
}

interface SessaoWorkLog {
  sessionId: string;
  cwd: string;
  workspace: string | null;
  turnos: WorkLogTurno[];
}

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

// `turnos` arrives sorted from most recent to oldest (the query in
// listWorkLogsBySession uses orderBy createdAt desc); to display the
// timeline in chronological order and find the FIRST turn's date, we
// reverse it here.
function turnosCronologicos(turnos: WorkLogTurno[]): WorkLogTurno[] {
  return [...turnos].reverse();
}

export default function WorklogPage() {
  const [sessoes, setSessoes] = useState<SessaoWorkLog[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [expandidas, setExpandidas] = useState<Set<string>>(new Set());

  useEffect(() => {
    let cancelado = false;
    async function carregar() {
      try {
        const res = await fetch("/api/worklog");
        if (!res.ok) {
          if (!cancelado) setErro("Could not load the timeline.");
          return;
        }
        const body: { sessoes: SessaoWorkLog[] } = await res.json();
        if (!cancelado) {
          setSessoes(body.sessoes);
          setErro(null);
        }
      } catch {
        if (!cancelado) setErro("Could not load the timeline.");
      }
    }
    carregar();
    return () => {
      cancelado = true;
    };
  }, []);

  function toggleExpandida(sessionId: string) {
    setExpandidas((prev) => {
      const next = new Set(prev);
      if (next.has(sessionId)) next.delete(sessionId);
      else next.add(sessionId);
      return next;
    });
  }

  return (
    <main style={{ maxWidth: 800, margin: "0 auto", padding: "1rem" }}>
      <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", marginBottom: 12 }}>
        Auto-log timeline
      </h1>

      {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}

      {!sessoes && !erro ? <p>Loading…</p> : null}

      {sessoes && sessoes.length === 0 ? (
        <p style={{ color: CORES.textoMuted }}>Nothing yet; no session logged.</p>
      ) : null}

      {sessoes && sessoes.length > 0 ? (
        <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {sessoes.map((sessao) => {
            const cronologicos = turnosCronologicos(sessao.turnos);
            const primeiroTurno = cronologicos[0];
            const expandida = expandidas.has(sessao.sessionId);
            return (
              <div
                key={sessao.sessionId}
                style={{ border: `1px solid ${CORES.borda}`, borderRadius: 8, padding: "10px 14px" }}
              >
                <button
                  onClick={() => toggleExpandida(sessao.sessionId)}
                  style={{
                    all: "unset",
                    cursor: "pointer",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    width: "100%",
                  }}
                  aria-expanded={expandida}
                >
                  <span>
                    <strong style={{ fontFamily: "var(--font-mono)" }}>{formatarData(primeiroTurno.createdAt)}</strong>
                    {" — "}
                    {sessao.workspace ?? "(no workspace)"}
                    {" — "}
                    {sessao.turnos.length} {sessao.turnos.length === 1 ? "turn" : "turns"}
                  </span>
                  <span>{expandida ? "▲" : "▼"}</span>
                </button>

                {expandida ? (
                  <ol style={{ marginTop: 10, paddingLeft: 20, display: "flex", flexDirection: "column", gap: 6 }}>
                    {cronologicos.map((turno) => (
                      <li key={turno.id} style={{ fontSize: 13 }}>
                        <span style={{ fontFamily: "var(--font-mono)", color: CORES.textoMuted }}>{formatarData(turno.createdAt)}</span>
                        {" — "}
                        {turno.summary}
                      </li>
                    ))}
                  </ol>
                ) : null}
              </div>
            );
          })}
        </div>
      ) : null}
    </main>
  );
}
