"use client";

import { useEffect, useState } from "react";

// Font size: discrete levels (not a "drag", it's an "A-"/"A+" in the main
// page's header) applied via CSS `zoom` on each page's own top-level
// wrapper; scales text AND layout together, without needing to convert
// every `fontSize:NNpx` to a relative unit. `zoom` is supported in
// Chrome/Edge (the app only runs in those two, via iniciar.bat); Firefox
// falls back to level 3 without breaking, just without the effect.
//
// UI/UX decision 2026-09-23: the A-/A+ buttons only exist in app/page.tsx's
// header, but the level is persisted in localStorage under the same key
// used here, so every page reads it on mount and applies the same `zoom`
// to its own wrapper (previously only the dashboard did).
export const NIVEIS_ZOOM = [0.85, 1, 1.15, 1.3, 1.5];
const CHAVE_LOCALSTORAGE = "tarefas:nivelZoom";

export function useZoomNivel() {
  const [nivelZoom, setNivelZoom] = useState(1); // index into NIVEIS_ZOOM, default "normal"

  useEffect(() => {
    const salvo = window.localStorage.getItem(CHAVE_LOCALSTORAGE);
    if (salvo !== null) {
      const n = Number(salvo);
      if (!Number.isNaN(n) && n >= 0 && n < NIVEIS_ZOOM.length) setNivelZoom(n);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  function ajustarZoom(delta: 1 | -1) {
    setNivelZoom((atual) => {
      const novo = Math.min(NIVEIS_ZOOM.length - 1, Math.max(0, atual + delta));
      window.localStorage.setItem(CHAVE_LOCALSTORAGE, String(novo));
      return novo;
    });
  }

  return [nivelZoom, ajustarZoom] as const;
}
