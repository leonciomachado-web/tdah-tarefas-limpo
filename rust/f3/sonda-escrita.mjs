// Projeto Rust, F3: prova das rotas de ESCRITA portadas, resposta a resposta e banco inteiro.
//
// Sobe o server.exe duas vezes (rotas no Rust; kill switch, tudo no Node), cada um numa cópia do
// rust/f0/base.db, e manda a MESMA sequência de pedidos aos dois. Compara status, content-type,
// vary e corpo de cada resposta, e no fim todas as tabelas dos dois bancos. Normaliza só o que a
// escrita cria: id novo (cuid fora do base.db) vira <idN> pela ordem de aparição em cada lado, e
// instante de "agora" (ISO na resposta, ms no banco, dentro da janela da execução) vira <agora>.
//
// Uso (ambiente da F0 carregado, binário já compilado):
//   node rust/f3/sonda-escrita.mjs [filtro-do-grupo]
// Os dois lados recebem TAREFAS_PORTA_PUBLICA = a própria porta, como o iniciar.bat faz: o guarda
// de origem do Node e o do Rust esperam a mesma porta.
import { spawn, execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";

const aqui = path.dirname(fileURLToPath(import.meta.url));
const raiz = path.resolve(aqui, "..", "..");
// SONDA_EXE e SONDA_BASE: fumaça de escrita com o binário de release sobre uma CÓPIA do tarefas.db.
const exe = process.env.SONDA_EXE ?? path.join(raiz, "rust", "app", "target", "debug", "server.exe");
const base = process.env.SONDA_BASE ?? path.join(raiz, "rust", "f0", "base.db");
const CUID = /c[a-z0-9]{24}/g;

// Ids fixos do base.db, para montar os pedidos.
const fixos = (() => {
  const db = new DatabaseSync(base, { readOnly: true });
  const ids = (sql) => db.prepare(sql).all().map((l) => l.id);
  const r = {
    email: ids(`SELECT id FROM "EmailDigestItem" ORDER BY id`),
    task: ids(`SELECT id FROM "Task" ORDER BY id`),
    suggestion: ids(`SELECT id FROM "Suggestion" ORDER BY id`),
    goal: ids(`SELECT id FROM "Goal" ORDER BY id`),
  };
  db.close();
  return r;
})();
const idsDaBase = new Set(Object.values(fixos).flat());
// Tarefas fixas do base.db usadas pelos grupos de PATCH: T(n) = caso fictício n (007→008→009 é
// a cadeia com marco; 009 tem o timer aberto), ROTINA é a recorrente.
const T = (n) => `ccasoficticio0000000000${String(n).padStart(2, "0")}`;
const ROTINA = "cmx3cbynx000nmkio23rckd2h";
const REVISAR = "cmx3cbynj0007mkiohrvk2x8l";
const AJUSTAR = "cmx3cbynn000bmkioypxwkr4p";

// Grupos de passos. `body` é o texto cru enviado. `origem`: "ok" (padrão), "fora", "nenhuma",
// "null+referer", "https". `{{N:a.b}}` = campo da resposta do passo N do MESMO lado.
const GRUPOS = {
  email: [
    { m: "PATCH", p: `/api/email-digest/${fixos.email[0]}`, body: '{"status":"revisado"}' },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[0]}`, body: '{"status":"revisado"}' },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[1]}`, body: '{"status":"revisado"}', origem: "fora" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[1]}`, body: '{"status":"revisado"}', origem: "nenhuma" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[1]}`, body: '{"status":"revisado"}', origem: "https" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[1]}`, body: '{"status":"revisado","x":[1,2]}', origem: "null+referer" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: '{"status":"pendente"}' },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: '{"status":"pendente"}', origem: "fora" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: "{}" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: "null" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: "[]" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: '"revisado"' },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: "" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: "{quebrado" },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: '﻿{"status":"revisado","status":"x"}' },
    { m: "PATCH", p: `/api/email-digest/${fixos.email[2]}`, body: '{"status":"x","status":"revisado"}' },
    { m: "PATCH", p: "/api/email-digest/nao-existe", body: '{"status":"revisado"}' },
    { m: "PATCH", p: "/api/email-digest/a%20%C3%A9%22", body: '{"status":"revisado"}' },
    { m: "PATCH", p: "/api/email-digest/nao-existe", body: '{"status":"revisado"}', origem: "fora" },
  ],
  goals: [
    { m: "POST", p: "/api/goals", body: '{"title":"Meta nova"}' },
    { m: "POST", p: "/api/goals", body: '{"title":"\\u3000 Meta  com espaço\\t\\n","description":"d"}' },
    { m: "POST", p: "/api/goals", body: '{"title":"Sub","parentGoalId":"{{0:id}}"}' },
    { m: "POST", p: "/api/goals", body: `{"title":"Sub da base","parentGoalId":"${fixos.goal[0]}"}` },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":"nao-existe"}' },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":"a\\"b\\c"}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"   "}' },
    { m: "POST", p: "/api/goals", body: '{"title":""}' },
    { m: "POST", p: "/api/goals", body: '{"title":"\ufeff\u0085"}' },
    { m: "POST", p: "/api/goals", body: "{}" },
    { m: "POST", p: "/api/goals", body: "null" },
    { m: "POST", p: "/api/goals", body: "[]" },
    { m: "POST", p: "/api/goals", body: '"abc"' },
    { m: "POST", p: "/api/goals", body: "5" },
    { m: "POST", p: "/api/goals", body: "true" },
    { m: "POST", p: "/api/goals", body: '{"title":5}' },
    { m: "POST", p: "/api/goals", body: '{"title":null}' },
    { m: "POST", p: "/api/goals", body: '{"title":["a"]}' },
    { m: "POST", p: "/api/goals", body: '{"title":{"a":1}}' },
    { m: "POST", p: "/api/goals", body: '{"title":true}' },
    { m: "POST", p: "/api/goals", body: '{"title":"x","description":5}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"x","description":{"a":1}}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"x","description":""}' },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":""}' },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":5}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":true}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":0}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"x","parentGoalId":false,"description":null}', d5: true },
    { m: "POST", p: "/api/goals", body: '{"title":"Extra","status":"concluido","id":"cextra000000000000000000x","concluidasArquivadas":3}' },
    { m: "POST", p: "/api/goals", body: "" },
    { m: "POST", p: "/api/goals", body: "{quebrado" },
    { m: "POST", p: "/api/goals", body: '{"title":"x",}' },
    { m: "POST", p: "/api/goals", body: "NaN" },
    { m: "POST", p: "/api/goals", body: '{"title":"fora"}', origem: "fora" },
    { m: "POST", p: "/api/goals", body: '{"title":"nenhuma"}', origem: "nenhuma" },
    { m: "GET", p: "/api/goals" },
  ],
  tasks_post: [
    { m: "POST", p: "/api/tasks", body: '{"title":"Nova","workspace":"pessoal"}' },
    { m: "GET", p: "/api/tasks/{{0:task.id}}/eventos" },
    { m: "POST", p: "/api/tasks", body: `{"title":"Cheia","workspace":"financas","description":"  linha1\\r\\nlinha2\\rfim\\u200b\\u0007  ","plannedFor":"2026-12-02","plannedTime":"09:30","deadline":"2026-12-10","deadlineTime":"18:00","estimateMin":30,"sourcePath":"  E:\\\\work\\\\x.md  ","priority":"alta","frequency":"semanal","everyX":2,"startDate":"2026-12-01","repeatDays":"[1,3]","goalId":"${fixos.goal[0]}","parentId":"${fixos.task[0]}","dependsOnId":"${fixos.task[1]}"}` },
    { m: "POST", p: "/api/tasks", body: '{"title":" a\\t\\tb  c\\u200bd e\\u0301 \\u0085x\\u2028y ","workspace":"produtos"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"   ","workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"\\u200b\\ufeff","workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":5}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":null}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":["financas"]}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":["a",null,1.5,[2,3]]}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":{"a":1}}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"Financas"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":true}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":1e21}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":0.1}' },
    { m: "POST", p: "/api/tasks", body: "null" },
    { m: "POST", p: "/api/tasks", body: "[]" },
    { m: "POST", p: "/api/tasks", body: '"abc"' },
    { m: "POST", p: "/api/tasks", body: "5" },
    { m: "POST", p: "/api/tasks", body: "{}" },
    { m: "POST", p: "/api/tasks", body: '{"workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":null,"workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":5,"workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":["a"],"workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":{"a":1},"workspace":"pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","description":null}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","description":""}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","description":5}' },
    { m: "POST", p: "/api/tasks", body: JSON.stringify({ title: "x", workspace: "pessoal", sourcePath: 'a"b' }) },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":"C:\\\\a:b"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":"\\\\\\\\srv\\\\c"}' },
    { m: "POST", p: "/api/tasks", body: `{"title":"x","workspace":"pessoal","sourcePath":"${"é".repeat(501)}"}` },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":5}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":null}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","parentId":"nao-existe"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","goalId":"nao-existe"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","dependsOnId":"nao-existe"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","estimateMin":1.5}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","estimateMin":-2.7,"everyX":2.9}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","estimateMin":1e3,"everyX":-0}' },
    { m: "GET", p: "/api/tasks?view=busca&q=cheia" },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","estimateMin":3000000000}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":["a","b"]}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":{"a":1}}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","sourcePath":true}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","estimateMin":"30"}', d5: true },
    { m: "POST", p: "/api/tasks", body: '{"title":"x","workspace":"pessoal","plannedFor":5}', d5: true },
    { m: "POST", p: "/api/tasks", body: '{"title":"Extra","workspace":"pessoal","status":"done","order":9,"id":"cextra000000000000000000y","createdAt":"2020-01-01T00:00:00.000Z","sourceSessionId":"s"}' },
    { m: "POST", p: "/api/tasks", body: "" },
    { m: "POST", p: "/api/tasks", body: "{quebrado" },
    { m: "POST", p: "/api/tasks", body: "naïve café au lait com contexto longo" },
    { m: "POST", p: "/api/tasks", body: '{"title":"x",\r\n "workspace" "pessoal"}' },
    { m: "POST", p: "/api/tasks", body: '{"title":"x"} sobra' },
    { m: "POST", p: "/api/tasks", body: '{"title":"fora","workspace":"pessoal"}', origem: "fora" },
  ],
  // PATCH /api/tasks/[id], ramo `ocorrencia` (marcarOcorrencia). 009 tem o único timer aberto.
  tasks_patch_ocorr: [
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-02","completed":true}}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-02","completed":false}}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-03"}}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-03"},"title":"ignorado"}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-03","completed":null}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"completed":false}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":"x"}', d5: true },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":[]}', d5: true },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":5}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-04","completed":1}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"ocorrencia":{"date":"2026-12-05","completed":"sim"}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"ocorrencia":{"date":"2026-12-05","completed":true}}' },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: '{"ocorrencia":{"date":"2026-12-02","completed":true}}' },
    { m: "PATCH", p: "/api/tasks/h%C3%A9llo%20w%C3%B6rld", body: '{"ocorrencia":{"date":"2026-12-02"}}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":0,"title":"Via update"}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":"","priority":"alta"}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"ocorrencia":{"date":"2026-12-06","completed":true}}', origem: "fora" },
  ],
  // Ramos `adiar === true` (adiarTask) e `complete === true` (completeTask, marco "entregou").
  tasks_patch_conc: [
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(11)}`, body: '{"complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"complete":true}' },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: '{"complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(15)}`, body: '{"complete":1}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${ROTINA}`, body: '{"adiar":true}' },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: '{"adiar":"true","complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(4)}`, body: '{"plannedFor":"zzz"}' },
    { m: "PATCH", p: `/api/tasks/${T(4)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(5)}`, body: '{"plannedFor":"2026-02-30"}' },
    { m: "PATCH", p: `/api/tasks/${T(5)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(6)}`, body: '{"plannedFor":"2026-12-31"}' },
    { m: "PATCH", p: `/api/tasks/${T(6)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(13)}`, body: '{"plannedFor":"2026-12-01 "}' },
    { m: "PATCH", p: `/api/tasks/${T(13)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(15)}`, body: '{"plannedFor":"2027-1-5"}' },
    { m: "PATCH", p: `/api/tasks/${T(15)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: '{"adiar":true}', origem: "fora" },
    { m: "GET", p: `/api/tasks/${T(9)}/eventos` },
    { m: "GET", p: `/api/tasks/${T(7)}/eventos` },
  ],
  // Ramo updateTask: validação na ordem do TS, eventos por campo, guardas de ciclo, timer e marco.
  tasks_patch_upd: [
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":"Ajustar tela de exemplo (editada)","priority":"alta"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":"Ajustar tela de exemplo (editada)","priority":"alta","status":"doing"}' },
    { m: "GET", p: `/api/tasks/${AJUSTAR}/eventos` },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":" a\\t\\tb  c\\u200b ","description":"  l1\\r\\nl2\\u0007  "}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":"   "}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":5}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":["a"]}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"description":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"description":""}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"description":5}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"workspace":"x","title":"   "}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"workspace":"x"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"workspace":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"workspace":["a",null,2]}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"workspace":"musica"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"status":"feito"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"status":5}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"status":"done"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"status":"done"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"status":"todo"}' },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"todo"}' },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"done"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":null,"plannedTime":"08:00","deadline":"2026-12-20","deadlineTime":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":5}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":2.7}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":-0.5,"order":3.9}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":1e3,"order":-0}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":"30"}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"order":null}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"sourcePath":"  E:\\\\work\\\\y.md  "}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"sourcePath":"C:\\\\a:b"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"sourcePath":5}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"sourcePath":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"priority":null,"frequency":"daily","everyX":2,"startDate":"2026-12-01","repeatDays":"[1]"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: `{"parentId":"${AJUSTAR}"}` },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: `{"parentId":"${T(4)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(7)}`, body: `{"dependsOnId":"${T(9)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(7)}`, body: `{"title":"   ","dependsOnId":"${T(9)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(7)}`, body: `{"parentId":"${T(7)}","dependsOnId":"${T(9)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: `{"parentId":"${T(5)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(2)}`, body: '{"parentId":null,"dependsOnId":null}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"parentId":5}', d5: true },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"parentId":"nao-existe"}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"dependsOnId":"nao-existe"}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"goalId":"nao-existe"}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"goalId":null}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"zebra":1,"apple":2,"10":3,"2":4,"é":5,"Apple":6}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"n":9007199254740993,"f":1e21,"t":0.1,"neg":-7}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "{}" },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "5" },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "[]" },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '"abc"' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "null" },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "" },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: "{quebrado" },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: '{"title":"x"}' },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: "{}" },
    { m: "PATCH", p: "/api/tasks/%F0%9F%91%8D%F0%9F%8F%BD%20thumbs", body: '{"status":"doing"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":3000000000,"title":"Estouro"}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"title":"fora"}', origem: "fora" },
    { m: "GET", p: `/api/tasks/${AJUSTAR}/eventos` },
    { m: "GET", p: `/api/tasks/${T(9)}/eventos` },
  ],
  // Grupos curtos do timer: cada um termina no passo que decide (009 tem o único timer aberto).
  tasks_patch_t1: [{ m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"ocorrencia":{"date":"2026-12-05","completed":"sim"}}', d5: true }],
  tasks_patch_t2: [{ m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"adiar":true}' }],
  tasks_patch_t3: [{ m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"done"}' }],
  tasks_patch_t4: [{ m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"todo"}' }],
  // Ordem: a guarda de ciclo vem antes da validação de tipos; "No Task found" antes do título;
  // a ordem dos eventos é a das atribuições do TS, não a do corpo. Objetos de operação do Prisma
  // e datas que o parser legado do V8 pode aceitar.
  tasks_patch_ordem: [
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: `{"plannedFor":5,"parentId":"${AJUSTAR}"}` },
    { m: "PATCH", p: "/api/tasks/nao-existe", body: '{"title":"   "}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"goalId":null,"repeatDays":"[2]","order":7,"sourcePath":"E:\\\\work\\\\z.md","estimateMin":15,"status":"waiting","description":"d","title":"Ordem"}' },
    { m: "GET", p: `/api/tasks/${REVISAR}/eventos` },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":5}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"set":"x"}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${T(4)}`, body: '{"plannedFor":"2027-02-30"}' },
    { m: "PATCH", p: `/api/tasks/${T(4)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(5)}`, body: '{"plannedFor":"2026-12-1"}' },
    { m: "PATCH", p: `/api/tasks/${T(5)}`, body: '{"adiar":true}' },
    { m: "GET", p: `/api/tasks/${AJUSTAR}/eventos` },
  ],
  // Objetos de operação do Prisma (`{ set }`, `{ increment }`...): o `updateTask` os passa crus.
  tasks_patch_ops: [
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":5}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"decrement":2.7}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"multiply":2}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"divide":4}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"divide":0}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"set":null}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":5}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"set":7,"increment":1}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"set":"7"}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"set":7}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":null}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":-40}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"estimateMin":{"increment":1.5}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"order":{"set":null}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"order":{"set":4}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"everyX":{"increment":1}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"set":null}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"set":5}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"foo":"x"}}', d5: true },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"set":"y"}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"plannedFor":{"set":"y"}}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: `{"parentId":{"set":"${T(1)}"}}` },
    { m: "PATCH", p: `/api/tasks/${T(1)}`, body: `{"parentId":{"set":"${T(3)}"}}` },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: '{"goalId":{"set":"nao-existe"}}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"estimateMin":{"set":2.9}}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"estimateMin":{"decrement":-2.7}}' },
    { m: "PATCH", p: `/api/tasks/${REVISAR}`, body: '{"order":{"divide":0}}' },
    { m: "PATCH", p: `/api/tasks/${AJUSTAR}`, body: '{"order":{"increment":3000000000}}' },
    { m: "GET", p: `/api/tasks/${AJUSTAR}/eventos` },
  ],
  // Depois de um Int acima de 32 bits gravado na 008 (cadeia 007→008→009): o Prisma falha ao LER a
  // linha (`findUniqueOrThrow`, `findMany` das guardas de ciclo) e o marco da 009 não sai.
  tasks_patch_estouro: [
    { m: "PATCH", p: `/api/tasks/${T(8)}`, body: '{"estimateMin":3000000000}' },
    { m: "PATCH", p: `/api/tasks/${T(8)}`, body: '{"title":"x"}' },
    { m: "PATCH", p: `/api/tasks/${T(8)}`, body: '{"complete":true}' },
    { m: "PATCH", p: `/api/tasks/${T(8)}`, body: '{"adiar":true}' },
    { m: "PATCH", p: `/api/tasks/${T(3)}`, body: `{"parentId":"${T(1)}"}` },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"todo"}' },
    { m: "PATCH", p: `/api/tasks/${T(9)}`, body: '{"status":"done"}' },
  ],
  // `data` vazio numa tarefa intacta: o `updatedAt` decide.
  tasks_patch_vazio1: [{ m: "PATCH", p: `/api/tasks/${REVISAR}`, body: "{}" }],
  tasks_patch_vazio2: [{ m: "PATCH", p: `/api/tasks/${T(2)}`, body: '{"zebra":1}' }],
};

