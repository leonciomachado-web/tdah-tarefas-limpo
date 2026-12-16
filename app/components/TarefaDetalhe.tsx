"use client";

import { useEffect, useState } from "react";
import type { TarefaAgenda } from "./agendaTypes";
import { corWorkspace, estiloBotao, CORES } from "./agendaUtils";
import { WORKSPACES, STATUSES, PRIORITIES } from "@/lib/validation";
import IconePasta from "./IconePasta";
import IconeTerminal from "./IconeTerminal";
import { abrirPasta } from "./abrirPasta";
import { abrirClaude } from "./abrirClaude";

interface TarefaDetalheProps {
  tarefa: TarefaAgenda;
  todasTarefas: TarefaAgenda[];
  onClose: () => void;
  onSave: (id: string, patch: Record<string, unknown>) => Promise<{ ok: boolean; error?: string }>;
  onAbrirDetalhe: (id: string) => void;
}

interface TaskEvento {
  id: string;
  campo: string;
  valorAntigo: string | null;
  valorNovo: string | null;
  origem: string;
  createdAt: string;
}

const ROTULO_CAMPO: Record<string, string> = {
  criada: "created",
  title: "title",
  description: "description",
  workspace: "workspace",
  status: "status",
  priority: "priority",
  plannedFor: "planned for",
  plannedTime: "planned time",
  deadline: "fatal deadline",
  deadlineTime: "deadline time",
  estimateMin: "estimate",
  sourcePath: "folder",
  parentId: "parent task",
  dependsOnId: "depends on",
  order: "order",
};

