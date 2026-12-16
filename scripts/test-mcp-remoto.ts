// Teste da etapa 2 do conector remoto (mcp-remoto/). Roda SÓ contra um banco SINTÉTICO criado aqui
// (prisma/tarefas.mcp-remoto-test.db). Nunca toca tarefas.db nem cópia dele.
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdtempSync, readdirSync, rmSync, unlinkSync } from "node:fs";
import { randomBytes } from "node:crypto";
import http from "node:http";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { ok, report, resetTestDb } from "./test-helpers.ts";
import { CAMPOS_TAREFA, HOST, PORTA_PADRAO, TETO_CARACTERES } from "../mcp-remoto/config.ts";

const DB_REL = "./prisma/tarefas.mcp-remoto-test.db";
resetTestDb(DB_REL);
const DB_ABS = path.resolve(DB_REL);

// ---------------------------------------------------------------- semente sintética
const { prisma } = await import("../lib/prisma.ts");

const objA = await prisma.goal.create({ data: { title: "SEGREDO-objetivo-A", description: "SEGREDO-desc-goal" } });
const objB = await prisma.goal.create({ data: { title: "SEGREDO-objetivo-B", parentGoalId: objA.id } });
const objC = await prisma.goal.create({ data: { title: "SEGREDO-objetivo-C" } });

// 120 tarefas de "produtos": 1 em cada 7 concluída e com data antiga (testa a ordem); descrição de 2000 caracteres.
const produtos = [];
for (let i = 0; i < 120; i++) {
  const concluida = i % 7 === 0;
  produtos.push({
    title: `SEGREDO-produtos-${i}`,
    workspace: "produtos",
    status: concluida ? "done" : "todo",
    plannedFor: concluida ? `2026-01-${String((i % 28) + 1).padStart(2, "0")}` : `2026-12-${String((i % 28) + 1).padStart(2, "0")}`,
    deadline: "2026-12-30",
    description: "d".repeat(2000),
    sourcePath: `E:\\work\\produtos\\caso-${i}`,
    sourceSessionId: `sess-${i}`,
    priority: "alta",
    googleEventId: `evento-secreto-${i}`,
    ...(i === 3 ? { goalId: objA.id } : {}),
    ...(i === 4 ? { goalId: objB.id, status: "done" } : {}),
    ...(i === 5 ? { goalId: objA.id } : {}),
  });
}
await prisma.task.createMany({ data: produtos });
await prisma.task.createMany({
  data: [
    { title: "SEGREDO-financas-1", workspace: "financas", plannedFor: "2026-11-30", description: "SEGREDO-projeto" },
    { title: "SEGREDO-financas-2", workspace: "financas", plannedFor: "2026-12-01", goalId: objC.id },
    { title: "SEGREDO-musica-1", workspace: "musica", plannedFor: "2026-12-02" },
  ],
});
const longa = await prisma.task.create({
  data: { title: "SEGREDO-descricao-longa", workspace: "produtos", description: "L".repeat(6000), plannedFor: "2027-01-01" },
});
const media = await prisma.task.create({
  data: { title: "SEGREDO-descricao-media", workspace: "produtos", description: "M".repeat(3000), plannedFor: "2027-01-02" },
});
const semOpcionais = await prisma.task.create({
  data: { title: "SEGREDO-sem-opcionais", workspace: "produtos", plannedFor: "2027-01-03" },
});
const financas1 = await prisma.task.findFirstOrThrow({ where: { title: "SEGREDO-financas-1" } });
await prisma.$disconnect();

// ---------------------------------------------------------------- processos filhos
const TOKEN = randomBytes(24).toString("base64url"); // token de teste, semeado no armazém temporário do servidor de teste
const AUTH = { Authorization: `Bearer ${TOKEN}` };
const EMAIL_TESTE = "teste@exemplo.invalid";
const pastasTemp: string[] = [];
const novaPasta = (): string => {
  const d = mkdtempSync(path.join(os.tmpdir(), "mcp-remoto-teste-"));
  pastasTemp.push(d);
  return d;
};
const PORTA_S1 = 3029; // todos os workspaces
const PORTA_S2 = 3030; // só produtos e musica

interface Filho {
  proc: ChildProcess;
  saida: () => string;
}