// Fatia 14 (PATCH /api/suggestions/[id]): o base.db não tem todos os kinds. Os grupos `sug_`
// semeiam as MESMAS linhas nas duas cópias antes de subir os servidores (o base.db fica intacto).
const SG = (n) => `csugsonda00000000000000${String(n).padStart(2, "0")}`;
const NAO = "cnaoexiste000000000000000";
const SEMENTES = [
  [1, REVISAR, "breakdown", '["Sub A"," Sub B ","Sub C"]'],
  [2, REVISAR, "breakdown", '["Sub X","  ","Sub Y"]'],
  [3, REVISAR, "breakdown", "nao e json"],
  [4, REVISAR, "breakdown", '[1,"a"]'],
  [5, REVISAR, "breakdown", '{"a":1}'],
  [6, REVISAR, "breakdown", "[]"],
  [7, REVISAR, "breakdown", '["\\uFEFF"]'], // título U+FEFF: o trim do JS tira, fica vazio
  [8, REVISAR, "breakdown", '["\\u0085x\\u0085"]'], // U+0085: o trim do JS mantém
  [9, REVISAR, "breakdown", '﻿["a"]'], // BOM cru no value: o JSON.parse recusa
  [10, null, "newGoal", '{"title":"  Meta sonda  ","description":"d"}'],
  [11, null, "newGoal", `{"title":"Filha","parentGoalId":"${NAO}"}`],
  [12, null, "newGoal", "null"],
  [13, null, "newGoal", '{"title":5}'],
  [14, null, "newGoal", "{ruim"],
  [15, null, "newTask", '{"workspace":"x","title":"t"}'],
  [16, null, "newTask", "{ruim"],
  [17, null, "newTask", '{"workspace":"pessoal","title":" Tarefa sonda ","priority":"alta","plannedFor":"2026-12-20"}'],
  [18, T(2), "linkGoal", fixos.goal[0]],
  [19, T(2), "linkGoal", NAO],
  [20, AJUSTAR, "priority", "alta"],
  [21, T(7), "dependsOn", T(9)], // 008 depende de 007 e 009 de 008: ciclo
  [22, T(3), "parent", T(1)],
  [23, T(3), "parent", NAO],
  [24, AJUSTAR, "order", "[]"],
  [25, AJUSTAR, "zzz", "qualquer"],
  [26, REVISAR, "plannedFor", "2026-12-15"],
  [27, REVISAR, "deadline", "2026-12-31"],
  [28, T(9), "plannedFor", "2026-12-16"],
  [29, null, "newGoal", "{}"],
  [30, null, "newTask", "[]"],
];
for (const [n] of SEMENTES) idsDaBase.add(SG(n));
function semear(banco) {
  const db = new DatabaseSync(banco);
  const ins = db.prepare(`INSERT INTO "Suggestion" ("id","taskId","kind","value","rationale","batchId","status","createdAt") VALUES (?,?,?,?,'sonda',NULL,'pending',946684800000)`);
  for (const [n, task, kind, value] of SEMENTES) ins.run(SG(n), task, kind, value);
  db.close();
}
const aceita = (id, extra = {}) => ({ m: "PATCH", p: `/api/suggestions/${id}`, body: '{"accept":true}', ...extra });
const [BASE_DEADLINE, BASE_NEWTASK] = ["cmx3cbyov0018mkiof17tllpa", "cmx3cbyox0019mkiol2z4l9uj"];
const FIC = (n) => `csugficticio000000000000${n}`;
Object.assign(GRUPOS, {
  sug_corpo: [
    { m: "PATCH", p: `/api/suggestions/${SG(20)}`, body: "null" },
    { m: "PATCH", p: `/api/suggestions/${SG(20)}`, body: "x" },
    { m: "PATCH", p: `/api/suggestions/${SG(26)}`, body: '{"accept":"true"}' },
    { m: "PATCH", p: `/api/suggestions/${SG(27)}`, body: "[1]" },
    { m: "PATCH", p: `/api/suggestions/${FIC(3)}`, body: "5" }, // aceita vira rejeitada: sem guarda
    { m: "PATCH", p: `/api/suggestions/${FIC(4)}`, body: "{}" },
    { m: "PATCH", p: `/api/suggestions/${FIC(3)}`, body: '{"accept":1}' },
    aceita(SG(20), { origem: "fora" }),
    aceita(SG(20), { origem: "nenhuma" }),
    aceita(NAO),
    { m: "PATCH", p: `/api/suggestions/${NAO}`, body: '{"accept":false}' },
    aceita(FIC(3)),
    aceita(FIC(5)),
  ],
  sug_breakdown: [
    aceita(SG(1)),
    aceita(SG(1)),
    aceita(SG(2)),
    aceita(SG(2)),
    ...[3, 4, 5, 6, 7, 8, 9].map((n) => aceita(SG(n))),
    { m: "PATCH", p: `/api/suggestions/${SG(2)}`, body: '{"accept":false}' },
  ],
  sug_efeitos: [
    ...[10, 11, 12, 13, 14, 29, 15, 16, 30, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28].map((n) => aceita(SG(n))),
    aceita(BASE_NEWTASK),
    aceita(FIC(1)),
    aceita(BASE_DEADLINE),
    aceita(SG(17)),
  ],
});

