"use client";

import { useEffect, useState } from "react";
import Link from "next/link";
import { CORES } from "../components/agendaUtils";
import { useZoomNivel, NIVEIS_ZOOM } from "../components/useZoomNivel";

interface EmailDigestItemView {
  id: string;
  account: string;
  remetente: string;
  assunto: string;
  classificacao: string;
  resumo: string;
  rascunhoId: string | null;
}

const NOME_CONTA: Record<string, string> = {
  trabalho: "Trabalho",
  pessoal: "Pessoal",
};

export default function EmailDigestPage() {
  const [nivelZoom] = useZoomNivel();
  const [itens, setItens] = useState<EmailDigestItemView[] | null>(null);
  const [erro, setErro] = useState<string | null>(null);
  // Os endereços vêm do servidor: não ficam no código da tela.
  const [contas, setContas] = useState<Record<string, string>>({});

  useEffect(() => {
    fetch("/api/config")
      .then((res) => (res.ok ? res.json() : null))
      .then((body) => setContas(body?.contas ?? {}))
      .catch(() => {});
  }, []);

  async function carregar() {
    try {
      const res = await fetch("/api/email-digest");
      if (!res.ok) {
        setErro("Could not load.");
        return;
      }
      const body: { itens: EmailDigestItemView[] } = await res.json();
      setItens(body.itens);
      setErro(null);
    } catch {
      setErro("Could not load.");
    }
  }

  useEffect(() => {
    carregar();
  }, []);

  async function marcarRevisado(id: string) {
    const res = await fetch(`/api/email-digest/${id}`, {
      method: "PATCH",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ status: "revisado" }),
    });
    if (res.ok) {
      setItens((atual) => (atual ?? []).filter((item) => item.id !== id));
    } else {
      setErro("Could not mark as reviewed.");
    }
  }

  const porConta = new Map<string, EmailDigestItemView[]>();
  for (const item of itens ?? []) {
    const lista = porConta.get(item.account) ?? [];
    lista.push(item);
    porConta.set(item.account, lista);
  }

  return (
    <main style={{ maxWidth: 800, margin: "0 auto", padding: "1rem", zoom: NIVEIS_ZOOM[nivelZoom] }}>
      <h1 style={{ fontFamily: "var(--font-mono)", fontSize: 18, letterSpacing: "0.02em", marginBottom: 4 }}>
        Email digest
      </h1>
      <p style={{ fontSize: 12, color: CORES.textoMuted, marginBottom: 12 }}>
        <Link href="/" style={{ color: CORES.textoMuted, textDecoration: "underline" }}>
          back to agenda
        </Link>
      </p>

      {erro && <p style={{ color: CORES.vermelho }}>{erro}</p>}
      {itens !== null && itens.length === 0 && <p style={{ color: CORES.textoMuted }}>Nothing pending.</p>}

      {Array.from(porConta.entries()).map(([account, lista]) => (
        <section key={account} style={{ marginBottom: 24 }}>
          <h2 style={{ fontSize: 14, color: CORES.textoSecundario, marginBottom: 8 }}>
            {NOME_CONTA[account] ?? account}
            {contas[account] ? ` (${contas[account]})` : ""}
          </h2>
          {lista.map((item) => (
            <div
              key={item.id}
              style={{
                border: `1px solid ${CORES.borda}`,
                borderRadius: 6,
                padding: 12,
                marginBottom: 8,
                background: CORES.branco,
              }}
            >
              <div style={{ display: "flex", justifyContent: "space-between", alignItems: "baseline" }}>
                <strong style={{ fontSize: 13 }}>{item.assunto}</strong>
                <span
                  style={{
                    fontSize: 11,
                    color: item.classificacao === "responder" ? CORES.ambar : CORES.textoMuted,
                  }}
                >
                  {item.classificacao === "responder" ? "needs reply" : "can ignore"}
                </span>
              </div>
              <p style={{ fontSize: 12, color: CORES.textoMuted, margin: "4px 0" }}>{item.remetente}</p>
              <p style={{ fontSize: 13, margin: "4px 0" }}>{item.resumo}</p>
              {item.rascunhoId && (
                <p style={{ fontSize: 11, color: CORES.verde, margin: "4px 0" }}>
                  Rascunho pronto no Gmail (id: {item.rascunhoId}).
                </p>
              )}
              <button
                onClick={() => marcarRevisado(item.id)}
                style={{
                  fontSize: 12,
                  padding: "4px 8px",
                  marginTop: 4,
                  border: `1px solid ${CORES.borda}`,
                  borderRadius: 4,
                  background: CORES.fundoNeutro,
                  cursor: "pointer",
                }}
              >
                mark reviewed
              </button>
            </div>
          ))}
        </section>
      ))}
    </main>
  );
}
