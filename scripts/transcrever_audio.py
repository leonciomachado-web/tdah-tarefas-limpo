"""Transcreve um arquivo de audio local, reaproveitando o nucleo ja existente
do transcritor-reels (Whisper local via faster-whisper). Nao reimplementa
nada: so importa core.transcrever daquele projeto.

Uso: python scripts/transcrever_audio.py <caminho_do_audio>
Saida: texto transcrito em stdout (unica coisa impressa em caso de sucesso).
"""

import os
import sys

sys.path.insert(0, os.environ.get("TAREFAS_TRANSCRITOR_DIR") or r"E:\ferramentas\transcritor-reels")
from core import transcrever  # noqa: E402


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    if len(sys.argv) < 2:
        print("Uso: python transcrever_audio.py <caminho_do_audio>", file=sys.stderr)
        sys.exit(1)
    caminho = sys.argv[1]
    texto = transcrever(caminho, idioma="pt")
    print(texto)


if __name__ == "__main__":
    main()
