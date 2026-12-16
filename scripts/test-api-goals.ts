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

void createGoal;
report();