// Fatia 15: PATCH de metas e de perfil (zod v3 antes do portão da rota; upsert da linha id=1).
const metas = (body, extra = {}) => ({ m: "PATCH", p: "/api/settings/metas", body, ...extra });
const perfil = (body, extra = {}) => ({ m: "PATCH", p: "/api/perfil-tdah", body, ...extra });
Object.assign(GRUPOS, {
  metas_patch: [
    metas('{"metaCusto5hUsd":12.5,"metaCusto7dUsd":80,"metaTokens5h":1000000}'),
    metas('{"metaCusto5hUsd":null}'),
    metas("{}"),
    metas('{"metaTokens5h":1.5}'),
    metas('{"metaTokens5h":-1.5}'),
    metas('{"metaTokens5h":true,"metaCusto7dUsd":"x","metaCusto5hUsd":-1}'),
    metas("[1]"),
    metas("null"),
    metas('"texto"'),
    metas("x"),
    metas(""),
    metas('{"metaTokens5h":5.0}'),
    metas('{"metaTokens5h":1e3,"zebra":1}'),
    metas('{"metaCusto5hUsd":-0}'),
    metas('{"metaCusto5hUsd":0.1,"metaCusto7dUsd":1e21}'),
    metas('{"metaCusto7dUsd":1.5e-7}'),
    metas('{"metaTokens5h":2147483647}'),
    metas('{"metaCusto5hUsd":{},"metaTokens5h":[]}'),
    metas('{"metaTokens5h":1}', { origem: "fora" }),
    metas('{"metaTokens5h":1}', { origem: "nenhuma" }),
    metas('{"metaTokens5h":1}', { origem: "null+referer" }),
    { m: "GET", p: "/api/settings/metas" },
  ],
  metas_patch_estouro: [metas('{"metaTokens5h":3000000000}'), { m: "GET", p: "/api/settings/metas" }],
  metas_patch_estouro64: [metas('{"metaTokens5h":1e19}'), { m: "GET", p: "/api/settings/metas" }],
  metas_patch_9e18: [metas('{"metaTokens5h":9.2e18}'), { m: "GET", p: "/api/settings/metas" }],
  metas_patch_grande: [metas('{"metaTokens5h":9007199254740993}'), metas('{"metaCusto5hUsd":5}')],
  // d5: o serde_json recusa 1e400 (JSON inválido); o zod diz "Number must be finite".
  metas_patch_infinito: [metas('{"metaCusto5hUsd":1e400}', { d5: true })],
  perfil_patch: [
    perfil('{"diagnosticos":"TDAH","gatilhos":null}'),
    perfil('{"regulacao":"respirar \\ud83d\\ude00 ação"}'),
    perfil('{"diagnosticos":5,"gatilhos":[],"regulacao":{}}'),
    perfil('{"gatilhos":true}'),
    perfil("[]"),
    perfil("null"),
    perfil("7"),
    perfil("x"),
    perfil("{}"),
    perfil('{"diagnosticos":null,"zebra":"z"}'),
    perfil('{"regulacao":"r"}', { origem: "fora" }),
    perfil('{"regulacao":"r"}', { origem: "nenhuma" }),
    { m: "GET", p: "/api/perfil-tdah" },
  ],
});

