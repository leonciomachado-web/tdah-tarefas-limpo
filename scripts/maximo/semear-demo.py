"""Creates a demo database and demo folders with made-up data, to see every screen without touching anything real.

Usage: python -I scripts/maximo/semear-demo.py NEW_FOLDER
"""
import datetime as dt
import itertools
import json
import pathlib
import sqlite3
import sys

base = pathlib.Path(sys.argv[1]).resolve()
if base.exists() and any(base.iterdir()) and not (base / ".demo").exists():
    sys.exit("the folder exists and is not a demo folder")
base.mkdir(parents=True, exist_ok=True)
(base / ".demo").write_text("made-up data\n", encoding="utf-8")
banco = base / "demo.db"
for s in ("", "-wal", "-shm"):
    pathlib.Path(str(banco) + s).unlink(missing_ok=True)
c = sqlite3.connect(banco)
migracoes = pathlib.Path(__file__).resolve().parents[2] / "prisma" / "migrations"
for m in sorted(p for p in migracoes.iterdir() if p.is_dir()):
    c.executescript((m / "migration.sql").read_text(encoding="utf-8"))

SP = dt.timezone(dt.timedelta(hours=-3))
agora = dt.datetime.now(SP)
hoje = agora.date()
ms = lambda d: int(d.timestamp() * 1000)
dia = lambda n: (hoje + dt.timedelta(days=n)).isoformat()
n = itertools.count(1)
novo = lambda p: f"{p}{next(n):04d}demo"
raiz = base / "pastas"


def pasta(area, nome, handoff=None, contexto=None):
    p = raiz / area / nome
    p.mkdir(parents=True, exist_ok=True)
    if handoff:
        (p / "_HANDOFF.md").write_text(handoff, encoding="utf-8")
    if contexto:
        (p / "CONTEXT.md").write_text(contexto, encoding="utf-8")
    return str(p)


def tarefa(titulo, area, criada=5, status="todo", foco=None, origem="mcp", **k):
    i = novo("t")
    t0 = ms(agora - dt.timedelta(days=criada))
    campos = {"id": i, "title": titulo, "workspace": area, "status": status, "createdAt": t0, "updatedAt": t0, **k}
    cols = ", ".join(f'"{x}"' for x in campos)
    c.execute(f'INSERT INTO "Task" ({cols}) VALUES ({", ".join("?" * len(campos))})', list(campos.values()))
    evento(i, "criada", None, titulo, origem, t0)
    if foco:
        f = {"taskId": i, "atualizadoEm": t0, **foco}
        cols = ", ".join(f'"{x}"' for x in f)
        c.execute(f'INSERT INTO "TaskFoco" ({cols}) VALUES ({", ".join("?" * len(f))})', list(f.values()))
    return i


def evento(t, campo, a, b, origem, quando):
    c.execute('INSERT INTO "TaskEvento" VALUES (?,?,?,?,?,?,?)', (novo("e"), t, campo, a, b, origem, quando))


def contador(t, inicio, minutos, motivo):
    i = ms(inicio)
    c.execute('INSERT INTO "TimeEntry" VALUES (?,?,?,?,?)', (novo("c"), t, i, None if minutos is None else i + minutos * 60000, motivo))


def sessao(t, titulo, cwd, resumo, horas):
    s, q = novo("s"), ms(agora - dt.timedelta(hours=horas))
    c.execute('INSERT INTO "SessaoClaude" ("id","claudeSessionId","taskId","tituloJanela","cwd","spawnedAt","encerradaEm") VALUES (?,?,?,?,?,?,?)', (novo("x"), s, t, titulo, cwd, q - 3600000, q))
    c.execute('INSERT INTO "WorkLog" ("id","sessionId","promptId","cwd","workspace","summary","source","createdAt") VALUES (?,?,?,?,?,?,?,?)', (novo("w"), s, None, cwd, None, resumo, "stop-hook", q))


hb = lambda n: (hoje + dt.timedelta(days=n)).strftime("%d/%m")
# The folder reader looks for these markers in Portuguese: PRAZO (due date), PRÓXIMO and Próximo passo (next step), Estado (status).
garden = pasta("produtos", "garden-app", f"# _HANDOFF: garden-app\n\n## Onde paramos ({hb(-1)})\n\nThe beds screen is ready.\n\n## Próximo passo\n\n1. [x] Choose the colors\n2. Sketch the watering screen on paper\n", "# CONTEXT\n\n## O que esta pasta é\n\nA home garden app.\n\n## O que o humano checa\n\n- The photos are licensed\n- The text fits on a phone\n")
fair = pasta("financas", "village-fair", f"# _HANDOFF: village fair\n\nPRAZO: {dia(1)} 18:00 | send the proposal\n\n**Estado ({hb(-12)}):** draft under review; próximo passo: check the cost sheet with the print shop.\n")
course = pasta("musica", "guitar-course", f"# _HANDOFF\n\nPRÓXIMO: record lesson 2 | {dia(3)}\n")
pasta("comercial", "bike-shop", f"# _HANDOFF\n\nPRAZO: {dia(6)} | answer the quote\n\n## Próximo passo\n\n- Call the bike shop\n")
recipes = pasta("atelier", "recipe-book")