function subir(porta: number, workspaces?: string): Promise<Filho> {
  return new Promise((resolve, reject) => {
    const env: NodeJS.ProcessEnv = { ...process.env };
    env.TAREFAS_REMOTO_DB = DB_ABS;
    env.TAREFAS_REMOTO_PORT = String(porta);
    env.TAREFAS_REMOTO_EMAIL_PERMITIDO = EMAIL_TESTE;
    env.TAREFAS_REMOTO_DADOS = novaPasta();
    env.TESTE_TOKEN = TOKEN;
    if (workspaces) env.TAREFAS_REMOTO_WORKSPACES = workspaces;
    else delete env.TAREFAS_REMOTO_WORKSPACES;
    const proc = spawn(process.execPath, ["--import", "tsx", "scripts/servidor-teste-mcp-remoto.ts"], { env, stdio: ["ignore", "pipe", "pipe"] });
    let buf = "";
    proc.stdout!.on("data", (d) => (buf += d));
    proc.stderr!.on("data", (d) => (buf += d));
    const t = setTimeout(() => reject(new Error(`servidor da porta ${porta} não subiu: ${buf}`)), 30000);
    const olhar = setInterval(() => {
      if (buf.includes("ouvindo em")) {
        clearTimeout(t);
        clearInterval(olhar);
        resolve({ proc, saida: () => buf });
      }
    }, 100);
    proc.on("exit", (code) => {
      clearInterval(olhar);
      reject(new Error(`servidor da porta ${porta} saiu com código ${code}: ${buf}`));
    });
  });
}

function rodarEntrada(env: Record<string, string>): Promise<{ codigo: number | null; saida: string }> {
  return new Promise((resolve) => {
    const base: NodeJS.ProcessEnv = { ...process.env };
    delete base.TAREFAS_REMOTO_DB;
    const proc = spawn(process.execPath, ["--import", "tsx", "mcp-remoto/index.ts"], {
      env: { ...base, ...env },
      stdio: ["ignore", "pipe", "pipe"],
    });
    let buf = "";
    proc.stdout!.on("data", (d) => (buf += d));
    proc.stderr!.on("data", (d) => (buf += d));
    const t = setTimeout(() => proc.kill(), 20000);
    proc.on("exit", (codigo) => {
      clearTimeout(t);
      resolve({ codigo, saida: buf });
    });
  });
}

function parar(f: Filho): Promise<void> {
  return new Promise((resolve) => {
    if (f.proc.exitCode !== null) return resolve();
    f.proc.removeAllListeners("exit");
    f.proc.on("exit", () => resolve());
    f.proc.kill();
    setTimeout(resolve, 5000);
  });
}

function porta_aberta(host: string, porta: number, ms = 1500): Promise<boolean> {
  return new Promise((resolve) => {
    const s = net.connect({ host, port: porta });
    const fim = (r: boolean) => {
      s.destroy();
      resolve(r);
    };
    s.setTimeout(ms, () => fim(false));
    s.on("connect", () => fim(true));
    s.on("error", () => fim(false));
  });
}

function requisicao(
  porta: number,
  opts: { method: string; path: string; headers?: Record<string, string>; body?: string },
): Promise<{ status: number; headers: http.IncomingHttpHeaders; corpo: string }> {
  return new Promise((resolve, reject) => {
    const req = http.request(
      { host: HOST, port: porta, method: opts.method, path: opts.path, headers: opts.headers },
      (res) => {
        let corpo = "";
        res.on("data", (d) => (corpo += d));
        res.on("end", () => resolve({ status: res.statusCode ?? 0, headers: res.headers, corpo }));
      },
    );
    req.on("error", reject);
    if (opts.body) req.write(opts.body);
    req.end();
  });
}

async function cliente(porta: number): Promise<Client> {
  const c = new Client({ name: "test-client", version: "0.1.0" });
  await c.connect(new StreamableHTTPClientTransport(new URL(`http://${HOST}:${porta}/mcp`), { requestInit: { headers: AUTH } }));
  return c;
}

type Resp = { isError?: boolean; content?: unknown };
const textoDe = (r: Resp): string => (r.content as Array<{ text: string }>)[0].text;
const jsonDe = (r: Resp): any => JSON.parse(textoDe(r));