// Fatia 16: PUT /api/settings/ics (`setIcsUrl`: URL WHATWG, protocolo, `dns.lookup` e faixas
// privadas; upsert que zera o cache). Sem consulta a DNS externo: só IP literal, `localhost`
// (arquivo hosts) e nomes que o resolvedor recusa sem sair da máquina (colchetes).
const icsPut = (body, extra = {}) => ({ m: "PUT", p: "/api/settings/ics", body, ...extra });
const ICS_GET = { m: "GET", p: "/api/settings/ics" };
Object.assign(GRUPOS, {
  ics_put: [
    icsPut('{"url":"https://8.8.8.8/cal.ics"}'),
    ICS_GET,
    icsPut("{}"),
    icsPut("null"),
    icsPut("x"),
    icsPut(""),
    icsPut("5"),
    icsPut("[]"),
    icsPut('"https://8.8.8.8/"'),
    icsPut('{"url":"nao e url"}'),
    icsPut('{"url":5}'),
    icsPut('{"url":null}'),
    icsPut('{"url":true}'),
    icsPut('{"url":{}}'),
    icsPut('{"url":"ftp://8.8.8.8/x.ics"}'),
    icsPut('{"url":"javascript:alert(1)"}'),
    icsPut('{"url":"file:///C:/x.ics"}'),
    icsPut('{"url":"http://localhost/x.ics"}'),
    icsPut('{"url":"http://LOCALHOST:3010/"}'),
    icsPut('{"url":"http://127.0.0.1:3000/"}'),
    icsPut('{"url":"http://10.0.0.5/"}'),
    icsPut('{"url":"http://172.16.9.9/"}'),
    icsPut('{"url":"http://172.32.0.1/a.ics"}'),
    icsPut('{"url":"http://192.168.1.1/"}'),
    icsPut('{"url":"http://169.254.169.254/latest"}'),
    icsPut('{"url":"http://100.64.0.1/"}'),
    icsPut('{"url":"http://100.128.0.1/a.ics"}'),
    icsPut('{"url":"http://100.63.255.255/a.ics"}'),
    icsPut('{"url":"http://100.127.255.255/"}'),
    icsPut('{"url":"http://172.15.255.255/a.ics"}'),
    icsPut('{"url":"http://172.31.255.255/"}'),
    icsPut('{"url":"http://169.253.255.255/a.ics"}'),
    icsPut('{"url":"http://192.169.0.1/a.ics"}'),
    icsPut('{"url":"http://0.0.0.0/"}'),
    icsPut('{"url":"http://224.0.0.1/"}'),
    icsPut('{"url":"http://255.255.255.255/"}'),
    icsPut('{"url":"http://223.255.255.255/b.ics"}'),
    icsPut('{"url":"http://2130706433/"}'),
    icsPut('{"url":"http://0x7f.1/"}'),
    icsPut('{"url":"http://[::1]/"}'),
    icsPut('{"url":"http://[::ffff:127.0.0.1]/"}'),
    icsPut('{"url":"http://[fe80::1]/"}'),
    icsPut('{"url":"http://[febf::1]/"}'),
    icsPut('{"url":"http://[fec0::1]/a.ics"}'),
    icsPut('{"url":"http://[fc00::1]/"}'),
    icsPut('{"url":"http://[fd00::1]/"}'),
    icsPut('{"url":"http://[fe7f::1]/a.ics"}'),
    icsPut('{"url":"http://[2001:db8::1]/a.ics"}'),
    icsPut('{"url":"http://[::]/"}'),
    icsPut('{"url":"http://[::2]/a.ics"}'),
    icsPut('{"url":"http://[::127.0.0.1]/"}'),
    icsPut('{"url":"http://[::8.8.8.8]/a.ics"}'),
    icsPut('{"url":"http://[::ffff:8.8.8.8]/a.ics"}'),
    icsPut('{"url":"http://[::ffff:10.0.0.1]/"}'),
    icsPut('{"url":"http://[64:ff9b::127.0.0.1]/"}'),
    icsPut('{"url":"http://[FE80::ABCD]/"}'),
    // Consulta de nome de verdade (os dois lados falham igual sem rede).
    icsPut('{"url":"http://nao-existe.invalid/a.ics"}'),
    icsPut('{"url":"https://example.com/a.ics"}'),
    icsPut('{"url":"http://8.8.8.8./c.ics"}'),
    icsPut('{"url":"  HTTPS://8.8.4.4/a b.ics\\t "}'),
    ICS_GET,
    icsPut('{"url":"https://1.1.1.1/z.ics","zebra":1}'),
    icsPut('{"url":"https://1.1.1.1/o.ics"}', { origem: "fora" }),
    icsPut('{"url":"https://1.1.1.1/o.ics"}', { origem: "nenhuma" }),
    icsPut('{"url":"https://1.1.1.1/r.ics"}', { origem: "null+referer" }),
    ICS_GET,
  ],
  // d5: o Prisma recusa o tipo (a mensagem desenha o objeto `data`); a URL do array é válida.
  ics_put_array: [icsPut('{"url":["https://8.8.8.8/"]}', { d5: true }), ICS_GET],
});

