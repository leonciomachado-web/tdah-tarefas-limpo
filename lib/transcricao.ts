import { execFileSync } from "node:child_process";

// `TAREFAS_TRANSCRITOR_DIR`: a pasta do transcritor (venv e `core.py`).
const DIR_TRANSCRITOR = process.env.TAREFAS_TRANSCRITOR_DIR || "E:\\ferramentas\\transcritor-reels";
const PYTHON_EXE = `${DIR_TRANSCRITOR}\\venv\\Scripts\\python.exe`;
const SCRIPT_TRANSCREVER = "scripts/transcrever_audio.py";

export type ExecutorTranscricao = (caminhoAudio: string) => string;

// Real executor, isolated in its own function just so it can be swapped
// out in tests (actually spawning Whisper isn't viable in CI). Propagates
// any child-process failure (nonzero exit code, timeout) as an exception;
// never silently returns an empty string as if it were a success.
export const executarTranscricaoReal: ExecutorTranscricao = (caminhoAudio: string): string => {
  return execFileSync(PYTHON_EXE, [SCRIPT_TRANSCREVER, caminhoAudio], {
    encoding: "utf-8",
    timeout: 5 * 60 * 1000,
    env: { ...process.env, PYTHONIOENCODING: "utf-8" },
  });
};

export async function transcreverAudio(
  caminhoAudio: string,
  executor: ExecutorTranscricao = executarTranscricaoReal
): Promise<string> {
  const bruto = executor(caminhoAudio);
  const texto = bruto.trim();
  if (!texto) {
    throw new Error(`transcrição vazia para ${caminhoAudio} (áudio sem fala reconhecível ou corrompido)`);
  }
  return texto;
}
