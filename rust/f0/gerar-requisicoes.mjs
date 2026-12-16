// Projeto Rust, F0 (30/11/2026): monta rust/f0/requisicoes.jsonl, as requisições
// HTTP que `rust-anything app record --http --inputs` grava contra o servidor atual.
// Os ids vêm do banco FICTÍCIO base.db. Ficam de fora, de propósito:
// - POST /api/abrir-claude e /api/abrir-pasta: abrem terminal/Explorer de verdade
//   na máquina do usuário (efeito fora do processo, sem dublê). Entram na F3 com dublê.
// - PUT /api/settings/ics com URL válida: faria o app buscar um .ics na internet.
// Nome com prefixo numérico: o recorder manda em ordem de nome, e o estado passa
// de uma requisição para a outra (escrita seguida de leitura).
import { DatabaseSync } from "node:sqlite";
import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const db = new DatabaseSync(path.join(aqui, "base.db"), { readOnly: true });
const tarefa = (titulo) => db.prepare("select id from Task where title = ?").get(titulo).id;
const objetivo = (titulo) => db.prepare("select id from Goal where title = ?").get(titulo).id;
const t1 = tarefa("Revisar documento de exemplo");
const t2 = tarefa("Ajustar tela de exemplo");
const rotina = tarefa("Rotina semanal fictícia");
const raiz = objetivo("Objetivo fictício A");
const sugestoes = db.prepare("select id, kind from Suggestion order by kind").all();
const sugDeadline = sugestoes.find((s) => s.kind === "deadline").id;
const sugNova = sugestoes.find((s) => s.kind === "newTask").id;
db.close();

const PORTA = 3110;
const json = { "Content-Type": "application/json", Origin: `http://127.0.0.1:${PORTA}` };
const r = [];
let n = 0;
const add = (nome, method, p, body) => {
  n++;
  const c = { name: `${String(n).padStart(3, "0")}-${nome}`, method, path: p };
  if (body !== undefined) {
    c.headers = json;
    c.body = typeof body === "string" ? body : JSON.stringify(body);
  }
  r.push(c);
};

// Leituras iniciais (estado semeado)
add("tasks-padrao", "GET", "/api/tasks");
add("tasks-hoje", "GET", "/api/tasks?view=hoje");
add("tasks-agenda", "GET", "/api/tasks?view=agenda&from=2026-12-01&to=2026-12-14");
add("tasks-concluidas", "GET", "/api/tasks?view=concluidas");
add("tasks-busca", "GET", "/api/tasks?view=busca&q=exemplo");
add("tasks-busca-acento", "GET", "/api/tasks?view=busca&q=caf%C3%A9");
add("tasks-filtro", "GET", "/api/tasks?workspace=produtos&status=todo");
add("tasks-filtro-prazo", "GET", "/api/tasks?dueBefore=2026-12-12");
add("tasks-filtro-invalido", "GET", "/api/tasks?workspace=nao-existe");
add("goals", "GET", "/api/goals");
add("objetivo-raiz", "GET", `/api/objetivos/${raiz}`);
add("objetivo-inexistente", "GET", "/api/objetivos/nao-existe");
add("suggestions-pendentes", "GET", "/api/suggestions");
add("suggestions-aceitas", "GET", "/api/suggestions?status=accepted");
add("suggestions-da-tarefa", "GET", `/api/suggestions?taskId=${t1}`);
add("worklog", "GET", "/api/worklog");
add("jobruns", "GET", "/api/jobruns");
add("metricas", "GET", "/api/metricas");
add("perfil-tdah", "GET", "/api/perfil-tdah");
add("settings-metas", "GET", "/api/settings/metas");
add("settings-ics", "GET", "/api/settings/ics");
add("email-digest", "GET", "/api/email-digest");
add("feed-ics", "GET", "/api/feed.ics");
add("sessoes", "GET", "/api/sessoes");
add("sessoes-contagem", "GET", "/api/sessoes?resumo=contagem");
add("eventos-t1", "GET", `/api/tasks/${t1}/eventos`);