// Com SONDA_BASE (cópia do banco real): ids escolhidos por SQL, para a escrita não cair toda em
// "No Task found". Passo sem id (nada no banco que sirva) fica de fora.
if (process.env.SONDA_BASE) {
  const db = new DatabaseSync(base, { readOnly: true });
  const um = (sql) => db.prepare(sql).all()[0]?.id ?? null;
  const r = {
    todo: um(`SELECT id FROM "Task" WHERE status='todo' AND frequency IS NULL AND "parentId" IS NULL ORDER BY "createdAt" DESC LIMIT 1`),
    rotina: um(`SELECT id FROM "Task" WHERE frequency IS NOT NULL AND status<>'done' ORDER BY "createdAt" DESC LIMIT 1`),
    ultima: um(`SELECT t.id FROM "Task" t WHERE t."dependsOnId" IS NOT NULL AND t.status<>'done' AND t."parentId" IS NOT NULL AND NOT EXISTS (SELECT 1 FROM "Task" d WHERE d."dependsOnId"=t.id) ORDER BY t."createdAt" DESC LIMIT 1`),
    feita: um(`SELECT id FROM "Task" WHERE status='done' ORDER BY "completedAt" DESC LIMIT 1`),
    timer: um(`SELECT "taskId" id FROM "TimeEntry" WHERE "endedAt" IS NULL LIMIT 1`),
    pai: um(`SELECT id FROM "Task" WHERE status<>'done' AND "parentId" IS NULL AND frequency IS NULL ORDER BY "createdAt" ASC LIMIT 1`),
  };
  db.close();
  const passos = [
    [r.todo, '{"title":"Sonda real","priority":"alta","estimateMin":25,"plannedFor":"2026-12-10"}'],
    [r.todo, '{"status":"done"}'],
    [r.todo, '{"ocorrencia":{"date":"2026-12-02","completed":true}}'],
    [r.pai ? r.todo : null, `{"parentId":"${r.pai}"}`],
    [r.ultima, '{"complete":true}'],
    [r.feita, '{"complete":true}'],
    [r.timer, '{"adiar":true}'],
    [r.rotina, '{"adiar":true}'],
    [r.rotina, '{"ocorrencia":{"date":"2026-12-02","completed":true}}'],
  ];
  GRUPOS.tasks_patch_real = [
    ...passos.filter(([id]) => id).map(([id, body]) => ({ m: "PATCH", p: `/api/tasks/${id}`, body })),
    ...[r.todo, r.ultima].filter(Boolean).map((id) => ({ m: "GET", p: `/api/tasks/${id}/eventos` })),
  ];
  console.log(`tasks_patch_real: ${GRUPOS.tasks_patch_real.length} passos, ids ${JSON.stringify(r)}`);
  // Fatia 14: sugestões reais (só na cópia). Uma pendente de cada kind, uma já decidida e uma
  // pendente para rejeitar. O nome não começa com `sug_`: aqui não há sementes.
  const db2 = new DatabaseSync(base, { readOnly: true });
  const pendentes = db2.prepare(`SELECT kind, MIN(id) id FROM "Suggestion" WHERE status='pending' GROUP BY kind ORDER BY kind`).all();
  const decidida = db2.prepare(`SELECT id FROM "Suggestion" WHERE status<>'pending' ORDER BY id LIMIT 1`).all()[0]?.id;
  const rejeitar = db2.prepare(`SELECT id FROM "Suggestion" WHERE status='pending' ORDER BY id DESC LIMIT 1`).all()[0]?.id;
  db2.close();
  GRUPOS.real_sug = [
    ...pendentes.map((l) => aceita(l.id)),
    ...[decidida].filter(Boolean).map((id) => aceita(id)),
    ...[rejeitar].filter(Boolean).map((id) => ({ m: "PATCH", p: `/api/suggestions/${id}`, body: '{"accept":false}' })),
    ...pendentes.map((l) => aceita(l.id)),
  ];
  console.log(`real_sug: ${GRUPOS.real_sug.length} passos, kinds ${pendentes.map((l) => l.kind).join(",")}`);
}

