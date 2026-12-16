"use client";

import { useRef, useState } from "react";
import { CORES } from "./agendaUtils";

interface ResizeHandleProps {
  // Delta in px since the last event on the drag axis; positive = right
  // ("x" axis) or down ("y" axis).
  onResize: (delta: number) => void;
  eixo?: "x" | "y";
  // CSS offset on the border the strip sits against (`right` on the x
  // axis, `bottom` on the y axis); default sits half outside (easy to
  // grab). Pass 0 when the parent container has `overflow: hidden`
  // (otherwise the part of the strip sticking out gets clipped and becomes
  // impossible to drag).
  offset?: number;
}

// Thin strip against the element's right edge (x axis) or bottom edge (y
// axis).
export default function ResizeHandle({ onResize, eixo = "x", offset = -4 }: ResizeHandleProps) {
  const arrastando = useRef(false);
  const ultimaPos = useRef(0);
  const [hover, setHover] = useState(false);

  function posDoEvento(e: React.PointerEvent<HTMLDivElement>) {
    return eixo === "x" ? e.clientX : e.clientY;
  }

  function onPointerDown(e: React.PointerEvent<HTMLDivElement>) {
    arrastando.current = true;
    ultimaPos.current = posDoEvento(e);
    e.currentTarget.setPointerCapture(e.pointerId);
  }
  function onPointerMove(e: React.PointerEvent<HTMLDivElement>) {
    if (!arrastando.current) return;
    const pos = posDoEvento(e);
    const delta = pos - ultimaPos.current;
    ultimaPos.current = pos;
    if (delta !== 0) onResize(delta);
  }
  function onPointerUp(e: React.PointerEvent<HTMLDivElement>) {
    arrastando.current = false;
    e.currentTarget.releasePointerCapture(e.pointerId);
  }

  const posicao: React.CSSProperties =
    eixo === "x"
      ? { top: 0, bottom: 0, right: offset, width: 7 }
      : { left: 0, right: 0, bottom: offset, height: 7 };

  const linha: React.CSSProperties =
    eixo === "x"
      ? { top: 0, bottom: 0, left: 3, width: 1 }
      : { left: 0, right: 0, top: 3, height: 1 };

  return (
    <div
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onMouseEnter={() => setHover(true)}
      onMouseLeave={() => setHover(false)}
      role="separator"
      aria-orientation={eixo === "x" ? "vertical" : "horizontal"}
      aria-label="Resize"
      style={{
        position: "absolute",
        cursor: eixo === "x" ? "col-resize" : "row-resize",
        touchAction: "none",
        zIndex: 2,
        ...posicao,
      }}
    >
      <div style={{ position: "absolute", background: hover ? CORES.ambar : "transparent", ...linha }} />
    </div>
  );
}