function formatarDataHora(iso: string): string {
  const d = new Date(iso);
  return d.toLocaleString("pt-BR", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
}

const campoStyle: React.CSSProperties = {
  width: "100%",
  fontFamily: "var(--font-sans)",
  fontSize: 13,
  padding: "5px 7px",
  borderRadius: 3,
  border: `1px solid ${CORES.borda}`,
  color: CORES.texto,
  background: CORES.branco,
  boxSizing: "border-box",
};

const rotuloStyle: React.CSSProperties = {
  display: "block",
  fontFamily: "var(--font-mono)",
  fontSize: 10,
  fontWeight: 700,
  letterSpacing: "0.04em",
  textTransform: "uppercase",
  color: CORES.textoMuted,
  marginBottom: 3,
};

// Full-edit side panel (opens on clicking a TarefaCard). Each field saves on
// its own on blur/change, same direct-manipulation principle as the rest of
// the app (drag changes plannedFor right away, checkbox completes right
// away); there's no global "Save" button nor an "unsaved changes" state.
export default function TarefaDetalhe({ tarefa, todasTarefas, onClose, onSave, onAbrirDetalhe }: TarefaDetalheProps) {
  const [titulo, setTitulo] = useState(tarefa.title);
  const [salvando, setSalvando] = useState(false);
  const [erroPasta, setErroPasta] = useState<string | null>(null);
  const [abrindo, setAbrindo] = useState(false);
  const [eventos, setEventos] = useState<TaskEvento[]>([]);
  const [erroSalvar, setErroSalvar] = useState<string | null>(null);
  const [carregandoHistorico, setCarregandoHistorico] = useState(false);

  // The task can change (user clicks another card, or a parent/subtask
  // link) without the panel unmounting; resyncs the local field.
  useEffect(() => setTitulo(tarefa.title), [tarefa.id, tarefa.title]);

  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") onClose();
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  async function carregarHistorico() {
    setCarregandoHistorico(true);
    try {
      const res = await fetch(`/api/tasks/${tarefa.id}/eventos`);
      if (!res.ok) {
        console.error("carregarHistorico: non-ok response", res.status);
        return;
      }
      const body: { eventos: TaskEvento[] } = await res.json();
      setEventos(body.eventos);
    } catch (err) {
      // Doesn't propagate to the rest of the panel (history is secondary),
      // but logs it, otherwise a failure here stays invisible even at scale.
      console.error("carregarHistorico: network/fetch failure", err);
    } finally {
      setCarregandoHistorico(false);
    }
  }

  useEffect(() => {
    carregarHistorico();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tarefa.id]);

  async function salvar(patch: Record<string, unknown>) {
    setSalvando(true);
    setErroSalvar(null);
    try {
      const resultado = await onSave(tarefa.id, patch);
      if (!resultado.ok) {
        setErroSalvar(resultado.error ?? "could not save; try again");
        return;
      }
      await carregarHistorico();
    } catch {
      setErroSalvar("could not save; try again");
    } finally {
      setSalvando(false);
    }
  }

  async function handleAbrirPasta() {
    if (!tarefa.sourcePath) return;
    setAbrindo(true);
    setErroPasta(null);
    try {
      const resultado = await abrirPasta(tarefa.id);
      if (!resultado.ok) setErroPasta(resultado.error ?? "could not open the folder");
    } finally {
      setAbrindo(false);
    }
  }

  async function handleAbrirClaude() {
    if (!tarefa.sourcePath) return;
    setAbrindo(true);
    setErroPasta(null);
    try {
      const resultado = await abrirClaude(tarefa.id);
      if (!resultado.ok) {
        setErroPasta(resultado.error ?? "could not open Claude Code");
      }
    } finally {
      setAbrindo(false);
    }
  }

  const subtarefas = todasTarefas.filter((t) => t.parentId === tarefa.id);
  const paiTarefa = tarefa.parentId ? todasTarefas.find((t) => t.id === tarefa.parentId) : null;
  const bloqueadoPor = tarefa.dependsOnId ? todasTarefas.find((t) => t.id === tarefa.dependsOnId) : null;
  const bloqueia = todasTarefas.filter((t) => t.dependsOnId === tarefa.id);

  const outrasTarefas = todasTarefas.filter((t) => t.id !== tarefa.id);

  return (
    <>
      <div
        onClick={onClose}
        style={{ position: "fixed", inset: 0, background: "rgba(0,0,0,0.08)", zIndex: 99 }}
      />
      <aside
        style={{
          position: "fixed",
          top: 0,
          right: 0,
          bottom: 0,
          width: 380,
          maxWidth: "90vw",
          background: CORES.branco,
          borderLeft: `1px solid ${CORES.borda}`,
          boxShadow: "-4px 0 16px rgba(0,0,0,0.12)",
          zIndex: 100,
          overflowY: "auto",
          padding: 16,
        }}
      >
        <div style={{ display: "flex", justifyContent: "space-between", alignItems: "flex-start", marginBottom: 12 }}>
          <span
            style={{
              fontFamily: "var(--font-mono)",
              fontSize: 10,
              fontWeight: 700,
              padding: "2px 6px",
              borderRadius: 3,
              color: CORES.branco,
              background: corWorkspace(tarefa.workspace),
            }}
          >
            {tarefa.workspace}
          </span>
          <button onClick={onClose} aria-label="close" style={{ fontSize: 16, lineHeight: 1, color: CORES.textoMuted }}>
            ✕
          </button>
        </div>

        {tarefa.status !== "done" ? (
          <button
            onClick={() => salvar({ status: "done" })}
            disabled={salvando}
            style={{
              ...estiloBotao({ ativo: true, cor: CORES.verde }),
              width: "100%",
              marginBottom: 12,
              padding: "7px 0",
            }}
          >
            Mark as done
          </button>
        ) : null}

        {tarefa.status !== "done" ? (
          <button
            onClick={() => salvar({ adiar: true })}
            disabled={salvando}
            title="postpone to the next day (stops the timer)"
            aria-label="postpone to the next day (stops the timer)"
            style={{
              ...estiloBotao({ cor: CORES.ambar }),
              width: "100%",
              marginBottom: 12,
              padding: "7px 0",
            }}
          >
            Postpone to tomorrow
          </button>
        ) : (
          <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 8, marginBottom: 12 }}>
            <p style={{ fontSize: 12, color: CORES.verde, margin: 0 }}>
              ✓ done{tarefa.completedAt ? ` on ${formatarDataHora(tarefa.completedAt)}` : ""}
            </p>
            <button
              onClick={() => salvar({ status: "todo" })}
              disabled={salvando}
              title="revert: back to pending, doesn't reopen the timer"
              style={{ ...estiloBotao(), padding: "3px 8px", fontSize: 11, flexShrink: 0 }}
            >
              revert
            </button>
          </div>
        )}

        <textarea
          value={titulo}
          onChange={(e) => setTitulo(e.target.value)}
          onBlur={() => {
            const limpo = titulo.trim();
            if (limpo && limpo !== tarefa.title) salvar({ title: limpo });
            else setTitulo(tarefa.title);
          }}
          rows={2}
          style={{ ...campoStyle, fontSize: 15, fontWeight: 600, resize: "vertical", marginBottom: 12 }}
        />

        <div style={{ marginBottom: 12 }}>
          <label style={rotuloStyle}>Description</label>
          <textarea
            defaultValue={tarefa.description ?? ""}
            key={tarefa.id + ":desc"}
            onBlur={(e) => {
              const valor = e.target.value.trim() || null;
              if (valor !== (tarefa.description ?? null)) salvar({ description: valor });
            }}
            rows={4}
            placeholder="no description"
            style={{ ...campoStyle, resize: "vertical" }}
          />
        </div>

        <div style={{ marginBottom: 12 }}>
          <label style={rotuloStyle}>Folder (full path)</label>
          <div style={{ display: "flex", gap: 6 }}>
            <input
              type="text"
              defaultValue={tarefa.sourcePath ?? ""}
              key={tarefa.id + ":sourcePath"}
              placeholder="e.g.: E:\work\financas\casos\my-case"
              onBlur={(e) => {
                const valor = e.target.value.trim() || null;
                if (valor !== (tarefa.sourcePath ?? null)) salvar({ sourcePath: valor });
              }}
              style={{ ...campoStyle, flex: 1 }}
            />
            {tarefa.sourcePath ? (
              <button
                onClick={handleAbrirPasta}
                disabled={abrindo}
                title={`open: ${tarefa.sourcePath}`}
                style={{ ...estiloBotao(), display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }}
              >
                <IconePasta /> open
              </button>
            ) : null}
            {tarefa.sourcePath ? (
              <button
                onClick={handleAbrirClaude}
                disabled={abrindo}
                title="resume in Claude Code (new session, from the handoff)"
                style={{ ...estiloBotao(), display: "flex", alignItems: "center", gap: 4, flexShrink: 0 }}
              >
                <IconeTerminal /> resume
              </button>
            ) : null}
          </div>
          {erroPasta ? <p style={{ fontSize: 11, color: CORES.vermelho, margin: "3px 0 0" }}>{erroPasta}</p> : null}
        </div>

        <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10, marginBottom: 12 }}>
          <div>
            <label style={rotuloStyle}>Workspace</label>
            <select
              value={tarefa.workspace}
              onChange={(e) => salvar({ workspace: e.target.value })}
              style={campoStyle}
            >
              {WORKSPACES.map((w) => (
                <option key={w} value={w}>
                  {w}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label style={rotuloStyle}>Status</label>
            <select value={tarefa.status} onChange={(e) => salvar({ status: e.target.value })} style={campoStyle}>
              {STATUSES.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label style={rotuloStyle}>Priority</label>
            <select
              value={tarefa.priority ?? ""}
              onChange={(e) => salvar({ priority: e.target.value || null })}
              style={campoStyle}
            >
              <option value="">—</option>
              {PRIORITIES.map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </select>
          </div>
          <div>
            <label style={rotuloStyle}>Estimate (min)</label>
            <input
              type="number"
              min={0}
              step={5}
              defaultValue={tarefa.estimateMin ?? ""}
              key={tarefa.id + ":estimate"}
              onBlur={(e) => {
                const valor = e.target.value === "" ? null : Number(e.target.value);
                if (valor !== tarefa.estimateMin) salvar({ estimateMin: valor });
              }}
              style={campoStyle}
            />
          </div>
        </div>

        <fieldset style={{ border: `1px solid ${CORES.borda}`, borderRadius: 4, padding: 10, marginBottom: 12 }}>
          <legend style={{ ...rotuloStyle, marginBottom: 0 }}>Planned</legend>
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10, marginTop: 6 }}>
            <input
              type="date"
              defaultValue={tarefa.plannedFor ?? ""}
              key={tarefa.id + ":plannedFor"}
              // A recurring task's days come from its rule. Stays editable
              // only if a date is already there, so it can be cleared.
              disabled={Boolean(tarefa.frequency) && !tarefa.plannedFor}
              title={tarefa.frequency ? "recurring task: its days come from the recurrence rule" : undefined}
              onBlur={(e) => {
                const valor = e.target.value || null;
                if (valor !== tarefa.plannedFor) salvar({ plannedFor: valor });
              }}
              style={campoStyle}
            />
            <input
              type="time"
              defaultValue={tarefa.plannedTime ?? ""}
              key={tarefa.id + ":plannedTime"}
              onBlur={(e) => {
                const valor = e.target.value || null;
                if (valor !== tarefa.plannedTime) salvar({ plannedTime: valor });
              }}
              style={campoStyle}
            />
          </div>
        </fieldset>

        <fieldset style={{ border: `1px solid ${CORES.vermelho}`, borderRadius: 4, padding: 10, marginBottom: 12 }}>
          <legend style={{ ...rotuloStyle, marginBottom: 0, color: CORES.vermelho }}>Fatal deadline</legend>
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10, marginTop: 6 }}>
            <input
              type="date"
              defaultValue={tarefa.deadline ?? ""}
              key={tarefa.id + ":deadline"}
              onBlur={(e) => {
                const valor = e.target.value || null;
                if (valor !== tarefa.deadline) salvar({ deadline: valor });
              }}
              style={campoStyle}
            />
            <input
              type="time"
              defaultValue={tarefa.deadlineTime ?? ""}
              key={tarefa.id + ":deadlineTime"}
              onBlur={(e) => {
                const valor = e.target.value || null;
                if (valor !== tarefa.deadlineTime) salvar({ deadlineTime: valor });
              }}
              style={campoStyle}
            />
          </div>
        </fieldset>

        <div style={{ marginBottom: 12 }}>
          <label style={rotuloStyle}>Parent task</label>
          <select
            value={tarefa.parentId ?? ""}
            onChange={(e) => salvar({ parentId: e.target.value || null })}
            style={campoStyle}
          >
            <option value="">none</option>
            {outrasTarefas.map((t) => (
              <option key={t.id} value={t.id}>
                {t.title}
              </option>
            ))}
          </select>
          {paiTarefa ? (
            <button
              onClick={() => onAbrirDetalhe(paiTarefa.id)}
              style={{ fontSize: 11, color: CORES.textoSecundario, marginTop: 3, textDecoration: "underline" }}
            >
              open &quot;{paiTarefa.title}&quot;
            </button>
          ) : null}
        </div>

        <div style={{ marginBottom: 12 }}>
          <label style={rotuloStyle}>Depends on</label>
          <select
            value={tarefa.dependsOnId ?? ""}
            onChange={(e) => salvar({ dependsOnId: e.target.value || null })}
            style={campoStyle}
          >
            <option value="">none</option>
            {outrasTarefas.map((t) => (
              <option key={t.id} value={t.id}>
                {t.title}
              </option>
            ))}
          </select>
          {bloqueadoPor ? (
            <button
              onClick={() => onAbrirDetalhe(bloqueadoPor.id)}
              style={{ fontSize: 11, color: CORES.textoSecundario, marginTop: 3, textDecoration: "underline" }}
            >
              open &quot;{bloqueadoPor.title}&quot; {bloqueadoPor.status !== "done" ? "(not done yet; blocks this one)" : ""}
            </button>
          ) : null}
        </div>

        {subtarefas.length > 0 ? (
          <div style={{ marginBottom: 12 }}>
            <label style={rotuloStyle}>Subtasks ({subtarefas.length})</label>
            {subtarefas.map((t) => (
              <button
                key={t.id}
                onClick={() => onAbrirDetalhe(t.id)}
                style={{
                  display: "block",
                  width: "100%",
                  textAlign: "left",
                  fontSize: 12,
                  padding: "3px 0",
                  color: t.status === "done" ? CORES.textoMuted : CORES.texto,
                  textDecoration: t.status === "done" ? "line-through" : "none",
                }}
              >
                {t.title}
              </button>
            ))}
          </div>
        ) : null}

        {bloqueia.length > 0 ? (
          <div style={{ marginBottom: 12 }}>
            <label style={rotuloStyle}>Blocks ({bloqueia.length})</label>
            {bloqueia.map((t) => (
              <button
                key={t.id}
                onClick={() => onAbrirDetalhe(t.id)}
                style={{ display: "block", width: "100%", textAlign: "left", fontSize: 12, padding: "3px 0", color: CORES.texto }}
              >
                {t.title}
              </button>
            ))}
          </div>
        ) : null}

        {salvando ? <p style={{ fontSize: 11, color: CORES.textoMuted }}>saving…</p> : null}
        {erroSalvar ? <p style={{ fontSize: 11, color: CORES.vermelho }}>{erroSalvar}</p> : null}

        <div style={{ marginTop: 16, paddingTop: 12, borderTop: `1px solid ${CORES.borda}` }}>
          <label style={rotuloStyle}>History</label>
          {carregandoHistorico && eventos.length === 0 ? (
            <p style={{ fontSize: 12, color: CORES.textoMuted }}>loading…</p>
          ) : eventos.length === 0 ? (
            <p style={{ fontSize: 12, color: CORES.textoMuted }}>no events recorded yet.</p>
          ) : (
            <ul style={{ listStyle: "none", margin: 0, padding: 0 }}>
              {eventos.map((ev) => (
                <li
                  key={ev.id}
                  style={{
                    fontSize: 12,
                    padding: "5px 0",
                    borderBottom: `1px solid ${CORES.borda}`,
                    color: CORES.textoSecundario,
                  }}
                >
                  <span style={{ fontFamily: "var(--font-mono)", color: CORES.textoMuted }}>
                    {formatarDataHora(ev.createdAt)} · {ev.origem}
                  </span>
                  <br />
                  {ev.campo === "criada" ? (
                    <>created: &quot;{ev.valorNovo}&quot;</>
                  ) : (
                    <>
                      {ROTULO_CAMPO[ev.campo] ?? ev.campo}: {ev.valorAntigo ?? "—"} → {ev.valorNovo ?? "—"}
                    </>
                  )}
                </li>
              ))}
            </ul>
          )}
        </div>
      </aside>
    </>
  );
}