// Fatia 17 (POST /api/abrir-pasta): grupos `abrir_`. Cada tarefa semeada aponta para um caminho
// de uma árvore real criada na pasta temporária da sonda (ou para um caminho fixo do sistema). O
// explorer.exe é o falso de rust/f3/explorer-falso (cargo build --release lá dentro): ele grava a
// linha de comando crua e o cwd num log por lado, e a sonda compara os dois logs. Para os dois
// lados acharem o falso, e nunca o Explorer de verdade: o server.exe é copiado para uma pasta com
// o falso ao lado (o Command do Rust procura primeiro na pasta do próprio exe) e essa pasta vai
// na frente do PATH (o libuv do Node procura no cwd, que é o ROOT, e depois no PATH). Os
// servidores sobem com cwd na pasta temporária, longe do ROOT, para provar que caminho relativo
// resolve no ROOT dos dois lados. Rode `abrir_um` sozinho antes: precisa dar 1 linha em cada log.
const AP = (n) => `cabrirsonda000000000000${String(n).padStart(2, "0")}`;
const B = String.fromCharCode(92);
const SEMENTES_ABRIR = (A) => [
  [1, `${A}${B}pasta com espaço`],
  [2, `${A}${B}pasta com espaço${B}`],
  [3, `${A}${B}a&b %PATH% ^x,y;z`],
  [4, `${A}${B}acentuação é ü`],
  [5, `${A}${B}emoji 😀`],
  [6, `${A.replaceAll(B, "/")}/forward/slashes`],
  [7, `${A}${B}x${B}..${B}pasta com espaço`],
  [8, `${A}${B}pasta com espaço.`], // ponto final: o statSync do Node não acha (caminho \\?\)
  [9, `${A}${B}pasta com espaço `], // espaço final: idem
  [10, `${A}${B}nao-existe`],
  [11, `${A}${B}arquivo.md`],
  [12, `${A}${B}pasta com espaço${B}nota final.txt`],
  [13, "package.json"], // relativo ao ROOT
  [14, "rust"],
  [15, "C:Windows"], // relativo à unidade
  [16, "//localhost/C$/Windows"],
  [17, `C:${B}pagefile.sys`], // o Node dá EPERM
  [18, `C:${B}System Volume Information`],
  [19, ""],
  [20, "  \t "],
  [21, null],
  [22, "\uFEFF"], // o trim do JS tira
  [23, "\u0085"], // o trim do JS mantém
  [24, "CON"],
  [25, "a\u0000b"],
  [26, `${A}${B}${"d".repeat(120)}${B}${"e".repeat(150)}`], // além de 260
  [27, `  ${A}${B}pasta com espaço`],
  [28, `${A}${B}pasta com espaço${B}.${B}`],
  [29, `${B}${B}?${B}${A}${B}pasta com espaço`],
  [30, `${B}${B}.${B}${A}${B}arquivo.md`],
];
for (let n = 1; n <= 30; n++) idsDaBase.add(AP(n));
function semearAbrir(banco, arv) {
  const db = new DatabaseSync(banco);
  const ins = db.prepare(`INSERT INTO "Task" ("id","title","workspace","sourcePath","createdAt","updatedAt") VALUES (?,?,'sonda',?,946684800000,946684800000)`);
  for (const [n, sp] of SEMENTES_ABRIR(arv)) ins.run(AP(n), `abrir ${n}`, sp);
  db.close();
}
let preparoAbrir = null;
function prepararAbrir() {
  if (preparoAbrir) return preparoAbrir;
  const falso = process.env.SONDA_EXPLORER ?? path.join(aqui, "explorer-falso", "target", "release", "explorer.exe");
  if (!existsSync(falso)) throw new Error(`falso ausente: ${falso} (cargo build --release em rust/f3/explorer-falso)`);
  const bin = path.join(dir, "bin-abrir");
  mkdirSync(bin);
  copyFileSync(exe, path.join(bin, "server.exe"));
  copyFileSync(falso, path.join(bin, "explorer.exe"));
  const arv = path.join(dir, "arv");
  for (const p of ["pasta com espaço", "a&b %PATH% ^x,y;z", "acentuação é ü", "emoji 😀", `forward${B}slashes`, `${"d".repeat(120)}${B}${"e".repeat(150)}`]) {
    mkdirSync(path.join(arv, p), { recursive: true });
  }
  writeFileSync(path.join(arv, "arquivo.md"), "# sonda\n");
  writeFileSync(path.join(arv, "pasta com espaço", "nota final.txt"), "sonda\n");
  preparoAbrir = { bin, arv };
  return preparoAbrir;
}
const abrir = (body, extra = {}) => ({ m: "POST", p: "/api/abrir-pasta", body, ...extra });
const abrirId = (n, extra = {}) => abrir(JSON.stringify({ taskId: AP(n) }), extra);
Object.assign(GRUPOS, {
  abrir_um: [abrirId(1)],
  abrir_pasta: [
    ...Array.from({ length: 30 }, (_, i) => abrirId(i + 1)),
    abrir("null"),
    abrir("5"),
    abrir('"x"'),
    abrir("[]"),
    abrir("{}"),
    abrir("true"),
    abrir(""),
    abrir("{ruim"),
    abrir('{"taskId":5}'),
    abrir('{"taskId":""}'),
    abrir('{"taskId":null}'),
    abrir(`{"taskId":"${NAO}"}`),
    abrir(`[{"taskId":"${AP(1)}"}]`),
    abrir(`{"taskId":"${NAO}","taskId":"${AP(11)}"}`), // chave repetida: vale a última
    abrir(`\uFEFF{"taskId":"${AP(1)}"}`),
    abrirId(1, { origem: "fora" }),
    abrirId(10, { origem: "fora" }),
    abrirId(1, { origem: "nenhuma" }),
    abrirId(10, { origem: "nenhuma" }),
    abrirId(1, { origem: "null+referer" }),
    abrirId(1, { origem: "https" }),
  ],
});

// Fatia 18 (POST /api/abrir-claude): grupos `claude_`. O mesmo falso, copiado como cmd.exe,
// powershell.exe e claude.exe para `bin-claude` (na frente do PATH; o ROOT não tem nenhum dos
// três), faz o papel de cada um: o cmd lê o .ps1 do `-File`, grava o sidecar e sai; o
// powershell do foco sai com o código do arquivo de controle (`FALSO_CONTROLE`, um por grupo,
// igual nos dois lados) e apaga o .ps1. Nenhuma janela abre. A árvore fica em
// rust/f3/.arv-claude-* (a rota só aceita caminho dentro de E:\work); cada lado tem seu TEMP
// (com espaço), e a comparação troca o TEMP de cada lado, os UUID e os ms de 13 dígitos por
// rótulos. Os nomes das variáveis de ambiente que o cmd recebe são mostrados, não comparados
// (o Node passa o process.env do Next). Rode `claude_um` sozinho antes: 1 linha em cada log.
const CL = (n) => `cclaudesonda00000000000${String(n).padStart(2, "0")}`;
const SEMENTES_CLAUDE = (A) => [
  [1, `${A}${B}proj`, "Tarefa simples", null],
  [2, `${A}${B}proj${B}_HANDOFF.md`, `Título com espaço ${B}`, `desc "aspas" ${B}`],
  [3, `${A}${B}proj2`, `it's "x" %PATH% ^&|<> \t fim`, "  "],
  [4, `${A}${B}vazia`, "   ", "só descrição"],
  [5, `C:${B}Windows`, "fora", null],
  [6, `${A}${B}nao-existe`, "nao existe", null],
  [7, null, "sem caminho", null],
  [8, "  ", "caminho branco", null],
  [9, "rust", "relativo", null],
  [10, `${A}${B}proj`, "a".repeat(59) + "😀", `C:${B}pasta"nome"${B}`],
  [11, `${A.toUpperCase()}${B}PROJ${B}..${B}proj`, "maiúsculas", null],
];
for (let n = 1; n <= 11; n++) idsDaBase.add(CL(n));
let preparoClaude = null;
function prepararClaude() {
  if (preparoClaude) return preparoClaude;
  const falso = process.env.SONDA_EXPLORER ?? path.join(aqui, "explorer-falso", "target", "release", "explorer.exe");
  if (!existsSync(falso)) throw new Error(`falso ausente: ${falso} (cargo build --release em rust/f3/explorer-falso)`);
  const bin = path.join(dir, "bin-claude");
  mkdirSync(bin);
  copyFileSync(exe, path.join(bin, "server.exe"));
  for (const n of ["cmd.exe", "powershell.exe", "claude.exe", "explorer.exe"]) copyFileSync(falso, path.join(bin, n));
  for (const n of ["cmd.exe", "powershell.exe", "cmd.com", "powershell.com"]) {
    if (existsSync(path.join(raiz, n))) throw new Error(`${n} no ROOT: o libuv acharia esse antes do PATH`);
  }
  const arv = mkdtempSync(path.join(aqui, ".arv-claude-"));
  for (const p of ["proj", "proj2", "vazia"]) mkdirSync(path.join(arv, p));
  writeFileSync(path.join(arv, "proj", "_HANDOFF.md"), "# h\n");
  writeFileSync(path.join(arv, "proj2", "HANDOFF-a.md"), "# a\n");
  writeFileSync(path.join(arv, "proj2", "handoff-B.MD"), "# b\n");
  writeFileSync(path.join(arv, "proj2", "handoff.txt"), "x\n");
  const antigo = new Date(Date.now() - 3600_000);
  utimesSync(path.join(arv, "proj2", "HANDOFF-a.md"), antigo, antigo);
  preparoClaude = { bin, arv };
  return preparoClaude;
}
function semearClaude(banco, arv) {
  const db = new DatabaseSync(banco);
  const ins = db.prepare(`INSERT INTO "Task" ("id","title","description","workspace","sourcePath","createdAt","updatedAt") VALUES (?,?,?,'sonda',?,946684800000,946684800000)`);
  for (const [n, sp, t, d] of SEMENTES_CLAUDE(arv)) ins.run(CL(n), t, d, sp);
  db.close();
}
const claude = (body, extra = {}) => ({ m: "POST", p: "/api/abrir-claude", body, ...extra });
const claudeId = (n, extra = {}) => claude(JSON.stringify({ taskId: CL(n) }), extra);
const ESPERA_SIDECAR = 9000; // a rota tenta em 1, 3 e 8 s
// Por grupo: o arquivo de controle do falso e variáveis a mais (por lado: função do lado).
const CFG_CLAUDE = {
  claude_foco: { controle: "foco:4242=0" },
  claude_foco_lento: { controle: "foco:4242=sleep" },
  claude_cmd_falha: { controle: "cmd=1\ncmd_stderr=algo deu errado\\nlinha 2" },
  claude_sidecar_ruim: { controle: "sidecar=abc" },
  claude_sidecar_zero: { controle: "sidecar=  0042 " },
  claude_exe_ausente: { env: () => ({ TAREFAS_CLAUDE_EXE: path.join(dir, "nao", "claude.exe") }) },
  claude_temp_ruim: { env: () => ({ TEMP: path.join(dir, "nao existe"), TMP: path.join(dir, "nao existe") }) },
  // .env provisório no ROOT (os dois lados o leem ao subir; apagado no fim do grupo).
  claude_env: { dotenv: "SONDA_ENV_A=a-${SONDA_ENV_B}\nSONDA_ENV_B=b\nsonda_env_c=c\nSONDA_ENV_C=C\n" },
};
Object.assign(GRUPOS, {
  claude_um: [claudeId(1)],
  claude_abrir: [
    ...Array.from({ length: 11 }, (_, i) => claudeId(i + 1)),
    claude("null"),
    claude("[]"),
    claude("{}"),
    claude(""),
    claude("{ruim"),
    claude('{"taskId":5}'),
    claude('{"taskId":""}'),
    claude(`{"taskId":"${NAO}"}`),
    claudeId(1, { origem: "fora" }),
    claudeId(5, { origem: "fora" }), // 400 do workspace vem antes da origem
    claudeId(6, { origem: "nenhuma" }),
    claudeId(2, { origem: "nenhuma" }),
    claudeId(3, { espera: ESPERA_SIDECAR }),
    claudeId(1), // sessão aberta com sidecar: o foco falha (saída 1) e abre outra
  ],
  claude_foco: [claudeId(1, { espera: ESPERA_SIDECAR }), claudeId(1), claudeId(1, { origem: "fora" })],
  claude_foco_lento: [claudeId(1, { espera: ESPERA_SIDECAR }), claudeId(1)],
  claude_cmd_falha: [claudeId(2), claudeId(2)],
  claude_sidecar_ruim: [claudeId(1)],
  claude_sidecar_zero: [claudeId(1, { espera: ESPERA_SIDECAR }), claudeId(1)],
  claude_exe_ausente: [claudeId(1), claudeId(5), claudeId(6)],
  claude_temp_ruim: [claudeId(1)],
  claude_env: [claudeId(1)],
});

