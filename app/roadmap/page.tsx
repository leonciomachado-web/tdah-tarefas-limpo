"use client";

import { useEffect, useMemo, useState } from "react";
import Link from "next/link";
import GoalCard, { type GoalArvore } from "../components/GoalCard";
import { CORES, estiloBotao, estiloEtiqueta } from "../components/agendaUtils";
import { useZoomNivel, NIVEIS_ZOOM } from "../components/useZoomNivel";

const STATUS_FILTROS = ["ativo", "pausado", "concluido", "arquivado"] as const;
const ROTULO_FILTRO: Record<(typeof STATUS_FILTROS)[number], string> = {
  ativo: "active",
  pausado: "paused",
  concluido: "done",
  arquivado: "archived",
};

// Flattens the tree (goal + subGoals recursively) to allow filtering by
// status at any level; an `ativo` Goal can have a `pausado` subGoal and
// vice versa, and the filter should show each one by its own status, not
// hide the whole tree because of the root's status.
function achatarGoals(goals: GoalArvore[]): GoalArvore[] {
  return goals.flatMap((g) => [g, ...achatarGoals(g.subGoals)]);
}

export default function RoadmapPage() {
  const [nivelZoom] = useZoomNivel();
  const [goals, setGoals] = useState<GoalArvore[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [filtro, setFiltro] = useState<(typeof STATUS_FILTROS)[number]>("ativo");
  const [formAberto, setFormAberto] = useState(false);
  const [novoTitulo, setNovoTitulo] = useState("");
  const [novaDescricao, setNovaDescricao] = useState("");
  const [novoPaiId, setNovoPaiId] = useState("");
  const [salvando, setSalvando] = useState(false);
  const [erroForm, setErroForm] = useState<string | null>(null);

  async function carregar() {
    try {
      const res = await fetch("/api/goals");
      if (!res.ok) {
        setErro("Could not load goals.");
        return;
      }
      const body: { goals: GoalArvore[] } = await res.json();
      setGoals(body.goals);
      setErro(null);
    } catch {
      setErro("Could not load goals.");
    }
  }

  useEffect(() => {
    carregar();
  }, []);

  // Only ROOTS whose own status matches the filter are listed at the top
  // level; a subGoal with a status different from the root stays visible
  // inside its expanded card (GoalCard doesn't filter subGoals on its own),
  // simple enough for this phase (design §4: status filter is about "what
  // shows up in the list", not pruning the tree).
  const goalsFiltrados = useMemo(() => (goals ?? []).filter((g) => g.status === filtro), [goals, filtro]);

  // List to populate the form's parent-Goal selector: all Goals at any
  // level/status (you may want to create a sub-goal inside a paused Goal,
  // for example).
  const todosGoalsParaSelect = useMemo(() => achatarGoals(goals ?? []), [goals]);

  async function handleCriarGoal() {
    setSalvando(true);
    setErroForm(null);
    try {
      const res = await fetch("/api/goals", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          title: novoTitulo,
          description: novaDescricao || undefined,
          parentGoalId: novoPaiId || undefined,
        }),
      });
      if (!res.ok) {
        const body = await res.json().catch(() => null);
        setErroForm(body?.error ?? "Could not create the goal.");
        return;
      }
      setNovoTitulo("");
      setNovaDescricao("");
      setNovoPaiId("");
      setFormAberto(false);
      await carregar();
    } catch {
      setErroForm("Could not create the goal.");
    } finally {
      setSalvando(false);
    }
  }

  return (
    <main style={{ maxWidth: 900, margin: "0 auto", padding: "1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
      <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 12 }}>
        <Link href="/" style={{ color: CORES.textoMuted, textDecoration: "underline" }}>
          ← back to agenda
        </Link>
      </p>

      <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 16 }}>
        <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", margin: 0 }}>
          Roadmap
        </h1>
        <div style={{ display: "flex", gap: 6, marginLeft: "auto" }}>
          {STATUS_FILTROS.map((s) => (
            <button key={s} onClick={() => setFiltro(s)} style={estiloEtiqueta({ ativo: filtro === s, cor: CORES.roxo })}>
              {ROTULO_FILTRO[s]}
            </button>
          ))}
        </div>
        <button onClick={() => setFormAberto((v) => !v)} style={estiloBotao({ ativo: formAberto, cor: CORES.roxo })}>
          + new goal
        </button>
      </div>

      {formAberto ? (
        <div
          style={{
            border: `1px solid ${CORES.roxoBordaClara}`,
            borderRadius: 6,
            padding: 10,
            marginBottom: 16,
            background: CORES.roxoFundoClaro,
            display: "flex",
            flexDirection: "column",
            gap: 6,
          }}
        >
          <input
            value={novoTitulo}
            onChange={(e) => setNovoTitulo(e.target.value)}
            placeholder="Goal title"
            style={{ padding: "6px 8px", borderRadius: 4, border: `1px solid ${CORES.borda}` }}
          />
          <textarea
            value={novaDescricao}
            onChange={(e) => setNovaDescricao(e.target.value)}
            placeholder="Description (optional)"
            rows={2}
            style={{ padding: "6px 8px", borderRadius: 4, border: `1px solid ${CORES.borda}`, fontFamily: "inherit" }}
          />
          <select
            value={novoPaiId}
            onChange={(e) => setNovoPaiId(e.target.value)}
            style={{ padding: "6px 8px", borderRadius: 4, border: `1px solid ${CORES.borda}` }}
          >
            <option value="">No parent goal (root)</option>
            {todosGoalsParaSelect.map((g) => (
              <option key={g.id} value={g.id}>
                {g.title}
              </option>
            ))}
          </select>
          {erroForm ? <p style={{ margin: 0, color: CORES.vermelho, fontSize: 13 }}>{erroForm}</p> : null}
          <div>
            <button
              onClick={handleCriarGoal}
              disabled={salvando || novoTitulo.trim() === ""}
              style={estiloBotao({ ativo: true, cor: CORES.roxo })}
            >
              {salvando ? "creating…" : "Create"}
            </button>
          </div>
        </div>
      ) : null}

      {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}
      {!goals && !erro ? <p>Loading…</p> : null}

      {goals && goalsFiltrados.length === 0 ? (
        <p style={{ color: CORES.textoMuted }}>No goals in this tab yet.</p>
      ) : null}

      {goalsFiltrados.map((g) => (
        <GoalCard key={g.id} goal={g} onConcluir={carregar} />
      ))}
    </main>
  );
}
