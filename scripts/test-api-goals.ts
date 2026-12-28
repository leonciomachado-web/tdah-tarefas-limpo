import { ok, report, resetTestDb } from "./test-helpers.ts";

resetTestDb("./prisma/tarefas.api-goals-test.db");

const { GET, POST } = await import("../app/api/goals/route.ts");
const { createGoal } = await import("../lib/goals.ts");

// 1. Empty GET returns an empty array, never an error.
const respostaVazia = await GET();
const corpoVazio = await respostaVazia.json();
ok(Array.isArray(corpoVazio.goals) && corpoVazio.goals.length === 0, "GET /api/goals vazio devolve goals: []");

// 2. POST creates a root Goal.
const req = new Request("http://localhost/api/goals", {
  method: "POST",
  body: JSON.stringify({ title: "Criar empresa de consultoria" }),
});
const respostaPost = await POST(req as never);
ok(respostaPost.status === 201, "POST /api/goals devolve 201");
const goalCriado = await respostaPost.json();
ok(goalCriado.title === "Criar empresa de consultoria", "POST /api/goals devolve o Goal criado");

// 3. GET reflects the created Goal, with subGoals/totalTasks present even if empty.
const respostaComDado = await GET();
const corpoComDado = await respostaComDado.json();
ok(corpoComDado.goals.length === 1, "GET /api/goals reflete o Goal criado");
ok(corpoComDado.goals[0].totalTasks === 0, "Goal sem Task tem totalTasks 0, nunca undefined");

// 4. POST with an empty title returns 400.
const reqInvalido = new Request("http://localhost/api/goals", { method: "POST", body: JSON.stringify({ title: "" }) });
const respostaInvalida = await POST(reqInvalido as never);
ok(respostaInvalida.status === 400, "POST /api/goals com title vazio devolve 400");

// 5. PATCH /api/goals/[id] conclui, grava completedAt e rejeita status invalido ou id inexistente.
const { PATCH } = await import("../app/api/goals/[id]/route.ts");
const patch = (id: string, corpo: unknown) =>
  PATCH(new Request(`http://localhost/api/goals/${id}`, { method: "PATCH", body: JSON.stringify(corpo) }) as never, {
    params: Promise.resolve({ id }),
  });
const respConcluir = await patch(goalCriado.id, { status: "concluido" });
const corpoConcluir = await respConcluir.json();
ok(respConcluir.status === 200 && corpoConcluir.goal.status === "concluido", "PATCH status concluido devolve 200 e o Goal concluido");
ok(corpoConcluir.goal.completedAt !== null, "concluir grava completedAt");
const arvoreDepois = await (await GET()).json();
ok(arvoreDepois.goals[0].status === "concluido", "GET reflete o Goal concluido");
const respReabrir = await patch(goalCriado.id, { status: "ativo" });
const corpoReabrir = await respReabrir.json();
ok(respReabrir.status === 200 && corpoReabrir.goal.completedAt === null, "reabrir zera completedAt");
ok((await patch(goalCriado.id, { status: "inventado" })).status === 400, "status invalido devolve 400");
ok((await patch(goalCriado.id, {})).status === 400, "corpo sem status devolve 400");
ok((await patch("id-que-nao-existe", { status: "concluido" })).status === 400, "id inexistente devolve 400");

void createGoal;
report();