function subir(porta, banco, killSwitch, extra = {}) {
  const env = { ...process.env, PORT: String(porta), TAREFAS_PORTA_PUBLICA: String(porta), DATABASE_URL: `file:${banco.replaceAll("\\", "/")}`, ...extra.env };
  delete env.RUST_ANYTHING_UNIT_TAREFAS_API;
  delete env.RUST_ANYTHING_FALLBACK_LOG;
  if (killSwitch) env.RUST_ANYTHING_UNIT_TAREFAS_API = "original";
  if (extra.antesNoPath) {
    // No Windows a chave costuma ser "Path": trocar a que existe, sem criar uma segunda.
    const chave = Object.keys(env).find((k) => k.toUpperCase() === "PATH") ?? "PATH";
    env[chave] = `${extra.antesNoPath};${env[chave] ?? ""}`;
  }
  return spawn(extra.exe ?? exe, [], { env, cwd: extra.cwd, stdio: "ignore", windowsHide: true });
}

async function pronto(porta) {
  for (let i = 0; i < 120; i++) {
    try {
      if ((await fetch(`http://127.0.0.1:${porta}/api/jobruns`)).status < 500) return;
    } catch {}
    await new Promise((ok) => setTimeout(ok, 1000));
  }
  throw new Error(`porta ${porta} não respondeu em 120 s`);
}

function encerrar(filho) {
  try {
    execFileSync("taskkill", ["/PID", String(filho.pid), "/T", "/F"], { stdio: "ignore" });
  } catch {}
}

function cabecalhos(origem, porta) {
  const h = { "Content-Type": "application/json" };
  if (origem === "ok") h.Origin = `http://127.0.0.1:${porta}`;
  if (origem === "fora") h.Origin = `http://exemplo.test:${porta}`;
  if (origem === "https") h.Origin = `https://127.0.0.1:${porta}`;
  if (origem === "null+referer") Object.assign(h, { Origin: "null", Referer: `http://localhost:${porta}/hoje` });
  return h;
}

const campo = (obj, caminho) => caminho.split(".").reduce((o, k) => o?.[k], obj);

class Lado {
  constructor(porta, banco) {
    Object.assign(this, { porta, banco, respostas: [], novos: new Map() });
  }
  troca(texto) {
    return texto.replace(/\{\{(\d+):([^}]+)\}\}/g, (_, n, c) => String(campo(this.respostas[n], c)));
  }
  rotulo(id) {
    if (idsDaBase.has(id)) return id;
    if (!this.novos.has(id)) this.novos.set(id, `<id${this.novos.size + 1}>`);
    return this.novos.get(id);
  }
  normaliza(texto, t0, t1) {
    for (const [de, para] of this.subst ?? []) texto = texto.replaceAll(de, para);
    return texto
      .replace(/[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}/g, "<uuid>")
      .replace(/(?<![0-9])1[0-9]{12}(?![0-9])/g, (ms) => (Number(ms) >= t0 - 5000 && Number(ms) <= t1 + 5000 ? "<ms>" : ms))
      .replace(CUID, (id) => this.rotulo(id))
      .replace(/\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z/g, (iso) => {
        const ms = Date.parse(iso);
        return ms >= t0 - 5000 && ms <= t1 + 5000 ? "<agora>" : iso;
      });
  }
  async pedir(passo) {
    const r = await fetch(`http://127.0.0.1:${this.porta}${this.troca(passo.p)}`, {
      method: passo.m,
      headers: cabecalhos(passo.origem ?? "ok", this.porta),
      body: passo.body === undefined ? undefined : this.troca(passo.body),
    });
    const corpo = Buffer.from(await r.arrayBuffer()).toString("utf8");
    try {
      this.respostas.push(JSON.parse(corpo));
    } catch {
      this.respostas.push(null);
    }
    return { status: r.status, tipo: r.headers.get("content-type"), vary: r.headers.get("vary"), corpo };
  }
  despejo(t0, t1) {
    const db = new DatabaseSync(this.banco, { readOnly: true });
    const tabelas = db
      .prepare("select name from sqlite_master where type='table' and name not like 'sqlite_%' and name not like '_prisma%' order by name")
      .all()
      .map((t) => t.name);
    const out = {};
    for (const t of tabelas) {
      const st = db.prepare(`select * from "${t}"`);
      st.setReadBigInts(true); // Int acima de 2^53 (estouro gravado): fica bigint, o resto vira number
      out[t] = st
        .all()
        .map((l) => {
          const n = {};
          for (let [k, v] of Object.entries(l)) {
            if (typeof v === "bigint" && v >= BigInt(Number.MIN_SAFE_INTEGER) && v <= BigInt(Number.MAX_SAFE_INTEGER)) v = Number(v);
            if (typeof v === "number" && v >= t0 - 5000 && v <= t1 + 5000) n[k] = "<agora>";
            else if (typeof v === "string") n[k] = this.normaliza(v, t0, t1);
            else n[k] = v === null ? null : `${typeof v}:${v}`;
          }
          return JSON.stringify(n);
        })
        .sort();
    }
    db.close();
    return out;
  }
}

