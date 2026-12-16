"use client";

import { useCallback, useEffect, useState } from "react";

function clamp(v: number, min: number, max: number) {
  return Math.min(max, Math.max(min, v));
}

// Width persisted in localStorage by key; each resizable panel (day
// column, side panel) has its own, read once on mount (avoids an SSR
// mismatch: the first render uses the default, adjusts as soon as the
// effect runs on the client).
export function useResizableWidth(key: string, padrao: number, min: number, max: number) {
  const [largura, setLargura] = useState(padrao);

  useEffect(() => {
    const salvo = window.localStorage.getItem(key);
    if (salvo === null) return;
    const n = Number(salvo);
    if (!Number.isNaN(n)) setLargura(clamp(n, min, max));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);

  const ajustar = useCallback(
    (delta: number) => {
      setLargura((atual) => {
        const novo = clamp(atual + delta, min, max);
        window.localStorage.setItem(key, String(novo));
        return novo;
      });
    },
    [key, min, max],
  );

  return [largura, ajustar] as const;
}
