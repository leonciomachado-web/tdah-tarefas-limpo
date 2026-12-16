// Cores distintas pelo ângulo áureo (137,508°), para workspaces, objetivos e cartões do /sessoes
// (tarefa interna; reel DfaW-CGoOF9). PROTÓTIPO: ainda não ligado à interface.
// Cada índice i ganha o matiz (base + i * 137,508) mod 360. Sequência de qualquer tamanho, e os matizes
// vizinhos nunca ficam colados, mesmo adicionando itens depois (nenhum item muda de cor).
// Contraste do texto: escolhe entre branco e preto o de maior razão WCAG 2.x; como o pior caso das
// duas opções fica perto de 4,58:1, o texto sempre passa em 4,5:1 (AA para texto normal).

export const ANGULO_AUREO = 137.50776405003785;

export interface OpcoesCor {
  matizBase?: number; // graus; padrão 250 (azul-violeta)
  saturacao?: number; // 0..1; padrão 0.55
  luminosidade?: number; // 0..1 (HSL); padrão 0.45
}

export function matizAureo(indice: number, matizBase = 250): number {
  return (((matizBase + indice * ANGULO_AUREO) % 360) + 360) % 360;
}

function hslParaRgb(h: number, s: number, l: number): [number, number, number] {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  const [r, g, b] = h < 60 ? [c, x, 0] : h < 120 ? [x, c, 0] : h < 180 ? [0, c, x] : h < 240 ? [0, x, c] : h < 300 ? [x, 0, c] : [c, 0, x];
  return [Math.round((r + m) * 255), Math.round((g + m) * 255), Math.round((b + m) * 255)];
}

export function rgbParaHex([r, g, b]: [number, number, number]): string {
  return "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");
}

export function hexParaRgb(hex: string): [number, number, number] {
  const h = hex.replace("#", "");
  return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
}

// Luminância relativa e razão de contraste, fórmulas do WCAG 2.x.
export function luminancia([r, g, b]: [number, number, number]): number {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function contraste(a: string, b: string): number {
  const la = luminancia(hexParaRgb(a));
  const lb = luminancia(hexParaRgb(b));
  const [alto, baixo] = la >= lb ? [la, lb] : [lb, la];
  return (alto + 0.05) / (baixo + 0.05);
}

export const TEXTO_CLARO = "#ffffff";
export const TEXTO_ESCURO = "#000000";

export function melhorTexto(fundoHex: string): string {
  return contraste(fundoHex, TEXTO_CLARO) >= contraste(fundoHex, TEXTO_ESCURO) ? TEXTO_CLARO : TEXTO_ESCURO;
}

export interface CorAurea {
  fundo: string;
  texto: string;
  contrasteTexto: number;
  matiz: number;
}

export function corAurea(indice: number, op: OpcoesCor = {}): CorAurea {
  const matiz = matizAureo(indice, op.matizBase);
  const fundo = rgbParaHex(hslParaRgb(matiz, op.saturacao ?? 0.55, op.luminosidade ?? 0.45));
  const texto = melhorTexto(fundo);
  return { fundo, texto, contrasteTexto: contraste(fundo, texto), matiz };
}

// Menor distância angular entre dois matizes quaisquer da lista (graus). Mede o quanto as cores se parecem.
export function menorSeparacaoDeMatiz(matizes: number[]): number {
  let menor = 360;
  for (let i = 0; i < matizes.length; i++) {
    for (let j = i + 1; j < matizes.length; j++) {
      const d = Math.abs(matizes[i] - matizes[j]) % 360;
      menor = Math.min(menor, d > 180 ? 360 - d : d);
    }
  }
  return menor;
}