// ---------------------------------------------------------------- 0. entrada recusa banco não explícito
console.log("\n[entrada] sem banco explícito");
{
  const r = await rodarEntrada({});
  ok(r.codigo === 1, "sem TAREFAS_REMOTO_DB o processo sai com código 1");
  ok(r.saida.includes("TAREFAS_REMOTO_DB"), "a mensagem diz qual variável falta");
  const inexistente = path.resolve("./prisma/nao-deve-ser-criado-mcp-remoto.db");
  const r2 = await rodarEntrada({ TAREFAS_REMOTO_DB: inexistente });
  ok(r2.codigo === 1, "banco inexistente: o processo sai com código 1");
  ok(!existsSync(inexistente), "banco inexistente: NENHUM arquivo foi criado");
  const r3 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS, TAREFAS_REMOTO_WORKSPACES: "inexistente" });
  ok(r3.codigo === 1, "workspace desconhecido na configuração: o processo sai com código 1");
  const dadosVazios = novaPasta();
  const r4 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS });
  ok(r4.codigo === 1 && r4.saida.includes("TAREFAS_REMOTO_EMAIL_PERMITIDO"), "sem e-mail permitido: sai com erro que diz qual variável falta");
  const r5 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS, TAREFAS_REMOTO_EMAIL_PERMITIDO: EMAIL_TESTE });
  ok(r5.codigo === 1 && r5.saida.includes("TAREFAS_REMOTO_DADOS"), "sem pasta de dados do OAuth: sai com erro");
  const r6 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS, TAREFAS_REMOTO_EMAIL_PERMITIDO: EMAIL_TESTE, TAREFAS_REMOTO_DADOS: dadosVazios, TAREFAS_REMOTO_URL_PUBLICA: "http://exemplo.invalid" });
  ok(r6.codigo === 1 && r6.saida.includes("https"), "URL pública http fora de localhost: sai com erro");
  const r7 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS, TAREFAS_REMOTO_EMAIL_PERMITIDO: EMAIL_TESTE, TAREFAS_REMOTO_DADOS: dadosVazios });
  ok(r7.codigo === 1 && r7.saida.includes("GOOGLE_CLIENT_ID"), "sem credenciais do Google: sai com erro");
  ok(readdirSync(dadosVazios).length === 0, "sem credenciais do Google: nenhum arquivo criado na pasta de dados");
  const r8 = await rodarEntrada({ TAREFAS_REMOTO_DB: DB_ABS, TAREFAS_REMOTO_EMAIL_PERMITIDO: EMAIL_TESTE, TAREFAS_REMOTO_DADOS: dadosVazios, GOOGLE_CLIENT_ID: "x", GOOGLE_CLIENT_SECRET: "y" });
  ok(r8.codigo === 1 && r8.saida.includes("gerar-cliente"), "sem cliente OAuth cadastrado: sai com erro e indica o gerador");
}

console.log("\n[config] padrões");
ok(PORTA_PADRAO === 3020, "porta padrão é 3020");
ok(HOST === "127.0.0.1", "host fixo é 127.0.0.1");

const s1 = await subir(PORTA_S1);
const s2 = await subir(PORTA_S2, "produtos,musica");

