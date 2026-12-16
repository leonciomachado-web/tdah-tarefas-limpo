#!/usr/bin/env python3
"""Verificador do sinal "vigia vivo" do Tarefas. Roda NO VPS (cron de 10 min). Instalado em 30/11/2026 em
/opt/tarefas-vigia-vivo/ (env no mesmo diretorio, modo 600; log em /var/log/tarefas-vigia-vivo.log).

Le a ultima mensagem do topico do sinal (NTFY_TOPICO_VIVO) no ntfy do proprio VPS. Se o sinal sumiu por mais de
1 h e o ultimo sinal tinha prazo fatal nas proximas 24 h, publica um aviso no topico de alerta (NTFY_TOPICO_PRAZO,
padrao tarefas-prazo-fatal). Repete o aviso a cada 1 h enquanto o sinal seguir parado.
Mesma regra de lib/vigiaVivo.ts (decidirAvisoPcDesligado); o teste scripts/test-vigia-vivo.ts confere as duas.

Variaveis (arquivo de ambiente do cron, modo 600; nunca em repositorio):
  NTFY_URL             ex.: http://127.0.0.1:2586 (ntfy local do VPS, sem passar pelo tunel)
  NTFY_TOKEN           token do usuario `tarefas` (rw tarefas-*)
  NTFY_TOPICO_VIVO     topico do sinal (mesmo valor do PC); nome longo e aleatorio, prefixo tarefas-
  NTFY_TOPICO_PRAZO    topico do alerta (opcional; padrao tarefas-prazo-fatal)
  VIGIA_VIVO_ESTADO    arquivo de estado (padrao /var/lib/tarefas-vigia-vivo/estado.json)

Uso de teste (sem rede): --mensagens ARQUIVO.json --agora 2026-11-30T20:00:00Z --simular
"""
import argparse
import json
import os
import re
import sys
import urllib.request
from datetime import datetime, timedelta, timezone

LIMITE_SINAL_SUMIDO = 3600
JANELA_PRAZO = 24 * 3600
REPETIR_AVISO = 3600
TOPICO_OK = re.compile(r"^[A-Za-z0-9_-]{1,64}$")


def iso(s):
    return datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def hora_brasilia(epoch):
    """dd/mm HH:MM em America/Sao_Paulo. Sem a base de fusos, usa UTC-3 fixo (Brasil sem horario de verao)."""
    try:
        from zoneinfo import ZoneInfo
        fuso = ZoneInfo("America/Sao_Paulo")
    except Exception:
        fuso = timezone(timedelta(hours=-3))
    return datetime.fromtimestamp(epoch, fuso).strftime("%d/%m %H:%M")


def decidir(ultimo, agora, estado):
    """agora em epoch s. Devolve (alertar, motivo)."""
    if not ultimo:
        return False, "nenhum sinal recebido ainda"
    try:
        ts = iso(ultimo["ts"])
    except Exception:
        return False, "sinal com data invalida"
    if agora - ts < LIMITE_SINAL_SUMIDO:
        return False, "sinal recente"
    if not ultimo.get("proximoFatal"):
        return False, "sem prazo fatal aberto no ultimo sinal"
    try:
        prazo = iso(ultimo["proximoFatal"])
    except Exception:
        return False, "prazo do sinal invalido"
    if prazo <= agora:
        return False, "prazo do ultimo sinal ja passou"
    if prazo - agora > JANELA_PRAZO:
        return False, "prazo fatal alem de 24 h"
    if estado.get("sinalTs") == ultimo["ts"] and estado.get("avisoEm"):
        if agora - iso(estado["avisoEm"]) < REPETIR_AVISO:
            return False, "aviso recente para este mesmo sinal"
    return True, "sinal parado com prazo fatal proximo"


