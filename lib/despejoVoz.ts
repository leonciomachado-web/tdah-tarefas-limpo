import { readdirSync, existsSync, mkdirSync, renameSync, statSync } from "node:fs";
import path from "node:path";

const EXTENSOES_AUDIO = new Set([".m4a", ".mp3", ".wav", ".ogg", ".opus"]);

export interface PastasDespejoVoz {
  entrada: string;
  pendentes: string;
  processadosAudio: string;
  processadosTexto: string;
  falhou: string;
}

export function resolverPastas(base: string): PastasDespejoVoz {
  return {
    entrada: path.join(base, "entrada"),
    pendentes: path.join(base, "pendentes"),
    processadosAudio: path.join(base, "processados-audio"),
    processadosTexto: path.join(base, "processados-texto"),
    falhou: path.join(base, "falhou"),
  };
}

export function garantirPastas(pastas: PastasDespejoVoz): void {
  for (const p of Object.values(pastas)) {
    if (!existsSync(p)) mkdirSync(p, { recursive: true });
  }
}

// Avoids silently overwriting an already-existing file (finding from the
// branch's final review): two recordings with the same base name (e.g.
// "memo.m4a" and "memo.mp3" in the same batch, or a recurring name from
// the phone's recorder) would map to the same "memo.txt" in `pendentes/`,
// or the same audio name in `processados-audio/`/`falhou/`; the second
// recording would destroy the first with no error at all. Suffixes with
// -2, -3... until it finds a free name.
export function caminhoSemColisao(caminhoDesejado: string): string {
  if (!existsSync(caminhoDesejado)) return caminhoDesejado;
  const dir = path.dirname(caminhoDesejado);
  const ext = path.extname(caminhoDesejado);
  const base = path.basename(caminhoDesejado, ext);
  let contador = 2;
  let candidato = path.join(dir, `${base}-${contador}${ext}`);
  while (existsSync(candidato)) {
    contador++;
    candidato = path.join(dir, `${base}-${contador}${ext}`);
  }
  return candidato;
}

export function listarAudiosPendentes(pastaEntrada: string): string[] {
  if (!existsSync(pastaEntrada)) return [];
  return readdirSync(pastaEntrada)
    .filter((nome) => EXTENSOES_AUDIO.has(path.extname(nome).toLowerCase()))
    .map((nome) => path.join(pastaEntrada, nome));
}

const DUAS_HORAS_MS = 2 * 60 * 60 * 1000;

// Archives .txt transcripts that have sat long enough in `pendentes/` for
// the AI routine (scheduled separately) to have had a chance to process
// them. Without this age sweep, the job would have no way to know
// whether a suggestion was already created from a given file: the
// routine only has read permission, never write/delete (a deliberate
// decision, same security pattern as sugerir-tarefas-novas.cmd).
export function arquivarTranscricoesAntigas(
  pastaPendentes: string,
  pastaProcessadosTexto: string,
  agora: number,
  limiteMs: number = DUAS_HORAS_MS
): string[] {
  if (!existsSync(pastaPendentes)) return [];
  const arquivadas: string[] = [];
  for (const nome of readdirSync(pastaPendentes)) {
    if (path.extname(nome).toLowerCase() !== ".txt") continue;
    const caminho = path.join(pastaPendentes, nome);
    const idadeMs = agora - statSync(caminho).mtimeMs;
    if (idadeMs >= limiteMs) {
      const destino = caminhoSemColisao(path.join(pastaProcessadosTexto, nome));
      renameSync(caminho, destino);
      arquivadas.push(path.basename(destino));
    }
  }
  return arquivadas;
}
