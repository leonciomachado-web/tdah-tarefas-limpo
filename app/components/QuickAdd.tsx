"use client";

import { forwardRef, useState, type FormEvent } from "react";
import { CORES } from "./agendaUtils";

interface QuickAddProps {
  onSubmit: (texto: string) => void;
  placeholder?: string;
}

// Quick-capture field (design §6.4): `#workspace @when !deadline
// ~estimate` + title. The parsing itself (parseQuickAdd) is the
// responsibility of whoever calls onSubmit; this component only knows raw
// text.
const QuickAdd = forwardRef<HTMLInputElement, QuickAddProps>(function QuickAdd({ onSubmit, placeholder }, ref) {
  const [texto, setTexto] = useState("");

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const t = texto.trim();
    if (!t) return;
    onSubmit(t);
    setTexto("");
  }

  return (
    <form onSubmit={handleSubmit} style={{ marginTop: 6 }}>
      <input
        ref={ref}
        value={texto}
        onChange={(e) => setTexto(e.target.value)}
        placeholder={placeholder ?? "+ task  #ws @when !dd/mm ~30m"}
        style={{
          width: "100%",
          fontFamily: "var(--font-mono)",
          fontSize: 11,
          color: CORES.texto,
          background: CORES.branco,
          border: `1px solid ${CORES.borda}`,
          borderRadius: 3,
          padding: "5px 7px",
        }}
      />
    </form>
  );
});

export default QuickAdd;