def ultimo_sinal(mensagens):
    """mensagens: linhas JSON do ntfy (event=message). Pega a mais recente cujo corpo e um sinal valido."""
    validas = []
    for m in mensagens:
        if m.get("event") != "message":
            continue
        try:
            corpo = json.loads(m.get("message", ""))
        except Exception:
            continue
        if isinstance(corpo, dict) and corpo.get("v") == 1 and "ts" in corpo:
            validas.append(corpo)
    return max(validas, key=lambda c: iso(c["ts"])) if validas else None


def ler_ntfy(url, topico, token):
    req = urllib.request.Request(f"{url.rstrip('/')}/{topico}/json?poll=1&since=12h")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=20) as r:
        return [json.loads(l) for l in r.read().decode("utf-8").splitlines() if l.strip()]


def publicar(url, topico, token, titulo, mensagem):
    corpo = json.dumps({"topic": topico, "title": titulo, "message": mensagem, "priority": 5, "tags": ["warning"]}).encode()
    req = urllib.request.Request(url.rstrip("/"), data=corpo, method="POST")
    req.add_header("Content-Type", "application/json")
    if token:
        req.add_header("Authorization", f"Bearer {token}")
    with urllib.request.urlopen(req, timeout=20) as r:
        if r.status >= 300:
            raise RuntimeError(f"ntfy respondeu {r.status}")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--mensagens", help="arquivo JSON com a lista de mensagens (teste, sem rede)")
    ap.add_argument("--agora", help="ISO; padrao agora")
    ap.add_argument("--simular", action="store_true", help="nao publica nem grava estado")
    a = ap.parse_args()

    agora = iso(a.agora) if a.agora else datetime.now(timezone.utc).timestamp()
    topico_vivo = os.environ.get("NTFY_TOPICO_VIVO", "")
    topico_alerta = os.environ.get("NTFY_TOPICO_PRAZO", "tarefas-prazo-fatal")
    if not TOPICO_OK.match(topico_vivo) or not TOPICO_OK.match(topico_alerta):
        print("ERRO: NTFY_TOPICO_VIVO/NTFY_TOPICO_PRAZO ausente ou invalido", file=sys.stderr)
        return 2
    url, token = os.environ.get("NTFY_URL", ""), os.environ.get("NTFY_TOKEN")
    caminho = os.environ.get("VIGIA_VIVO_ESTADO", "/var/lib/tarefas-vigia-vivo/estado.json")
    try:
        estado = json.load(open(caminho, encoding="utf-8"))
    except Exception:
        estado = {}

    if a.mensagens:
        mensagens = json.load(open(a.mensagens, encoding="utf-8"))
    else:
        if not url:
            print("ERRO: NTFY_URL ausente", file=sys.stderr)
            return 2
        mensagens = ler_ntfy(url, topico_vivo, token)

    ultimo = ultimo_sinal(mensagens)
    alertar, motivo = decidir(ultimo, agora, estado)
    print(f"{datetime.fromtimestamp(agora, timezone.utc).isoformat()} alertar={alertar} motivo={motivo}")
    if not alertar:
        return 0

    # O VPS roda em UTC: a hora do aviso sai sempre em Brasilia, senao 23:59 vira "02:59 do dia seguinte".
    prazo_br = hora_brasilia(iso(ultimo["proximoFatal"]))
    sinal_br = hora_brasilia(iso(ultimo["ts"]))
    titulo = "PC do Tarefas sem sinal"
    msg = (f"O vigia do prazo fatal nao da sinal desde {sinal_br}. Proximo prazo fatal: {prazo_br} "
           "(hora de Brasilia). Se o PC esta desligado, ninguem avisa do prazo: ligue o PC ou cuide do prazo pelo celular.")
    if a.simular:
        print(f"[simular] publicaria em {topico_alerta}: {titulo}: {msg}")
        return 0
    publicar(url, topico_alerta, token, titulo, msg)
    estado["sinalTs"] = ultimo["ts"]
    estado["avisoEm"] = datetime.fromtimestamp(agora, timezone.utc).isoformat()
    os.makedirs(os.path.dirname(caminho), exist_ok=True)
    json.dump(estado, open(caminho, "w", encoding="utf-8"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
