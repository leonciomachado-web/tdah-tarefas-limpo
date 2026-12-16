"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import TarefaDetalhe from "../../components/TarefaDetalhe";
import { CORES, estiloEtiqueta } from "../../components/agendaUtils";
import { useZoomNivel, NIVEIS_ZOOM } from "../../components/useZoomNivel";
import type { TarefaAgenda } from "../../components/agendaTypes";

// Espelha o formato serializado por GET /api/objetivos/[raizId] — interface
// local, mesma convenção de MetricaCaso em app/metricas/page.tsx: esta
// página só consome o JSON da API, nunca importa lib/ diretamente.
interface Etapa {
  id: string;
  title: string;
  description: string | null;
  workspace: string;
  status: string;
  order: number;
  completedAt: string | null;
  plannedFor: string | null;
  plannedTime: string | null;
  deadline: string | null;
  deadlineTime: string | null;
  estimateMin: number | null;
  priority: string | null;
  parentId: string | null;
  dependsOnId: string | null;
  sourcePath: string | null;
  createdAt: string;
}

interface ObjetivoResponse {
  raiz: Etapa;
  etapas: Etapa[];
}

// Espelha STATUS_CATEGORIA (lib/validation.ts) localmente — 4 buckets fixos,
// mesmo espírito de MetricaCaso espelhada em app/metricas/page.tsx: leia
// lib/validation.ts pros valores exatos, mas não importe o arquivo aqui
// (convenção do projeto: página nunca importa lib/ diretamente).
type CategoriaStatus = "NOVA" | "EM_ANDAMENTO" | "BLOQUEADA" | "CONCLUIDA";
const STATUS_CATEGORIA: Record<string, CategoriaStatus> = {
  todo: "NOVA",
  doing: "EM_ANDAMENTO",
  waiting: "BLOQUEADA",
  done: "CONCLUIDA",
};
const COR_CATEGORIA: Record<CategoriaStatus, string> = {
  NOVA: CORES.textoMuted,
  EM_ANDAMENTO: CORES.ambar,
  BLOQUEADA: CORES.vermelho,
  CONCLUIDA: CORES.verde,
};
function categoriaDe(status: string): CategoriaStatus {
  return STATUS_CATEGORIA[status] ?? "NOVA";
}

// Objetivo → etapas → progresso (Task 1, Fase D). Mostra a árvore de
// decomposição de um caso, reaproveitando GET /api/objetivos/[raizId] (que
// por sua vez reaproveita tarefasDoCaso de lib/casos.ts como está).
// Deliberadamente NÃO recalcula última-da-cadeia/entregou aqui — isso é
// responsabilidade de /metricas (lib/casos.ts::metricasDeCaso).
export default function ObjetivoCliente() {
  // O id vem do endereco do navegador: no export estatico existe um unico HTML
  // (o de "_") para todos os ids, e `params` ficaria congelado nele.
  // O segmento ja chega codificado, pronto para a URL da API.
  const raizId = usePathname().split("/")[2] ?? "";
  const [nivelZoom] = useZoomNivel();
  const [dados, setDados] = useState<ObjetivoResponse | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  const [etapaSelecionadaId, setEtapaSelecionadaId] = useState<string | null>(null);

  async function carregar() {
    try {
      const res = await fetch(`/api/objetivos/${raizId}`);
      if (!res.ok) {
        setErro(res.status === 404 ? "Objetivo não encontrado." : "Não foi possível carregar o objetivo.");
        return;
      }
      const body: ObjetivoResponse = await res.json();
      setDados(body);
      setErro(null);
    } catch {
      setErro("Não foi possível carregar o objetivo.");
    }
  }

  useEffect(() => {
    carregar();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [raizId]);

  // Mesmo padrão de handleSalvarDetalhe em app/historico/page.tsx: PATCH
  // direto em /api/tasks/{id}, depois recarrega esta página (não a agenda).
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
        return { ok: false, error: b?.error ?? "Não foi possível salvar." };
      }
      await carregar();
      return { ok: true };
    } catch {
      return { ok: false, error: "Não foi possível salvar." };
    }
  }

  const etapaSelecionada = dados?.etapas.find((e) => e.id === etapaSelecionadaId) ?? null;

  return (
    <main style={{ maxWidth: 800, margin: "0 auto", padding: "1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
      <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 12 }}>
        <Link href="/metricas" style={{ color: CORES.textoMuted, textDecoration: "underline" }}>
          ← voltar pras métricas de casos
        </Link>
      </p>

      {erro ? <p style={{ color: CORES.vermelho }}>{erro}</p> : null}
      {!dados && !erro ? <p>Carregando…</p> : null}

      {dados ? (
        <>
          <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", marginBottom: 4 }}>
            {dados.raiz.title}
          </h1>
          <p style={{ fontSize: 13, color: CORES.textoSecundario, marginBottom: 16 }}>
            {dados.etapas.filter((e) => e.status === "done").length} de {dados.etapas.length} etapas concluídas
          </p>

          <div style={{ display: "flex", flexDirection: "column", gap: 6 }}>
            {dados.etapas.map((etapa) => {
              const categoria = categoriaDe(etapa.status);
              return (
                <button
                  key={etapa.id}
                  onClick={() => setEtapaSelecionadaId(etapa.id)}
                  style={{
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 8,
                    textAlign: "left",
                    border: `1px solid ${CORES.borda}`,
                    borderRadius: 6,
                    padding: "8px 12px",
                    background: CORES.branco,
                    cursor: "pointer",
                  }}
                >
                  <span>{etapa.title}</span>
                  <span style={estiloEtiqueta({ cor: COR_CATEGORIA[categoria] })}>{etapa.status}</span>
                </button>
              );
            })}
          </div>
        </>
      ) : null}

      {/* Abre a tarefa (padrão onAbrirDetalhe de TarefaCard.tsx/TarefaDetalhe.tsx,
          já usado em app/historico/page.tsx) — a única forma real de "abrir"
          uma tarefa nesta base de código, funciona pra qualquer etapa
          independente de status (inclusive concluídas, que não aparecem na
          agenda principal). */}
      {etapaSelecionada && dados ? (
        <TarefaDetalhe
          tarefa={etapaSelecionada as unknown as TarefaAgenda}
          todasTarefas={dados.etapas as unknown as TarefaAgenda[]}
          onClose={() => setEtapaSelecionadaId(null)}
          onSave={handleSalvarDetalhe}
          onAbrirDetalhe={setEtapaSelecionadaId}
        />
      ) : null}
    </main>
  );
}
