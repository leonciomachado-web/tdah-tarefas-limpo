"use client";

// Pagina /orquestrador (Fatia 1): espelho SO DE LEITURA do quadro do
// orquestrador do dia. Consome GET /api/orquestrador e /api/orquestrador/rodadas.
// Mesmo padrao de app/sessoes/page.tsx: estilo inline, CORES, consulta
// periodica so com a aba visivel. Ideias (colunas por etapa, painel lateral
// com linha do tempo) vem de quadros Kanban de agentes como o vibe-kanban;
// nenhum codigo foi copiado. Sem arrastar card, sem escrita.

import { useEffect, useRef, useState, type CSSProperties } from "react";
import Link from "next/link";
import { CORES, estiloBotao } from "../components/agendaUtils";
import { abrirPasta } from "../components/abrirPasta";
import CardOrquestrador, { LinhaAtividade, type Atividade, type ItemQuadro } from "../components/CardOrquestrador";

const INTERVALO_POLL_MS = 4_000;
const SEM_SINAL_MS = 10 * 60_000;

// Ordem da secao 5 do plano.
const COLUNAS: { id: string; rotulo: string; destaque?: boolean }[] = [
  { id: "triagem", rotulo: "Triagem" },
  { id: "fila", rotulo: "Fila" },
  { id: "rodando", rotulo: "Rodando" },
  { id: "verificando", rotulo: "Verificando" },
  { id: "pacote", rotulo: "Pacote de ok", destaque: true },
  { id: "so_dono", rotulo: "Só o usuário", destaque: true },
  { id: "aguardando", rotulo: "Aguardando" },
  { id: "bloqueado", rotulo: "Bloqueado" },
  { id: "feito", rotulo: "Feito" },
];

interface Rodada {
  id: string;
  sessionId: string;
  dia: string;
  fase: string;
  ondaAtual: number;
  relatorioPath: string | null;
  iniciadaEm: string;
  atualizadaEm: string;
}
interface Evento {
  id: string;
  itemId: string | null;
  tipo: string;
  texto: string;
  criadoEm: string;
}
interface Quadro {
  rodada: Rodada | null;
  itens: ItemQuadro[];
  contagem: Record<string, number>;
  eventosRecentes: Evento[];
  // Fatia 2. Opcionais: um server.exe da Fatia 1 não os manda.
  subagentesSemCard?: Atividade[];
  aguardandoAprovacao?: { desde: string } | null;
}

function hhmm(iso: string): string {
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? "" : d.toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });
}

const ROTULO_FASE: Record<string, string> = {
  triagem: "Triagem",
  executando: "Executando",
  conduzindo: "Conduzindo",
  fechada: "Fechada",
};

const LINK: CSSProperties = { fontFamily: "var(--font-mono)", fontSize: 12, color: CORES.textoSecundario };