// Escritas válidas, cada uma seguida de leitura
add("post-task", "POST", "/api/tasks", { title: "Criada pela gravação", workspace: "pessoal", plannedFor: "2026-12-03", priority: "media" });
add("post-task-completa", "POST", "/api/tasks", { title: "Com todos os campos", workspace: "financas", description: "Descrição ç ã", plannedFor: "2026-12-04", plannedTime: "14:00", deadline: "2026-12-06", deadlineTime: "23:59", estimateMin: 90, priority: "alta", goalId: raiz });
add("tasks-depois-post", "GET", "/api/tasks?view=busca&q=Criada");
add("patch-task-titulo", "PATCH", `/api/tasks/${t2}`, { title: "Ajustar tela de exemplo (editada)", priority: "alta" });
add("patch-task-status", "PATCH", `/api/tasks/${t2}`, { status: "doing" });
add("patch-task-adiar", "PATCH", `/api/tasks/${t1}`, { adiar: true });
add("patch-task-ocorrencia", "PATCH", `/api/tasks/${rotina}`, { ocorrencia: { date: "2026-12-02", completed: true } });
add("patch-task-complete", "PATCH", `/api/tasks/${t2}`, { complete: true });
add("eventos-t2", "GET", `/api/tasks/${t2}/eventos`);
add("post-goal", "POST", "/api/goals", { title: "Objetivo criado na gravação", parentGoalId: raiz });
add("goals-depois", "GET", "/api/goals");
add("patch-suggestion-aceita", "PATCH", `/api/suggestions/${sugDeadline}`, { accept: true });
add("patch-suggestion-rejeita", "PATCH", `/api/suggestions/${sugNova}`, { accept: false });
add("suggestions-depois", "GET", "/api/suggestions?status=accepted");
add("patch-perfil", "PATCH", "/api/perfil-tdah", { gatilhos: "Gatilho fictício" });
add("patch-metas", "PATCH", "/api/settings/metas", { metaCusto5hUsd: 12.5, metaTokens5h: 2000000 });
add("metas-depois", "GET", "/api/settings/metas");
add("tasks-final", "GET", "/api/tasks");

// Escritas inválidas (validação e erros)
add("post-task-sem-titulo", "POST", "/api/tasks", { workspace: "pessoal" });
add("post-task-workspace-ruim", "POST", "/api/tasks", { title: "x", workspace: "nao-existe" });
add("post-task-data-ruim", "POST", "/api/tasks", { title: "x", workspace: "pessoal", plannedFor: "2026-02-30" });
add("post-task-json-quebrado", "POST", "/api/tasks", "{quebrado");
add("patch-task-inexistente", "PATCH", "/api/tasks/nao-existe", { title: "x" });
add("patch-suggestion-inexistente", "PATCH", "/api/suggestions/nao-existe", { accept: true });
add("patch-email-inexistente", "PATCH", "/api/email-digest/nao-existe", { status: "revisado" });
add("put-ics-invalida", "PUT", "/api/settings/ics", { url: "nao-e-uma-url" });
add("put-ics-ftp", "PUT", "/api/settings/ics", { url: "ftp://exemplo.invalid/a.ics" });
add("post-goal-vazio", "POST", "/api/goals", { title: "   " });
add("patch-metas-ruim", "PATCH", "/api/settings/metas", "[]");
add("post-sem-origin", "POST", "/api/tasks", undefined);
r[r.length - 1].headers = { "Content-Type": "application/json" };
r[r.length - 1].body = JSON.stringify({ title: "sem origin", workspace: "pessoal" });
add("rota-inexistente", "GET", "/api/nao-existe");
// F3: meta inteira (`5` no JS contra `5.0` no serde). Até 30/11 voltava 403 (o guarda da rota
// usava a porta real do Node); desde `83e6c1a` ele honra `TAREFAS_PORTA_PUBLICA` e passa.
add("patch-metas-inteira", "PATCH", "/api/settings/metas", { metaCusto7dUsd: 5 });
add("metas-inteira-depois", "GET", "/api/settings/metas");
// F3 fatia 4: os filtros do GET de sugestões. `listSuggestions` testa por verdade, então
// `?status=` e `?taskId=` NÃO filtram; o 1º valor repetido vale; `+` vira espaço.
add("suggestions-status-vazio", "GET", "/api/suggestions?status=");
add("suggestions-taskid-vazio", "GET", "/api/suggestions?taskId=");
add("suggestions-status-repetido", "GET", "/api/suggestions?status=rejected&status=accepted");
add("suggestions-status-mais", "GET", "/api/suggestions?status=a+b");
add("suggestions-rejeitadas-da-tarefa", "GET", `/api/suggestions?status=rejected&taskId=${t1}`);
// Fatia 5 (objetivos/[raizId]): a árvore fictícia de acrescentar-base.mjs. O caso
// "objetivo-raiz" acima passa um id de Goal (não de Task) e por isso dá 404.
add("objetivo-caso-ficticio", "GET", "/api/objetivos/ccasoficticio000000000001");
add("objetivo-intermediaria", "GET", "/api/objetivos/ccasoficticio000000000002");
add("objetivo-ciclo", "GET", "/api/objetivos/ccasoficticio000000000005");
add("objetivo-folha", "GET", "/api/objetivos/ccasoficticio000000000004");
add("objetivo-caso-semeado", "GET", "/api/objetivos/cmx3cbynn000bmkioypxwkr4p");
add("objetivo-pct-invalido", "GET", "/api/objetivos/%FF");
add("objetivo-com-query", "GET", "/api/objetivos/ccasoficticio000000000001?x=1");
// Fatia 6 (metricas): de novo no fim, depois das escritas (casos com cadeia, timer e ciclo
// de dependsOnId vêm de acrescentar-base.mjs).
add("metricas-final", "GET", "/api/metricas");
add("metricas-com-query", "GET", "/api/metricas?x=1");

writeFileSync(path.join(aqui, "requisicoes.jsonl"), r.map((x) => JSON.stringify(x)).join("\n") + "\n");
console.log(`${r.length} requisições`);
