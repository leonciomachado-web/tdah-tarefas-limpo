"use client";

import { useEffect, useState, type CSSProperties, type FormEvent, type ReactNode } from "react";
import { CORES, estiloBotao } from "./agendaUtils";
import { WORKSPACES_CONFIG } from "@/lib/config";
import { todayCivilDate } from "@/lib/today";
import {
  atalhosDePrazo, validarTarefa, validarMeta, validarObjetivo, corpoTarefa, corpoMeta, gravarObjetivo,
  type FormTarefa, type FormMeta, type FormObjetivo, type Progresso, type Post,
} from "@/lib/novo";

type Tipo = "tarefa" | "meta" | "objetivo";

const TIPOS: Record<Tipo, { rotulo: string; ajuda: string }> = {
  tarefa: { rotulo: "Task", ajuda: "One thing you do in one go. Example: send the proposal." },
  meta: { rotulo: "Goal", ajuda: "A long-term result, on the Roadmap. Example: launch the course." },
  objetivo: { rotulo: "Project", ajuda: "Work with steps. Example: article (research, write, review)." },
};

interface TarefaOpcao { id: string; title: string; status: string; deadline: string | null }
interface MetaNo { id: string; title: string; status: string; subGoals: MetaNo[] }

const achatar = (metas: MetaNo[]): MetaNo[] => metas.flatMap((m) => [m, ...achatar(m.subGoals)]);

const post: Post = async (url, corpo) => {
  const res = await fetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(corpo),
  });
  const body = await res.json().catch(() => null);
  if (!res.ok) throw new Error(body?.error ?? "Could not create it.");
  // /api/tasks responde { task }; /api/goals responde o próprio Goal.
  return (body.task ?? body).id as string;
};

const campo: CSSProperties = {
  width: "100%", padding: "6px 8px", borderRadius: 4, border: `1px solid ${CORES.borda}`,
  background: CORES.branco, color: CORES.texto, fontFamily: "inherit",
};

function Campo({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <label style={{ display: "flex", flexDirection: "column", gap: 3, fontSize: 12, color: CORES.textoSecundario }}>
      {rotulo}
      {children}
    </label>
  );
}

function lerArea(): string {
  const salva = typeof window === "undefined" ? null : window.localStorage.getItem("novo-area");
  return WORKSPACES_CONFIG.some((w) => w.id === salva) ? salva! : "pessoal";
}