t1 = tarefa("Village fair: send the stall proposal", "financas", 9, plannedFor=dia(0), deadline=dia(1), deadlineTime="18:00", estimateMin=50, sourcePath=fair, description="Stall proposal for the fair. The costs still need a check with the print shop.\n#fatal", foco={"prazoTipo": "real", "ondeParei": "On row 14 of the sheet, the banner price doesn't match.", "ondePareiEm": ms(agora - dt.timedelta(days=1)), "proximoPasso": "Open the sheet at row 14"})
t2 = tarefa("Garden app: sketch the watering screen", "produtos", 6, plannedFor=dia(0), deadline=dia(4), estimateMin=25, sourcePath=garden, description="The screen shows which beds need water today.", foco={"prazoTipo": "meta"})
t3 = tarefa("Home: book the bike service", "pessoal", 3, plannedFor=dia(0), deadline=dia(2), estimateMin=10, description="The shop opens at 9.")
t4 = tarefa("Guitar course: write the script for lesson 2, with three exercises and a short practice plan", "musica", 20, plannedFor=dia(-2), deadline=dia(-1), estimateMin=90, sourcePath=course, description="Script for lesson 2. " + "The student plays the chord change slowly. " * 12, foco={"prazoTipo": "meta"})
t5 = tarefa("Garden app: sort the photos into folders", "produtos", 4, plannedFor=dia(0), deadline=dia(3), estimateMin=30, sourcePath=garden, description="One folder per bed. Delete duplicates only after an ok.", foco={"quemFaz": "claude"})
t6 = tarefa("Village fair: answer from the print shop", "financas", 9, status="waiting", plannedFor=dia(-1), deadline=dia(5), sourcePath=fair, description="Request sent by email.")
evento(t6, "status", "todo", "waiting", "ui", ms(agora - dt.timedelta(days=9)))
tarefa("Recipe book: choose the cover", "atelier", 2, plannedFor=dia(1), deadline=dia(8), estimateMin=15, sourcePath=recipes, description="Three options are ready.")
tarefa("Village fair: set up the stall", "financas", 9, plannedFor=dia(0), deadline=dia(7), dependsOnId=t1, description="Only after the proposal is accepted.")
tarefa("Water the plants", "pessoal", 30, frequency="weekly", everyX=1, startDate=dia(-30), repeatDays=json.dumps(["seg", "ter", "qua", "qui", "sex", "sab", "dom"]), estimateMin=5, description="Balcony and kitchen.")
t7 = tarefa("Home: sort the box of old cables", "pessoal", 25, plannedFor=dia(2), deadline=dia(12), estimateMin=30, description="The box is in the hallway.")
for k in range(3):
    evento(t7, "plannedFor", dia(-9 + 3 * k), dia(-6 + 3 * k) if k < 2 else dia(2), "ui", ms(agora - dt.timedelta(days=9 - 3 * k)))
for i in range(9):
    tarefa(f"Guitar course: exercise {i + 1}", "musica", 8, plannedFor=dia(3), deadline=dia(10), estimateMin=60, description="Write it and play it.")

for k, (tit, est, real, org, motivo) in enumerate([("Buy soil", 20, 35, "ui", "executada"), ("List the beds", 30, 45, "mcp", "executada"), ("Write lesson 1", 60, 110, "ui", "executada"), ("Check the photo licenses", 30, 40, "mcp", "trocou"), ("Pay the fair fee", 10, 12, "ui", "executada"), ("Call the print shop", 15, 20, "ui", "executada")]):
    atras = 0 if k < 3 else k
    t = tarefa(tit, ["pessoal", "produtos", "musica", "produtos", "financas", "financas"][k], 10, estimateMin=est, plannedFor=dia(-atras), deadline=dia(0), description="Done.")
    fim = agora.replace(hour=max(0, agora.hour - 1), minute=5) - dt.timedelta(days=atras, minutes=k)
    c.execute('UPDATE "Task" SET "status"=\'done\', "completedAt"=?, "updatedAt"=? WHERE "id"=?', (ms(fim), ms(fim), t))
    evento(t, "status", "todo", "done", org, ms(fim))
    contador(t, fim - dt.timedelta(minutes=real), real, motivo)

sessao(t2, "Claude - Garden app", garden, "I drew two versions of the bed list and left both in sketch.md. One still has to be chosen.", 20)
sessao(t1, "Claude - Fair", fair, "I reviewed the draft. The banner price on row 14 doesn't match the print shop's quote.", 26)
for x in ("Check if the bike shop takes cards", "Idea: the watering screen could play a water sound #products", "- call grandma\n- buy a big pot"):
    c.execute('INSERT INTO "Captura" ("id","texto","origem","estado","criadaEm") VALUES (?,?,?,?,?)', (novo("k"), x, "tela", "aberta", ms(agora - dt.timedelta(hours=next(n) % 7))))
c.execute('INSERT INTO "Suggestion" ("id","taskId","kind","value","rationale","status","createdAt") VALUES (?,?,?,?,?,?,?)', (novo("g"), t2, "plannedFor", dia(1), "Tomorrow morning has a free hour.", "pending", ms(agora)))
for k in range(12):
    c.execute('INSERT INTO "EmailDigestItem" ("id","account","messageId","remetente","assunto","recebidoEm","classificacao","resumo","status","createdAt") VALUES (?,?,?,?,?,?,?,?,?,?)', (novo("m"), "pessoal" if k % 2 else "trabalho", f"msg{k}", "Seedling Shop <hello@example.com>", f"Seedling offer {k}" if k > 1 else "Can you confirm the visit?", ms(agora - dt.timedelta(hours=k)), "responder" if k < 2 else "ignorar", "Asks if Friday's visit is still on." if k < 2 else "Advertising.", "pendente", ms(agora - dt.timedelta(hours=k))))
c.commit()
print(json.dumps({"database": str(banco), "root": str(raiz), "tasks": c.execute('SELECT count(*) FROM "Task"').fetchone()[0]}, ensure_ascii=True))