const filtro = process.argv[2] ?? "";
// Com SONDA_BASE os grupos `sug_` ficam de fora: as sementes usam tarefas do base.db.
const grupos = Object.entries(GRUPOS).filter(([nome]) => nome.includes(filtro) && !(process.env.SONDA_BASE && nome.startsWith("sug_")));
const dir = mkdtempSync(path.join(tmpdir(), "sonda-escrita-"));
let falhas = 0;
let total = 0;
for (const [nome, passos] of grupos) {
  const ehAbrir = nome.startsWith("abrir_");
  const ehClaude = nome.startsWith("claude_");
  const preparo = ehAbrir ? prepararAbrir() : ehClaude ? prepararClaude() : null;
  const bancos = ["rust", "node"].map((l) => {
    const d = path.join(dir, `${nome}-${l}.db`);
    copyFileSync(base, d);
    if (nome.startsWith("sug_")) semear(d);
    if (ehAbrir) semearAbrir(d, preparo.arv);
    if (ehClaude) semearClaude(d, preparo.arv);
    return d;
  });
  const logs = ["rust", "node"].map((l) => path.join(dir, `${nome}-${l}.explorer.log`));
  const cfg = CFG_CLAUDE[nome] ?? {};
  const temps = ["rust", "node"].map((l) => path.join(dir, `${nome} te mp ${l}`));
  const dotenv = path.join(raiz, ".env");
  if (cfg.dotenv) {
    if (existsSync(dotenv)) throw new Error(`${dotenv} já existe: a sonda não grava por cima`);
    writeFileSync(dotenv, cfg.dotenv);
  }
  if (ehClaude) {
    temps.forEach((t) => mkdirSync(t));
    writeFileSync(path.join(dir, `${nome}.controle`), `${cfg.controle ?? ""}\n`);
  }
  const envClaude = (i) => ({
    EXPLORER_FALSO_LOG: logs[i],
    FALSO_CONTROLE: path.join(dir, `${nome}.controle`),
    TEMP: temps[i],
    TMP: temps[i],
    TAREFAS_CLAUDE_EXE: path.join(preparo.bin, "claude.exe"),
    ...(cfg.env ? cfg.env(i) : {}),
  });
  const extra = (i) =>
    ehAbrir
      ? { exe: path.join(preparo.bin, "server.exe"), antesNoPath: preparo.bin, cwd: dir, env: { EXPLORER_FALSO_LOG: logs[i] } }
      : ehClaude
        ? { exe: path.join(preparo.bin, "server.exe"), antesNoPath: preparo.bin, cwd: dir, env: envClaude(i) }
        : {};
  const portas = [41000 + Math.floor(Math.random() * 1000), 42000 + Math.floor(Math.random() * 1000)];
  const filhos = [subir(portas[0], bancos[0], false, extra(0)), subir(portas[1], bancos[1], true, extra(1))];
  try {
    await Promise.all(portas.map(pronto));
    const [rust, node] = [new Lado(portas[0], bancos[0]), new Lado(portas[1], bancos[1])];
    if (ehClaude) {
      // O TEMP de cada lado vira <temp>, escapado em JSON e cru.
      [rust, node].forEach((l, i) => {
        const t = envClaude(i).TEMP;
        l.subst = [[JSON.stringify(t).slice(1, -1), "<temp>"], [t, "<temp>"]];
      });
    }
    const t0 = Date.now();
    for (const [i, passo] of passos.entries()) {
      total++;
      const [a, b] = await Promise.all([rust.pedir(passo), node.pedir(passo)]);
      if (passo.espera) await new Promise((ok) => setTimeout(ok, passo.espera));
      const t1 = Date.now();
      const na = rust.normaliza(a.corpo, t0, t1);
      const nb = node.normaliza(b.corpo, t0, t1);
      // d5: divergência aceita no texto (mensagem do V8 ou do Prisma); compara status, tipo e vary.
      const ok = a.status === b.status && a.tipo === b.tipo && a.vary === b.vary && (passo.d5 || na === nb);
      if (!ok) falhas++;
      const rot = `${passo.m} ${passo.p}${passo.origem ? ` [${passo.origem}]` : ""} ${JSON.stringify(passo.body ?? "").slice(0, 40)}`;
      console.log(`${ok ? (passo.d5 && na !== nb ? "igual(d5)" : "igual    ") : "DIFERENTE"} ${nome}#${i} ${rot} (${a.status}/${b.status})`);
      if (process.env.SONDA_VER) console.log(`  node: ${b.status} ${nb.slice(0, 400)}`);
      if (!ok) console.log(`  rust: ${a.tipo} ${na.slice(0, 300)}\n  node: ${b.tipo} ${nb.slice(0, 300)}`);
    }
    if (ehClaude) await new Promise((ok) => setTimeout(ok, ESPERA_SIDECAR)); // captura do PID em segundo plano
    const t1 = Date.now();
    const [da, db] = [rust.despejo(t0, t1), node.despejo(t0, t1)];
    total++;
    const difs = [...new Set([...Object.keys(da), ...Object.keys(db)])].filter((t) => JSON.stringify(da[t]) !== JSON.stringify(db[t]));
    if (difs.length) {
      falhas++;
      console.log(`DIFERENTE ${nome} banco inteiro: tabelas ${difs.join(", ")}`);
      for (const t of difs) {
        const sa = new Set(da[t] ?? []), sb = new Set(db[t] ?? []);
        for (const l of sa) if (!sb.has(l)) console.log(`  só rust ${t}: ${l.slice(0, 300)}`);
        for (const l of sb) if (!sa.has(l)) console.log(`  só node ${t}: ${l.slice(0, 300)}`);
      }
    } else {
      console.log(`igual     ${nome} banco inteiro (${Object.keys(da).length} tabelas)`);
    }
    if (ehAbrir || ehClaude) {
      // O falso grava antes de sair e a rota espera o processo: o log já está completo aqui.
      total++;
      const t1b = Date.now();
      const envs = [];
      const ler = (f, i) =>
        (existsSync(f) ? readFileSync(f, "utf8").split("\n").filter(Boolean) : []).map((l) => {
          if (!ehClaude) return l;
          const o = JSON.parse(l);
          if (o.env !== undefined) envs[i] = [...(envs[i] ?? []), o.env];
          delete o.env;
          return [rust, node][i].normaliza(JSON.stringify(o), t0, t1b);
        });
      const [la, lb] = logs.map(ler);
      if (ehClaude && envs[0] && envs[1]) {
        const [ea, eb] = [new Set(envs[0][0].split(",")), new Set(envs[1][0].split(","))];
        const so = (x, y) => [...x].filter((k) => !y.has(k)).join(" ");
        console.log(`  ambiente do cmd: só rust [${so(ea, eb)}] só node [${so(eb, ea)}]`);
      }
      const igual = JSON.stringify(la) === JSON.stringify(lb);
      if (!igual) falhas++;
      console.log(`${igual ? "igual    " : "DIFERENTE"} ${nome} explorer.exe chamado (${la.length}/${lb.length} vezes)`);
      const n = Math.max(la.length, lb.length);
      for (let i = 0; i < n; i++) {
        if (process.env.SONDA_VER || la[i] !== lb[i]) console.log(`  rust: ${la[i]}\n  node: ${lb[i]}`);
      }
    }
  } finally {
    filhos.forEach(encerrar);
    if (cfg.dotenv) rmSync(dotenv, { force: true });
  }
}
if (preparoClaude && !process.env.SONDA_MANTER) rmSync(preparoClaude.arv, { recursive: true, force: true });
console.log(`${total - falhas}/${total} iguais`);
process.exit(falhas ? 1 : 0);
