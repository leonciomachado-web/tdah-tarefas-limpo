"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { DndContext } from "@dnd-kit/core";
import TarefaCard from "../components/TarefaCard";
import TarefaDetalhe from "../components/TarefaDetalhe";
import { useZoomNivel, NIVEIS_ZOOM } from "../components/useZoomNivel";
import { CORES } from "../components/agendaUtils";
import type { TarefaAgenda } from "../components/agendaTypes";

// Two things on this page that the main agenda doesn't cover (found during
// the 07/30 red/blue audit): (1) reviewing what's already been done;
// `status:"done"` never shows up in `view=agenda`, it disappears without a
// trace; (2) searching by word in title/description, across ALL tasks
// (including done ones; that's exactly why this search exists, to find old
// stuff). With no `query` typed, it shows recently done tasks; with a
// `query`, it shows the search result (which can include open tasks too;
// the search doesn't filter by status).
export default function HistoricoPage() {
  const [nivelZoom] = useZoomNivel();
  const [query, setQuery] = useState("");
  const [resultados, setResultados] = useState<TarefaAgenda[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [tarefaSelecionadaId, setTarefaSelecionadaId] = useState<string | null>(null);

  async function carregar(q: string) {
    try {
      const url = q.trim() ? `/api/tasks?view=busca&q=${encodeURIComponent(q.trim())}` : `/api/tasks?view=concluidas`;
      const res = await fetch(url);
      if (!res.ok) {
        setErro("Could not load.");
        return;
      }
      const body: { tasks: TarefaAgenda[] } = await res.json();
      setResultados(body.tasks);
      setErro(null);
    } catch {
      setErro("Could not load.");
    }
  }

  // Simple debounce; avoids 1 fetch per keystroke.
  useEffect(() => {
    const t = setTimeout(() => carregar(query), 250);
    return () => clearTimeout(t);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [query]);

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
        return { ok: false, error: b?.error ?? "Could not save." };
      }
      await carregar(query);
      return { ok: true };
    } catch {
      return { ok: false, error: "Could not save." };
    }
  }

  const tarefaSelecionada = resultados?.find((t) => t.id === tarefaSelecionadaId) ?? null;

  return (
    <DndContext>
      <main style={{ maxWidth: 800, margin: "0 auto", padding: "1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
        <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", marginBottom: 4 }}>
          History and search
        </h1>
        <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 12 }}>
          <Link href="/" style={{ color: CORES.textoMuted, textDecoration: "underline" }}>
            ← back to agenda
          </Link>
        </p>

        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Search by word in title or description…"
          autoFocus
          style={{
            width: "100%",
            fontFamily: "var(--font-sans)",
            fontSize: 14,
            padding: "8px 10px",
            borderRadius: 4,
            border: `1px solid ${CORES.borda}`,
            color: CORES.texto,
            background: CORES.branco,
            boxSizing: "border-box",
            marginBottom: 14,
          }}
        />

        <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 8 }}>
          {query.trim() ? "Search result (all tasks, any status)." : "Recently done."}
        </p>

        {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}

        {!resultados && !erro ? <p>Loading…</p> : null}

        {resultados && resultados.length === 0 ? (
          <p style={{ color: CORES.textoMuted }}>
            {query.trim() ? "Nothing found." : "No tasks done yet."}
          </p>
        ) : null}

        {resultados && resultados.length > 0 ? (
          <div>
            {resultados.map((t) => (
              <TarefaCard key={t.id} tarefa={t} arrastavel={false} onAbrirDetalhe={setTarefaSelecionadaId} />
            ))}
          </div>
        ) : null}

        {tarefaSelecionada ? (
          <TarefaDetalhe
            tarefa={tarefaSelecionada}
            todasTarefas={resultados ?? []}
            onClose={() => setTarefaSelecionadaId(null)}
            onSave={handleSalvarDetalhe}
            onAbrirDetalhe={setTarefaSelecionadaId}
          />
        ) : null}
      </main>
    </DndContext>
  );
}