try {
  const c1 = await cliente(PORTA_S1);
  const c2 = await cliente(PORTA_S2);

  console.log("\n[ferramentas]");
  const tools = (await c1.listTools()).tools.map((t) => t.name).sort();
  ok(JSON.stringify(tools) === JSON.stringify(["listar_objetivos", "listar_tarefas", "ver_tarefa"]), "expõe exatamente as 3 ferramentas de leitura");

  // Contagens esperadas, calculadas da própria semente: o padrão do conector é só NÃO concluídas.
  const produtosAbertas = produtos.filter((t) => t.status !== "done").length + 3; // + longa, média, sem opcionais
  const produtosConcluidas = produtos.filter((t) => t.status === "done").length;
  const abertasTodos = produtosAbertas + 3; // + 2 de financas + 1 de musica

  console.log("\n[a] sem filtro: só não concluídas, primeira página");
  const semFiltro = (await c1.callTool({ name: "listar_tarefas", arguments: {} })) as Resp;
  const semFiltroJson = jsonDe(semFiltro);
  ok(semFiltro.isError !== true, "listar_tarefas sem filtro não dá erro (o padrão é só não concluídas)");
  ok(semFiltroJson.total === abertasTodos, `total sem filtro = só abertas (${abertasTodos}), veio ${semFiltroJson.total}`);
  ok(semFiltroJson.tarefas.every((t: any) => t.status !== "done"), "sem filtro, nenhuma tarefa concluída aparece");
  ok(semFiltroJson.retornadas <= 50, "sem filtro, a primeira página tem no máximo 50 tarefas");

  console.log("\n[b] tamanho");
  const prod = (await c1.callTool({ name: "listar_tarefas", arguments: { workspace: "produtos" } })) as Resp;
  const prodTexto = textoDe(prod);
  const prodJson = jsonDe(prod);
  ok(prod.isError !== true, "listar_tarefas com workspace funciona");
  ok(prodTexto.length <= TETO_CARACTERES, `texto com ${prodTexto.length} caracteres, no máximo ${TETO_CARACTERES}`);
  ok(prodJson.total === produtosAbertas, `total conta todas as abertas do filtro (${produtosAbertas}), veio ${prodJson.total}`);
  ok(prodJson.retornadas <= 50 && prodJson.retornadas > 0, `retornadas dentro de 1 a 50 (veio ${prodJson.retornadas})`);
  ok(prodJson.truncado === true && typeof prodJson.aviso === "string" && typeof prodJson.proximoCursor === "string", "truncado true, aviso e proximoCursor presentes quando há mais");
  console.log(`    (informativo: página de ${prodJson.retornadas} tarefas, ${prodTexto.length} caracteres)`);

  console.log("\n[c] campos");
  const permitidos = new Set<string>([...CAMPOS_TAREFA, "descriptionTruncada"]);
  const todasChaves = new Set<string>();
  for (const t of prodJson.tarefas) for (const k of Object.keys(t)) todasChaves.add(k);
  ok([...todasChaves].every((k) => permitidos.has(k)), `só campos aprovados: ${[...todasChaves].join(",")}`);
  ok(!todasChaves.has("googleEventId") && !todasChaves.has("goalId"), "googleEventId e goalId nunca aparecem");
  ok(prodJson.tarefas.every((t: any) => !t.description || t.description.length <= 500), "descrição da lista com no máximo 500 caracteres");
  ok(prodJson.tarefas.some((t: any) => t.descriptionTruncada === true), "descriptionTruncada marca o corte");
  ok(!prodTexto.includes("evento-secreto"), "o texto não contém valor de googleEventId");

  console.log("\n[ordem]");
  ok(prodJson.tarefas.every((t: any) => t.status !== "done"), "o padrão não traz concluídas");
  const datas = prodJson.tarefas.map((t: any) => t.plannedFor as string);
  ok(datas.every((d: string, i: number) => i === 0 || datas[i - 1] <= d), "data planejada em ordem crescente");
  const concl = jsonDe((await c1.callTool({ name: "listar_tarefas", arguments: { workspace: "produtos", status: "done" } })) as Resp);
  ok(concl.total === produtosConcluidas && concl.tarefas.every((t: any) => t.status === "done"), `status=done traz só concluídas (${produtosConcluidas})`);

  console.log("\n[paginação por cursor]");
  const andar = async (limite: number | undefined, extra: Record<string, unknown>) => {
    const ids: string[] = [];
    const tamanhos: number[] = [];
    let cursor: string | undefined;
    let paginas = 0;
    let ultima: any;
    while (paginas < 40) {
      const r = (await c1.callTool({ name: "listar_tarefas", arguments: { ...extra, ...(limite ? { limite } : {}), ...(cursor ? { cursor } : {}) } })) as Resp;
      const j = jsonDe(r);
      paginas++;
      tamanhos.push(textoDe(r).length);
      for (const t of j.tarefas) ids.push(t.id);
      ultima = j;
      if (!j.truncado || typeof j.proximoCursor !== "string") break;
      cursor = j.proximoCursor;
    }
    return { ids, tamanhos, paginas, ultima };
  };
  const p30 = await andar(30, { workspace: "produtos" });
  ok(new Set(p30.ids).size === p30.ids.length && p30.ids.length === produtosAbertas, `páginas de 30: todas as ${produtosAbertas} abertas, sem repetir (${p30.ids.length} em ${p30.paginas} páginas)`);
  ok(p30.paginas === Math.ceil(produtosAbertas / 30), "número de páginas = teto(abertas / 30)");
  ok(p30.ultima.truncado === false && p30.ultima.proximoCursor === undefined, "a última página não tem proximoCursor e truncado é false");
  const p200 = await andar(200, { workspace: "produtos" });
  ok(new Set(p200.ids).size === p200.ids.length && p200.ids.length === produtosAbertas, `limite 200 (o teto de caracteres encurta a página): ainda todas as ${produtosAbertas}, sem repetir nem pular (${p200.paginas} páginas)`);
  ok(p200.tamanhos.every((n) => n <= TETO_CARACTERES), `nenhuma página passou de ${TETO_CARACTERES} caracteres (maior: ${Math.max(...p200.tamanhos)})`);
  ok(p200.paginas >= 2, "com limite 200 e descrições longas, o teto de caracteres obriga a mais de uma página");
  const pDone = await andar(7, { workspace: "produtos", status: "done" });
  ok(pDone.ids.length === produtosConcluidas && new Set(pDone.ids).size === produtosConcluidas, "paginar concluídas (status=done) também percorre tudo, sem repetir");
  const acima = (await c1.callTool({ name: "listar_tarefas", arguments: { limite: 201 } })) as Resp;
  ok(acima.isError === true, "limite acima de 200 é recusado");
  const zero = (await c1.callTool({ name: "listar_tarefas", arguments: { limite: 0 } })) as Resp;
  ok(zero.isError === true, "limite 0 é recusado");
  const ruim = (await c1.callTool({ name: "listar_tarefas", arguments: { cursor: "isto-nao-e-cursor" } })) as Resp;
  ok(ruim.isError === true && textoDe(ruim).includes("Cursor inválido") && textoDe(ruim).length < 100, "cursor inválido: erro curto e claro");
  const falso = Buffer.from(JSON.stringify([0, "x", null, 0, 0, "i"])).toString("base64url");
  const injecao = (await c1.callTool({ name: "listar_tarefas", arguments: { cursor: falso } })) as Resp;
  ok(injecao.isError === true, "cursor bem formado mas com data inválida é recusado");

  console.log("\n[filtros]");
  const antes = jsonDe((await c1.callTool({ name: "listar_tarefas", arguments: { dueBefore: "2026-12-01" } })) as Resp);
  ok(antes.tarefas.length > 0 && antes.tarefas.every((t: any) => t.plannedFor <= "2026-12-01"), "dueBefore filtra pela data planejada");
  const soStatus = jsonDe((await c1.callTool({ name: "listar_tarefas", arguments: { status: "done" } })) as Resp);
  ok(soStatus.tarefas.every((t: any) => t.status === "done"), "filtro de status funciona sozinho");

  console.log("\n[d] workspace fora da lista (servidor 2: só produtos e musica)");
  const vetado = (await c2.callTool({ name: "listar_tarefas", arguments: { workspace: "financas" } })) as Resp;
  ok(vetado.isError === true && textoDe(vetado).includes("não disponível"), "workspace vetado dá erro");
  const s2Status = jsonDe((await c2.callTool({ name: "listar_tarefas", arguments: { dueBefore: "2027-12-31" } })) as Resp);
  ok(s2Status.tarefas.every((t: any) => t.workspace === "produtos" || t.workspace === "musica"), "sem workspace, só aparecem os permitidos");
  ok(!textoDe({ content: [{ text: JSON.stringify(s2Status) }] }).includes("SEGREDO-financas"), "nenhuma tarefa de financas vaza no servidor 2");
  const s1Todos = jsonDe((await c1.callTool({ name: "listar_tarefas", arguments: { dueBefore: "2026-12-02" } })) as Resp);
  ok(s1Todos.tarefas.some((t: any) => t.workspace === "financas"), "no servidor 1 (todos) financas aparece");

  console.log("\n[ver_tarefa]");
  const vJur2 = (await c2.callTool({ name: "ver_tarefa", arguments: { id: financas1.id } })) as Resp;
  const vInex = (await c2.callTool({ name: "ver_tarefa", arguments: { id: "id-que-nao-existe" } })) as Resp;
  ok(vJur2.isError === true && textoDe(vJur2) === textoDe(vInex), "id de workspace vetado dá a MESMA mensagem de id inexistente");
  ok(textoDe(vInex).length < 60 && !/prisma|sqlite|select/i.test(textoDe(vInex)), "erro curto, sem texto do Prisma");
  const vJur1 = jsonDe((await c1.callTool({ name: "ver_tarefa", arguments: { id: financas1.id } })) as Resp);
  ok(vJur1.title === "SEGREDO-financas-1" && vJur1.description === "SEGREDO-projeto", "servidor 1 devolve a tarefa com título e descrição como estão");
  const vLonga = jsonDe((await c1.callTool({ name: "ver_tarefa", arguments: { id: longa.id } })) as Resp);
  ok(vLonga.description.length === 4000 && vLonga.descriptionTruncada === true, "descrição de 6000 sai cortada em 4000 com marcador");
  const vMedia = jsonDe((await c1.callTool({ name: "ver_tarefa", arguments: { id: media.id } })) as Resp);
  ok(vMedia.description.length === 3000 && vMedia.descriptionTruncada === undefined, "descrição de 3000 sai inteira");
  const vSem = jsonDe((await c1.callTool({ name: "ver_tarefa", arguments: { id: semOpcionais.id } })) as Resp);
  ok(!("sourcePath" in vSem) && !("sourceSessionId" in vSem) && !("description" in vSem), "campos nulos não aparecem");
  const vProd = jsonDe((await c1.callTool({ name: "ver_tarefa", arguments: { id: (await (async () => {
    const lista = jsonDe((await c1.callTool({ name: "listar_tarefas", arguments: { workspace: "produtos", status: "todo" } })) as Resp);
    return lista.tarefas[0];
  })()).id } })) as Resp);
  ok(typeof vProd.sourcePath === "string" && typeof vProd.sourceSessionId === "string", "sourcePath e sourceSessionId aparecem nas tarefas que os têm");
  ok(!("googleEventId" in vProd) && !("goalId" in vProd), "ver_tarefa também não mostra googleEventId nem goalId");

  console.log("\n[objetivos]");
  const obj = jsonDe((await c1.callTool({ name: "listar_objetivos", arguments: {} })) as Resp);
  const chavesObj = new Set<string>();
  for (const o of obj.objetivos) for (const k of Object.keys(o)) chavesObj.add(k);
  ok(
    [...chavesObj].every((k) => ["id", "title", "status", "parentGoalId", "totalTasks", "tasksConcluidas"].includes(k)),
    `objetivos só com campos aprovados: ${[...chavesObj].join(",")}`,
  );
  ok(!JSON.stringify(obj).includes("SEGREDO-desc-goal"), "descrição de objetivo não sai");
  const porTitulo = new Map<string, any>(obj.objetivos.map((o: any) => [o.title, o]));
  const a = porTitulo.get("SEGREDO-objetivo-A");
  const b = porTitulo.get("SEGREDO-objetivo-B");
  ok(a && a.totalTasks === 3 && a.tasksConcluidas === 1, `objetivo A soma o subobjetivo B (3 tarefas, 1 concluída): ${a?.totalTasks}/${a?.tasksConcluidas}`);
  ok(b && b.parentGoalId === objA.id && b.totalTasks === 1 && b.tasksConcluidas === 1, "subobjetivo B com o pai certo e progresso próprio");
  const idxA = obj.objetivos.findIndex((o: any) => o.id === objA.id);
  const idxB = obj.objetivos.findIndex((o: any) => o.id === objB.id);
  ok(idxA >= 0 && idxB === idxA + 1, "lista plana em pré-ordem (pai antes do filho)");
  const obj2 = jsonDe((await c2.callTool({ name: "listar_objetivos", arguments: {} })) as Resp);
  const c2Titulo = new Map<string, any>(obj2.objetivos.map((o: any) => [o.title, o]));
  ok(c2Titulo.get("SEGREDO-objetivo-C")?.totalTasks === 0, "servidor 2 não conta tarefa de financas no progresso");

  console.log("\n[sem sessão]");
  await c1.close();
  const outro = await cliente(PORTA_S1);
  const de_novo = (await outro.callTool({ name: "listar_tarefas", arguments: { workspace: "musica" } })) as Resp;
  ok(jsonDe(de_novo).total === 1, "duas conexões independentes funcionam em sequência");
  const b1 = (await outro.callTool({ name: "ver_tarefa", arguments: { id: semOpcionais.id } })) as Resp;
  const b2 = (await outro.callTool({ name: "ver_tarefa", arguments: { id: semOpcionais.id } })) as Resp;
  ok(b1.isError !== true && b2.isError !== true, "chamadas seguidas na mesma conexão funcionam");
  await outro.close();
  const init = await requisicao(PORTA_S1, {
    method: "POST",
    path: "/mcp",
    headers: { ...AUTH, "content-type": "application/json", accept: "application/json, text/event-stream", host: `127.0.0.1:${PORTA_S1}` },
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: "initialize",
      params: { protocolVersion: "2025-03-26", capabilities: {}, clientInfo: { name: "raw", version: "0" } },
    }),
  });
  ok(init.status === 200 && init.headers["mcp-session-id"] === undefined, "a resposta de initialize não traz cabeçalho de sessão");

  console.log("\n[http]");
  const hostRuim = await requisicao(PORTA_S1, { method: "POST", path: "/mcp", headers: { host: "evil.example", "content-type": "application/json" }, body: "{}" });
  ok(hostRuim.status === 403, "cabeçalho Host de outro domínio dá 403");
  const semToken = await requisicao(PORTA_S1, { method: "POST", path: "/mcp", headers: { "content-type": "application/json" }, body: "{}" });
  ok(semToken.status === 401 && String(semToken.headers["www-authenticate"] ?? "").includes("resource_metadata="), "sem token, POST /mcp dá 401 com o endereço de descoberta");
  const get = await requisicao(PORTA_S1, { method: "GET", path: "/mcp", headers: AUTH });
  ok(get.status === 405, "GET /mcp dá 405");
  const raiz = await requisicao(PORTA_S1, { method: "GET", path: "/" });
  ok(raiz.status === 404 && !/express|cannot get/i.test(raiz.corpo) && raiz.headers["x-powered-by"] === undefined, "rota desconhecida dá 404 curto, sem pista do Express");
  const apiTasks = await requisicao(PORTA_S1, { method: "GET", path: "/api/tasks" });
  ok(apiTasks.status === 404, "/api/tasks dá 404");
  const jsonRuim = await requisicao(PORTA_S1, { method: "POST", path: "/mcp", headers: { ...AUTH, "content-type": "application/json" }, body: "{ruim" });
  ok(jsonRuim.status === 400 && !/node_modules|\bat /.test(jsonRuim.corpo), "JSON inválido dá 400 sem pilha de erro");

  console.log("\n[e] a porta não responde fora do loopback");
  const ip = Object.values(os.networkInterfaces())
    .flat()
    .find((i) => i && i.family === "IPv4" && !i.internal)?.address;
  if (ip) {
    ok((await porta_aberta("127.0.0.1", PORTA_S1)) === true, "responde em 127.0.0.1");
    ok((await porta_aberta(ip, PORTA_S1)) === false, `NÃO responde no IP da rede (${ip})`);
  } else {
    console.log("  (sem interface de rede externa nesta máquina: teste (e) não aplicável, não conta)");
  }

  console.log("\n[log]");
  const log = s1.saida() + s2.saida();
  ok(/ferramenta=listar_tarefas linhas=\d+ ms=\d+/.test(log), "o log registra ferramenta, linhas e duração");
  ok(!log.includes("SEGREDO-"), "o log não contém título nem descrição de tarefa");
  await c2.close();
} finally {
  await parar(s1);
  await parar(s2);
}

console.log("\n[encerramento]");
ok((await porta_aberta("127.0.0.1", PORTA_S1)) === false, `porta ${PORTA_S1} livre depois de matar o servidor 1`);
ok((await porta_aberta("127.0.0.1", PORTA_S2)) === false, `porta ${PORTA_S2} livre depois de matar o servidor 2`);
ok((await porta_aberta("127.0.0.1", PORTA_PADRAO)) === false, `porta ${PORTA_PADRAO} (padrão) nunca foi aberta pelo teste`);

for (const sufixo of ["", "-wal", "-shm", "-journal"]) {
  try {
    unlinkSync(DB_ABS + sufixo);
  } catch {
    /* arquivo não existe */
  }
}
ok(!existsSync(DB_ABS), "banco sintético apagado no fim");
for (const d of pastasTemp) rmSync(d, { recursive: true, force: true });
ok(pastasTemp.every((d) => !existsSync(d)), "pastas temporárias do OAuth apagadas");

report();
