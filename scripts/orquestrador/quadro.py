"""Emissor do quadro do orquestrador (Fatia 1, espelho so de leitura).

Uso (sempre com `python -I -B`, so biblioteca padrao):
  quadro.py rodada --session-id S [--dia AAAA-MM-DD] [--fase F] [--onda N] [--versao-prompt V] [--relatorio CAMINHO]
  quadro.py itens  --arquivo itens.json [--classes classes.json] [--coleta coleta.json]
  quadro.py mover  --chave X --coluna Y [--passo ..] [--agente ..] [--modelo ..] [--arquivo ..] [...]
  quadro.py evento --texto T [--chave X] [--tipo nota]
  quadro.py fechar
  quadro.py acoes
  quadro.py acao-lida --id ID --resultado R      (so existe a partir da Fatia 3)

Regras:
- Endereco em TAREFAS_URL (padrao http://127.0.0.1:3010). Envia `Origin` igual ao endereco, que e o
  que o portao de origem do app exige nos POST.
- O id da rodada fica em `quadro-estado.json` dentro de --estado (ou TAREFAS_QUADRO_ESTADO, ou a
  pasta temporaria do sistema). O orquestrador passa o scratchpad da sessao.
- Falha aberta: qualquer erro (rede, resposta, uso errado, arquivo) vira UMA linha em stderr e
  codigo de saida 0. O lote nunca para por causa do quadro.
- Tempo limite de 3 s por chamada.
- `itens --arquivo` aceita dois formatos: {"itens": [...]} pronto para a rota, ou a saida de
  `lote.py preparar` (campos `ondas`, `classe_c`, `aguardando_dependencia`). Neste segundo caso,
  `--coleta` da os titulos e `--classes` ({"id": "A"|"B"|"C"}) da o grupo.
"""

import argparse
import datetime
import json
import os
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request

TIMEOUT_S = 3
ARQUIVO_ESTADO = "quadro-estado.json"
GRUPO_DA_CLASSE = {"A": "1", "B": "2", "C": "3"}


class Falha(Exception):
    """Erro esperado: vira uma linha em stderr e saida 0."""


class Parser(argparse.ArgumentParser):
    def error(self, message):  # nunca sai com 2: o lote nao pode parar
        raise Falha(f"uso incorreto: {message}")

    def exit(self, status=0, message=None):
        if message:
            raise Falha(message.strip())
        raise SystemExit(0)


def base_url():
    url = os.environ.get("TAREFAS_URL", "http://127.0.0.1:3010").rstrip("/")
    if urllib.parse.urlparse(url).scheme not in ("http", "https"):
        raise Falha("TAREFAS_URL deve comecar com http:// ou https://")
    return url


def chamar(metodo, caminho, corpo=None):
    """Uma chamada HTTP; devolve o JSON da resposta. Falha de qualquer tipo vira Falha."""
    url = base_url()
    dados = None
    cabecalhos = {"Origin": url, "Accept": "application/json"}
    if corpo is not None:
        dados = json.dumps(corpo, ensure_ascii=False).encode("utf-8")
        cabecalhos["Content-Type"] = "application/json"
    req = urllib.request.Request(url + caminho, data=dados, method=metodo, headers=cabecalhos)
    try:
        with urllib.request.urlopen(req, timeout=TIMEOUT_S) as r:
            texto = r.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        detalhe = ""
        try:
            detalhe = json.loads(e.read().decode("utf-8", "replace")).get("error", "")
        except Exception:
            pass
        raise Falha(f"{metodo} {caminho}: HTTP {e.code} {detalhe}".strip())
    except (urllib.error.URLError, OSError, TimeoutError) as e:
        raise Falha(f"quadro fora do ar ({metodo} {caminho}): {getattr(e, 'reason', e)}")
    try:
        return json.loads(texto) if texto else {}
    except ValueError:
        raise Falha(f"{metodo} {caminho}: resposta nao e JSON")