export default function NovoPainel({ onClose, onCriado }: { onClose: () => void; onCriado: (aviso: string) => void }) {
  const [tipo, setTipo] = useState<Tipo>("tarefa");
  const [tarefas, setTarefas] = useState<TarefaOpcao[]>([]);
  const [metas, setMetas] = useState<MetaNo[]>([]);
  const [titulo, setTitulo] = useState("");
  const [descricao, setDescricao] = useState("");
  const [area, setArea] = useState(lerArea);
  const [prazo, setPrazo] = useState("");
  const [metaId, setMetaId] = useState("");
  const [extra, setExtra] = useState({ parentId: "", dependsOnId: "", plannedFor: "", plannedTime: "", estimateMin: "", priority: "" });
  const [etapas, setEtapas] = useState([{ title: "", deadline: "" }]);
  const [emSequencia, setEmSequencia] = useState(false);
  const [progresso, setProgresso] = useState<Progresso>({ raizId: null, etapaIds: [] });
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  useEffect(() => {
    const falha = () => setErro("I could not load the link lists. You can still create it without a link.");
    fetch("/api/tasks").then((r) => r.json())
      .then((b: { tasks: TarefaOpcao[] }) => setTarefas(b.tasks.filter((t) => t.status !== "done"))).catch(falha);
    fetch("/api/goals").then((r) => r.json())
      .then((b: { goals: MetaNo[] }) => setMetas(achatar(b.goals).filter((m) => m.status !== "arquivado"))).catch(falha);
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    document.addEventListener("keydown", esc);
    return () => document.removeEventListener("keydown", esc);
  }, [onClose]);

  // Depois de uma falha no meio, o tipo e o que já foi gravado ficam travados.
  const parcial = progresso.raizId !== null;
  const atalhos = atalhosDePrazo(todayCivilDate());

  async function criar(e: FormEvent) {
    e.preventDefault();
    const comum = { title: titulo, description: descricao };
    const fMeta: FormMeta = { ...comum, parentGoalId: metaId };
    const fTarefa: FormTarefa = { ...comum, ...extra, workspace: area, deadline: prazo, goalId: metaId };
    const fObjetivo: FormObjetivo = { ...comum, workspace: area, deadline: prazo, goalId: metaId, etapas, emSequencia };
    const invalido =
      tipo === "meta" ? validarMeta(fMeta)
      : tipo === "objetivo" ? validarObjetivo(fObjetivo)
      : validarTarefa(fTarefa, tarefas.find((t) => t.id === extra.parentId)?.deadline ?? null);
    if (invalido) { setErro(invalido); return; }

    setSalvando(true);
    setErro(null);
    try {
      if (tipo === "objetivo") {
        const r = await gravarObjetivo(fObjetivo, progresso, post);
        setProgresso(r.progresso);
        if (r.erro) {
          const feito = r.progresso.raizId ? `Already created: the project and ${r.progresso.etapaIds.length} step(s). ` : "";
          setErro(`${feito}${r.erro} Click Create to save only what is missing.`);
          if (r.progresso.raizId) onCriado("Project partly created.");
          return;
        }
      } else if (tipo === "meta") {
        await post("/api/goals", corpoMeta(fMeta));
      } else {
        await post("/api/tasks", corpoTarefa(fTarefa));
      }
      if (tipo !== "meta") window.localStorage.setItem("novo-area", area);
      onCriado(`${TIPOS[tipo].rotulo} created: ${titulo.trim()}${tipo === "meta" ? " (see the Roadmap)" : ""}`);
      onClose();
    } catch (err) {
      setErro((err as Error).message);
    } finally {
      setSalvando(false);
    }
  }

  const opcoesTarefa = tarefas.map((t) => <option key={t.id} value={t.id}>{t.title}</option>);
  const mudarExtra = (chave: keyof typeof extra) => (e: { target: { value: string } }) =>
    setExtra((x) => ({ ...x, [chave]: e.target.value }));

  return (
    <>
      <div onClick={onClose} style={{ position: "fixed", inset: 0, background: "rgba(0,0,0,0.08)", zIndex: 99 }} />
      <aside
        role="dialog"
        aria-label="New"
        style={{
          position: "fixed", top: 0, right: 0, bottom: 0, width: 380, maxWidth: "90vw", background: CORES.branco,
          borderLeft: `1px solid ${CORES.borda}`, boxShadow: "-4px 0 16px rgba(0,0,0,0.12)", zIndex: 100,
          overflowY: "auto", padding: 16,
        }}
      >
        <form onSubmit={criar} style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          <div style={{ display: "flex", gap: 4 }}>
            {(Object.keys(TIPOS) as Tipo[]).map((t) => (
              <button key={t} type="button" disabled={parcial} aria-pressed={tipo === t}
                onClick={() => { setTipo(t); setErro(null); }} style={estiloBotao({ ativo: tipo === t })}>
                {TIPOS[t].rotulo}
              </button>
            ))}
          </div>
          <p style={{ margin: 0, fontSize: 12, color: CORES.textoMuted }}>{TIPOS[tipo].ajuda}</p>

          <Campo rotulo={tipo === "tarefa" ? "What is it?" : "Name"}>
            <input autoFocus value={titulo} disabled={parcial} onChange={(e) => setTitulo(e.target.value)} style={campo} />
          </Campo>

          {tipo !== "meta" ? (
            <>
              <Campo rotulo="Area">
                <select value={area} disabled={parcial} onChange={(e) => setArea(e.target.value)} style={campo}>
                  {WORKSPACES_CONFIG.map((w) => <option key={w.id} value={w.id}>{w.id}</option>)}
                </select>
              </Campo>
              <Campo rotulo="Due date">
                <input type="date" value={prazo} disabled={parcial} onChange={(e) => setPrazo(e.target.value)} style={campo} />
              </Campo>
              <div style={{ display: "flex", gap: 4 }}>
                {([["Today", atalhos.hoje], ["Tomorrow", atalhos.amanha], ["Friday", atalhos.sexta]] as const).map(([r, d]) => (
                  <button key={r} type="button" disabled={parcial} onClick={() => setPrazo(d)} style={estiloBotao({ ativo: prazo === d })}>
                    {r}
                  </button>
                ))}
              </div>
            </>
          ) : null}

          <Campo rotulo={tipo === "meta" ? "Inside another goal (optional)" : "Goal (optional)"}>
            <select value={metaId} disabled={parcial} onChange={(e) => setMetaId(e.target.value)} style={campo}>
              <option value="">None</option>
              {metas.map((m) => <option key={m.id} value={m.id}>{m.title}</option>)}
            </select>
          </Campo>

          {tipo === "tarefa" ? (
            <Campo rotulo="Step of (optional)">
              <select value={extra.parentId} onChange={mudarExtra("parentId")} style={campo}>
                <option value="">None</option>
                {opcoesTarefa}
              </select>
            </Campo>
          ) : null}

          {tipo === "objetivo" ? (
            <>
              <span style={{ fontSize: 12, color: CORES.textoSecundario }}>
                Steps (without a date, the step uses the project's due date)
              </span>
              {etapas.map((etapa, i) => {
                // O índice gravado conta só linhas com título, como em gravarObjetivo.
                const posicao = etapas.slice(0, i).filter((x) => x.title.trim()).length;
                const gravada = etapa.title.trim() !== "" && posicao < progresso.etapaIds.length;
                const mudar = (parte: Partial<typeof etapa>) =>
                  setEtapas((xs) => xs.map((x, j) => (j === i ? { ...x, ...parte } : x)));
                return (
                  <div key={i} style={{ display: "flex", gap: 4 }}>
                    <input aria-label={`step ${i + 1}`} placeholder={`Step ${i + 1}`} value={etapa.title} disabled={gravada}
                      onChange={(e) => mudar({ title: e.target.value })} style={campo} />
                    <input type="date" aria-label={`due date of step ${i + 1}`} value={etapa.deadline} disabled={gravada}
                      onChange={(e) => mudar({ deadline: e.target.value })} style={{ ...campo, width: 140 }} />
                  </div>
                );
              })}
              <div>
                <button type="button" onClick={() => setEtapas((xs) => [...xs, { title: "", deadline: "" }])} style={estiloBotao()}>
                  + step
                </button>
              </div>
            </>
          ) : null}

          {tipo === "meta" ? (
            <Campo rotulo="Description (optional)">
              <textarea rows={3} value={descricao} onChange={(e) => setDescricao(e.target.value)} style={campo} />
            </Campo>
          ) : (
            <details>
              <summary style={{ cursor: "pointer", fontSize: 12 }}>More options</summary>
              <div style={{ display: "flex", flexDirection: "column", gap: 10, marginTop: 8 }}>
                <Campo rotulo="Description">
                  <textarea rows={3} value={descricao} disabled={parcial} onChange={(e) => setDescricao(e.target.value)} style={campo} />
                </Campo>
                {tipo === "objetivo" ? (
                  <label style={{ fontSize: 12 }}>
                    <input type="checkbox" checked={emSequencia} disabled={parcial} onChange={(e) => setEmSequencia(e.target.checked)} />{" "}
                    One step after another
                  </label>
                ) : (
                  <>
                    <Campo rotulo="Day you plan to do it">
                      <input type="date" value={extra.plannedFor} onChange={mudarExtra("plannedFor")} style={campo} />
                    </Campo>
                    <Campo rotulo="Time">
                      <input type="time" value={extra.plannedTime} onChange={mudarExtra("plannedTime")} style={campo} />
                    </Campo>
                    <Campo rotulo="Duration in minutes">
                      <input inputMode="numeric" value={extra.estimateMin} onChange={mudarExtra("estimateMin")} style={campo} />
                    </Campo>
                    <Campo rotulo="Priority">
                      <select value={extra.priority} onChange={mudarExtra("priority")} style={campo}>
                        <option value="">None</option>
                        <option value="alta">High</option>
                        <option value="media">Medium</option>
                        <option value="baixa">Low</option>
                      </select>
                    </Campo>
                    <Campo rotulo="Can only start after">
                      <select value={extra.dependsOnId} onChange={mudarExtra("dependsOnId")} style={campo}>
                        <option value="">Nothing</option>
                        {opcoesTarefa}
                      </select>
                    </Campo>
                  </>
                )}
              </div>
            </details>
          )}

          {erro ? <p role="alert" style={{ margin: 0, color: CORES.vermelho, fontSize: 13 }}>{erro}</p> : null}
          <div style={{ display: "flex", gap: 6, justifyContent: "flex-end" }}>
            <button type="button" onClick={onClose} style={estiloBotao()}>Cancel</button>
            <button type="submit" disabled={salvando} style={estiloBotao({ ativo: true })}>
              {salvando ? "Creating…" : "Create"}
            </button>
          </div>
        </form>
      </aside>
    </>
  );
}