export default function PaginaOrquestrador() {
  const [quadro, setQuadro] = useState<Quadro | null>(null);
  const [rodadas, setRodadas] = useState<Rodada[]>([]);
  const [rodadaEscolhida, setRodadaEscolhida] = useState<string>("");
  const [erro, setErro] = useState<string | null>(null);
  const [aberto, setAberto] = useState<string | null>(null);
  const [avisoPasta, setAvisoPasta] = useState<string | null>(null);
  const [agora, setAgora] = useState<number>(() => Date.now());
  const abortRef = useRef<AbortController | null>(null);

  useEffect(() => {
    let cancelado = false;

    async function carregar() {
      if (document.visibilityState !== "visible") return;
      abortRef.current?.abort();
      const controller = new AbortController();
      abortRef.current = controller;
      try {
        const url = rodadaEscolhida ? `/api/orquestrador?rodada=${encodeURIComponent(rodadaEscolhida)}` : "/api/orquestrador";
        const [rq, rr] = await Promise.all([
          fetch(url, { signal: controller.signal }),
          fetch("/api/orquestrador/rodadas", { signal: controller.signal }),
        ]);
        if (!rq.ok) {
          if (!cancelado) setErro("Não consegui carregar o quadro.");
          return;
        }
        const corpo: Quadro = await rq.json();
        const lista = rr.ok ? ((await rr.json()) as { rodadas: Rodada[] }).rodadas : [];
        if (!cancelado) {
          setQuadro(corpo);
          setRodadas(lista);
          setAgora(Date.now());
          setErro(null);
        }
      } catch (err) {
        if (cancelado) return;
        if (err instanceof DOMException && err.name === "AbortError") return;
        setErro("Não consegui carregar o quadro.");
      }
    }

    carregar();
    const id = setInterval(carregar, INTERVALO_POLL_MS);
    function onVis() {
      if (document.visibilityState === "visible") carregar();
    }
    document.addEventListener("visibilitychange", onVis);
    return () => {
      cancelado = true;
      clearInterval(id);
      document.removeEventListener("visibilitychange", onVis);
      abortRef.current?.abort();
    };
  }, [rodadaEscolhida]);

  const rodada = quadro?.rodada ?? null;
  const itens = quadro?.itens ?? [];
  const precisaDeVoce = (quadro?.contagem?.pacote ?? 0) + (quadro?.contagem?.so_dono ?? 0);
  const semSinal =
    rodada && rodada.fase !== "fechada" && agora - new Date(rodada.atualizadaEm).getTime() > SEM_SINAL_MS
      ? hhmm(rodada.atualizadaEm)
      : null;
  const itemAberto = itens.find((i) => i.id === aberto) ?? null;
  const eventosDoItem = (quadro?.eventosRecentes ?? []).filter((e) => e.itemId === aberto);

  async function aoAbrirPasta(taskId: string) {
    const r = await abrirPasta(taskId);
    setAvisoPasta(r.ok ? null : (r.error ?? "não consegui abrir a pasta"));
  }

  return (
    <main style={{ padding: "16px 20px", color: CORES.texto, display: "flex", flexDirection: "column", gap: 12 }}>
      <header style={{ display: "flex", flexWrap: "wrap", alignItems: "center", gap: 14 }}>
        <Link href="/" style={LINK}>
          ← Tarefas
        </Link>
        <h1 style={{ fontSize: 18, margin: 0 }}>Orquestrador</h1>
        {rodada ? (
          <>
            <span style={LINK}>
              fase: {ROTULO_FASE[rodada.fase] ?? rodada.fase} · onda {rodada.ondaAtual} · atualizado às {hhmm(rodada.atualizadaEm)}
            </span>
            <span
              style={{
                ...estiloBotao({ cor: precisaDeVoce > 0 ? CORES.vermelho : CORES.textoSecundario, ativo: precisaDeVoce > 0 }),
                cursor: "default",
              }}
            >
              Precisa de você: {precisaDeVoce}
            </span>
          </>
        ) : (
          <span style={LINK}>nenhuma rodada ainda</span>
        )}
        {rodadas.length > 1 && (
          <select
            value={rodadaEscolhida}
            onChange={(e) => setRodadaEscolhida(e.target.value)}
            aria-label="rodada"
            style={{ fontFamily: "var(--font-mono)", fontSize: 12 }}
          >
            <option value="">mais recente</option>
            {rodadas.map((r) => (
              <option key={r.id} value={r.id}>
                {r.dia} · {ROTULO_FASE[r.fase] ?? r.fase}
              </option>
            ))}
          </select>
        )}
      </header>

      {semSinal && (
        <div style={{ color: CORES.vermelho, fontFamily: "var(--font-mono)", fontSize: 12 }}>
          orquestradora sem sinal desde {semSinal}
        </div>
      )}
      {quadro?.aguardandoAprovacao && (
        <div style={{ color: CORES.vermelho, fontFamily: "var(--font-mono)", fontSize: 12 }}>
          aguardando aprovação desde {hhmm(quadro.aguardandoAprovacao.desde)}
        </div>
      )}
      {(quadro?.subagentesSemCard?.length ?? 0) > 0 && (
        <section
          style={{ border: `1px solid ${CORES.borda}`, borderRadius: 4, padding: 8, display: "flex", flexWrap: "wrap", gap: 12 }}
        >
          <h2 style={{ ...LINK, margin: 0, width: "100%", textTransform: "uppercase" }}>
            Subagentes sem card · {quadro?.subagentesSemCard?.length}
          </h2>
          {quadro?.subagentesSemCard?.map((a) => (
            <div key={a.agenteId} style={{ maxWidth: 260, fontSize: 12 }}>
              <div style={{ wordBreak: "break-word" }}>{[a.descricao ?? a.agenteId, a.modelo].filter(Boolean).join(" · ")}</div>
              <LinhaAtividade a={a} agora={agora} />
            </div>
          ))}
        </section>
      )}
      {erro && <div style={{ color: CORES.vermelho, fontSize: 12 }}>{erro}</div>}
      {avisoPasta && <div style={{ color: CORES.vermelho, fontSize: 12 }}>{avisoPasta}</div>}

      <div style={{ display: "flex", gap: 10, alignItems: "flex-start" }}>
        <div style={{ display: "flex", gap: 10, overflowX: "auto", flex: 1, paddingBottom: 8 }}>
          {COLUNAS.map((c) => {
            const doCol = itens.filter((i) => i.coluna === c.id);
            return (
              <section
                key={c.id}
                style={{
                  minWidth: 210,
                  width: 210,
                  flexShrink: 0,
                  background: c.destaque && doCol.length > 0 ? CORES.fundoPrazo : CORES.fundoNeutro,
                  border: `1px solid ${c.destaque && doCol.length > 0 ? CORES.ambar : CORES.borda}`,
                  borderRadius: 4,
                  padding: 8,
                  display: "flex",
                  flexDirection: "column",
                  gap: 8,
                }}
              >
                <h2
                  style={{
                    margin: 0,
                    fontFamily: "var(--font-mono)",
                    fontSize: 12,
                    textTransform: "uppercase",
                    letterSpacing: "0.04em",
                    color: c.destaque ? CORES.texto : CORES.textoSecundario,
                  }}
                >
                  {c.rotulo} · {doCol.length}
                </h2>
                {doCol.map((i) => (
                  <CardOrquestrador
                    key={i.id}
                    item={i}
                    agora={agora}
                    selecionado={i.id === aberto}
                    onAbrir={() => setAberto(i.id === aberto ? null : i.id)}
                    onAbrirPasta={aoAbrirPasta}
                  />
                ))}
              </section>
            );
          })}
        </div>

        {itemAberto && (
          <aside
            style={{
              width: 320,
              flexShrink: 0,
              border: `1px solid ${CORES.borda}`,
              background: CORES.branco,
              borderRadius: 4,
              padding: 12,
              display: "flex",
              flexDirection: "column",
              gap: 8,
              fontSize: 12,
              lineHeight: 1.4,
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", gap: 8 }}>
              <strong style={{ fontSize: 13, wordBreak: "break-word" }}>{itemAberto.titulo}</strong>
              <button type="button" onClick={() => setAberto(null)} style={estiloBotao()} aria-label="fechar painel">
                ×
              </button>
            </div>
            {itemAberto.acao && (
              <p style={{ margin: 0, whiteSpace: "pre-wrap" }}>
                <b>Ação:</b> {itemAberto.acao}
              </p>
            )}
            {itemAberto.decisao && (
              <p style={{ margin: 0, whiteSpace: "pre-wrap" }}>
                <b>Decisão:</b> {itemAberto.decisao}
              </p>
            )}
            {itemAberto.arquivo && (
              <p style={{ margin: 0, fontFamily: "var(--font-mono)", wordBreak: "break-all" }}>{itemAberto.arquivo}</p>
            )}
            <h3 style={{ margin: "4px 0 0", fontSize: 12, textTransform: "uppercase", color: CORES.textoSecundario }}>
              Linha do tempo
            </h3>
            {eventosDoItem.length === 0 && <span style={{ color: CORES.textoMuted }}>sem eventos recentes</span>}
            {eventosDoItem.map((e) => (
              <div key={e.id}>
                <span style={{ fontFamily: "var(--font-mono)", color: CORES.textoMuted }}>{hhmm(e.criadoEm)}</span> {e.texto}
              </div>
            ))}
          </aside>
        )}
      </div>
    </main>
  );
}