def pasta_estado(args):
    return args.estado or os.environ.get("TAREFAS_QUADRO_ESTADO") or tempfile.gettempdir()


def ler_estado(args):
    caminho = os.path.join(pasta_estado(args), ARQUIVO_ESTADO)
    try:
        with open(caminho, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError):
        return {}


def gravar_estado(args, estado):
    pasta = pasta_estado(args)
    os.makedirs(pasta, exist_ok=True)
    with open(os.path.join(pasta, ARQUIVO_ESTADO), "w", encoding="utf-8") as f:
        json.dump(estado, f, ensure_ascii=False)


def rodada_id(args):
    rid = ler_estado(args).get("rodadaId")
    if not rid:
        raise Falha("sem rodada neste --estado: rode `quadro.py rodada` antes")
    return rid


def sem_none(d):
    return {k: v for k, v in d.items() if v is not None}


def cmd_rodada(args):
    sessao = args.session_id or os.environ.get("TAREFAS_QUADRO_SESSION")
    estado = ler_estado(args)
    sessao = sessao or estado.get("sessionId")
    if not sessao:
        raise Falha("falta --session-id (ou TAREFAS_QUADRO_SESSION)")
    dia = args.dia or estado.get("dia") or datetime.date.today().isoformat()
    corpo = sem_none({
        "sessionId": sessao, "dia": dia, "fase": args.fase, "ondaAtual": args.onda,
        "versaoPrompt": args.versao_prompt, "relatorioPath": args.relatorio,
    })
    r = chamar("POST", "/api/orquestrador/rodada", corpo)["rodada"]
    gravar_estado(args, {"rodadaId": r["id"], "sessionId": sessao, "dia": dia})
    print(r["id"])


def cmd_fechar(args):
    estado = ler_estado(args)
    if not estado.get("sessionId") or not estado.get("dia"):
        raise Falha("sem rodada neste --estado: nada a fechar")
    chamar("POST", "/api/orquestrador/rodada",
           {"sessionId": estado["sessionId"], "dia": estado["dia"], "fase": "fechada"})
    print("fechada")


def itens_do_preparar(dados, classes, coleta):
    """Traduz a saida de `lote.py preparar` em itens do quadro."""
    tarefas = {t["id"]: t for t in (coleta or {}).get("tarefas", []) if "id" in t}
    classes = classes or {}
    itens = {}

    def item(i, coluna, onda=None, passo=None):
        t = tarefas.get(i, {})
        itens[i] = sem_none({
            "chave": i, "taskId": i, "titulo": (t.get("titulo") or i)[:200],
            "grupo": GRUPO_DA_CLASSE.get(classes.get(i), "1"), "coluna": coluna, "onda": onda,
            "passo": passo,
        })

    for n, onda in enumerate(dados.get("ondas", []), 1):
        for grupo in onda:
            for i in grupo.get("ids", []):
                item(i, "fila", onda=n)
    for i in dados.get("classe_c", []):
        item(i, "so_dono", passo="exige o usuário (classe C)")
    for a in dados.get("aguardando_dependencia", []):
        item(a["id"], "aguardando", passo=f"depende de {a.get('dep')} ({a.get('status_dep', 'desconhecido')})")
    return list(itens.values())


def ler_json(caminho):
    try:
        with open(caminho, encoding="utf-8") as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        raise Falha(f"nao li {caminho}: {e}")


def cmd_itens(args):
    dados = ler_json(args.arquivo)
    if isinstance(dados, dict) and "itens" in dados:
        itens = dados["itens"]
    elif isinstance(dados, dict) and "ondas" in dados:
        itens = itens_do_preparar(
            dados, ler_json(args.classes) if args.classes else {}, ler_json(args.coleta) if args.coleta else {})
    else:
        raise Falha("--arquivo deve ter {\"itens\": [...]} ou ser a saida de `lote.py preparar`")
    if not itens:
        print("0 itens")
        return
    resp = chamar("POST", "/api/orquestrador/itens", {"rodadaId": rodada_id(args), "itens": itens})
    print(f"{len(resp.get('itens', []))} itens")


def cmd_mover(args):
    item = sem_none({
        "chave": args.chave, "coluna": args.coluna, "passo": args.passo, "agente": args.agente,
        "agenteId": args.agente_id, "modelo": args.modelo, "arquivo": args.arquivo, "acao": args.acao,
        "decisao": args.decisao, "horaMarcada": args.hora, "titulo": args.titulo, "grupo": args.grupo,
        "onda": args.onda, "taskId": args.task_id,
    })
    chamar("POST", "/api/orquestrador/itens", {"rodadaId": rodada_id(args), "itens": [item]})
    print("ok")


def cmd_evento(args):
    corpo = sem_none({"rodadaId": rodada_id(args), "chave": args.chave, "tipo": args.tipo, "texto": args.texto})
    chamar("POST", "/api/orquestrador/evento", corpo)
    print("ok")


def cmd_acoes(args):
    """Imprime as acoes pendentes em texto curto. Na Fatia 1 a lista vem sempre vazia e nada e marcado como lido."""
    q = chamar("GET", "/api/orquestrador?" + urllib.parse.urlencode({"rodada": rodada_id(args)}))
    for a in q.get("acoesPendentes", []):
        texto = " ".join(str(a.get("texto") or "").split())[:500]
        print(f"[quadro] {a.get('tipo')} {a.get('itemId') or '-'} {texto}".rstrip())


def cmd_acao_lida(args):
    raise Falha("acao-lida so existe a partir da Fatia 3 do quadro")


def montar_parser():
    p = Parser(prog="quadro.py", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--estado", help="pasta do quadro-estado.json (padrao: TAREFAS_QUADRO_ESTADO ou a pasta temporaria)")
    sub = p.add_subparsers(dest="cmd", required=True, parser_class=Parser)

    s = sub.add_parser("rodada")
    s.add_argument("--session-id")
    s.add_argument("--dia")
    s.add_argument("--fase")
    s.add_argument("--onda", type=int)
    s.add_argument("--versao-prompt")
    s.add_argument("--relatorio")
    s.set_defaults(fn=cmd_rodada)

    s = sub.add_parser("itens")
    s.add_argument("--arquivo", required=True)
    s.add_argument("--classes")
    s.add_argument("--coleta")
    s.set_defaults(fn=cmd_itens)

    s = sub.add_parser("mover")
    s.add_argument("--chave", required=True)
    s.add_argument("--coluna", required=True)
    for nome in ("passo", "agente", "agente-id", "modelo", "arquivo", "acao", "decisao", "hora", "titulo", "grupo",
                 "task-id"):
        s.add_argument("--" + nome)
    s.add_argument("--onda", type=int)
    s.set_defaults(fn=cmd_mover)

    s = sub.add_parser("evento")
    s.add_argument("--texto", required=True)
    s.add_argument("--chave")
    s.add_argument("--tipo", default="nota")
    s.set_defaults(fn=cmd_evento)

    sub.add_parser("fechar").set_defaults(fn=cmd_fechar)
    sub.add_parser("acoes").set_defaults(fn=cmd_acoes)
    s = sub.add_parser("acao-lida")
    s.add_argument("--id")
    s.add_argument("--resultado")
    s.set_defaults(fn=cmd_acao_lida)
    return p


def main(argv=None):
    try:
        args = montar_parser().parse_args(argv)
        args.fn(args)
    except Falha as e:
        print(f"quadro.py: {e}", file=sys.stderr)
    except SystemExit:
        pass
    except Exception as e:  # nada pode derrubar o lote
        print(f"quadro.py: erro inesperado: {type(e).__name__}: {e}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
