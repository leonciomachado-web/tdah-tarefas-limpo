// Projeto Rust, F3 (sessoes, subfatia 1): gera a base FICTICIA de transcripts e
// sidecars que `GET /api/sessoes` le do disco. Roda a cada subida do servidor
// (chamado pelo rust/f0/reset-banco.mjs), porque mtimes e timestamps das linhas
// sao relativos a hora REAL: a rota usa `new Date()` e nao aceita outro "agora".
//
// Margens (rust/f3/sessoes-inventario.md): nada perto de 30 min, 5 h, 24 h,
// 7 dias ou 8 dias. Linha "dentro das 5 h" fica 2 h antes de agora; "dentro dos
// 7 dias e fora das 5 h", 3 dias antes; "fora dos 7 dias", 10 dias antes.
//
// Saida em rust/f3/sessoes-gerado/ (ignorada pelo git): o sidecar de aprovacao
// guarda um `transcript_path` absoluto, que tem o caminho real do disco.
// Todo `cwd` e ficticio (E:\exemplo\...). Nenhum dado real.
//
// Variaveis para o servidor (gravar, replay e sonda):
//   TAREFAS_CLAUDE_PROJECTS_DIR  = <saida>/projetos
//   TAREFAS_SIDECAR_APROVACAO_DIR = <saida>/aprovacao
//   TEMP e TMP = C:\Temp (os sidecars de PID ficam em os.tmpdir(); NAO dentro da
//   saida: o gravador usa TEMP e o reset apaga a saida a cada subida)
import { mkdirSync, rmSync, writeFileSync, utimesSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const aqui = path.dirname(fileURLToPath(import.meta.url));
export const SAIDA = path.join(aqui, "sessoes-gerado");

const MIN = 60 * 1000;
const HORA = 60 * MIN;
const DIA = 24 * HORA;

// Ids das sessoes (36 caracteres hex). K = tem linha em SessaoClaude; O = orfa
// (so transcript). O K1 reaproveita a sessao do WorkLog ficticio 1.
export const ID = {
  K1: "00000000-0000-4000-8000-000000000001",
  K2: "5e550000-0000-4000-8000-000000000002",
  K3: "5e550000-0000-4000-8000-000000000003",
  K4: "5e550000-0000-4000-8000-000000000004",
  K5: "5e550000-0000-4000-8000-000000000005",
  K6: "5e550000-0000-4000-8000-000000000006",
  K7: "5e550000-0000-4000-8000-000000000007",
  O1: "5e550000-0000-4000-8000-000000000011",
  O2: "5e550000-0000-4000-8000-000000000012",
  // Maiusculo de proposito: o indice de descoberta compara em minusculo, a
  // lista de recentes guarda o nome como esta no disco.
  O3: "5E550000-0000-4000-8000-0000000000AB",
  O4: "5e550000-0000-4000-8000-000000000014",
  O5: "5e550000-0000-4000-8000-000000000015",
  OUTRA: "5e550000-0000-4000-8000-0000000000ff",
};

function uso(input, output, cacheRead = 0, c5m = 0, c1h = 0, extra = {}) {
  return {
    input_tokens: input,
    output_tokens: output,
    cache_read_input_tokens: cacheRead,
    cache_creation_input_tokens: c5m + c1h,
    cache_creation: { ephemeral_5m_input_tokens: c5m, ephemeral_1h_input_tokens: c1h },
    ...extra,
  };
}

function assistente({ sessionId, ts, model, id, requestId, usage, sidechain, cwd }) {
  const linha = { type: "assistant", sessionId, timestamp: ts };
  if (cwd) linha.cwd = cwd;
  if (sidechain !== undefined) linha.isSidechain = sidechain;
  if (requestId) linha.requestId = requestId;
  const message = { model, usage, content: [{ type: "text", text: "conteudo ficticio, o parser nao le" }] };
  if (id) message.id = id;
  linha.message = message;
  return JSON.stringify(linha);
}

function usuario(sessionId, cwd, ts) {
  return JSON.stringify({ type: "user", sessionId, cwd, timestamp: ts, message: { role: "user", content: "pedido ficticio" } });
}

function gravar(caminho, linhas, mtimeMs) {
  mkdirSync(path.dirname(caminho), { recursive: true });
  writeFileSync(caminho, linhas.join("\n") + "\n", "utf8");
  const t = new Date(mtimeMs);
  utimesSync(caminho, t, t);
}

export function gerarSessoes(agoraMs = Date.now()) {
  rmSync(SAIDA, { recursive: true, force: true });
  const projetos = path.join(SAIDA, "projetos");
  const aprovacao = path.join(SAIDA, "aprovacao");
  const fora = path.join(SAIDA, "fora");
  mkdirSync(projetos, { recursive: true });
  mkdirSync(aprovacao, { recursive: true });
  mkdirSync(fora, { recursive: true });

  // Base = hora cheia de agora (Sao Paulo e UTC-3 sem horario de verao, entao
  // a hora cheia UTC e a local coincidem). Com base no minuto real, as linhas
  // caiam juntas ou separadas nos baldes por hora conforme o relogio, e a
  // ordem de insercao de `janelas.*.porModelo` mudava entre gravacao e replay.
  // Linhas dentro da janela de 5 h ficam a no maximo ~3h40 da base: se a hora
  // virar entre o reset e o GET, a janela anda 1 balde e ainda as cobre.
  const base = Math.floor(agoraMs / HORA) * HORA;
  const iso = (deltaMs) => new Date(base - deltaMs).toISOString();
  const em = (deltaMs) => base - deltaMs;
  const pastaProdutos = path.join(projetos, "E--exemplo-produtos");
  const pastaFinancas = path.join(projetos, "E--exemplo-financas");
  const pastaOutra = path.join(projetos, "E--exemplo-outra");

  // K1: encerrada no banco. Principal + subagente; o turno que despacha o
  // subagente aparece nos dois arquivos com o MESMO message.id (dedup entre
  // arquivos). Tres modelos, primeira aparicao fora da ordem alfabetica.
  gravar(
    path.join(pastaProdutos, `${ID.K1}.jsonl`),
    [
      usuario(ID.K1, "E:\\exemplo\\produtos", iso(2 * HORA + 10 * MIN)),
      assistente({ sessionId: ID.K1, ts: iso(2 * HORA + 9 * MIN), model: "claude-sonnet-5", id: "msg_k1_a", usage: uso(1234, 567, 8901, 234, 0) }),
      // mesma resposta em 2 blocos: mesma chave, conta 1 vez
      assistente({ sessionId: ID.K1, ts: iso(2 * HORA + 9 * MIN), model: "claude-sonnet-5", id: "msg_k1_a", usage: uso(1234, 567, 8901, 234, 0) }),
      assistente({ sessionId: ID.K1, ts: iso(2 * HORA + 5 * MIN), model: "claude-opus-5-5", id: "msg_k1_despacho", usage: uso(321, 77, 4500, 0, 1111) }),
      assistente({ sessionId: ID.K1, ts: iso(3 * DIA), model: "claude-haiku-4-5", id: "msg_k1_b", usage: uso(999, 333, 0, 0, 0) }),
    ],
    em(2 * HORA + 5 * MIN)
  );
  gravar(
    path.join(pastaProdutos, ID.K1, "subagents", "agent-a1.jsonl"),
    [
      assistente({ sessionId: ID.K1, ts: iso(2 * HORA + 5 * MIN), model: "claude-opus-5-5", id: "msg_k1_despacho", usage: uso(321, 77, 4500, 0, 1111), sidechain: true, cwd: "E:\\exemplo\\worktree" }),
      assistente({ sessionId: ID.K1, ts: iso(2 * HORA + 4 * MIN), model: "claude-haiku-4-5", id: "msg_k1_sub1", usage: uso(4321, 210, 1000, 50, 0), sidechain: true }),
    ],
    em(2 * HORA + 4 * MIN)
  );

  // K3: reboot invalidou o PID. service_tier nao standard: custo nulo, e
  // contamina so as janelas em que a sessao tem bucket. A linha fica 3 dias
  // atras: anula o custo dos 7 dias e deixa o das 5 h com numero.
  gravar(
    path.join(pastaFinancas, `${ID.K3}.jsonl`),
    [
      usuario(ID.K3, "E:\\exemplo\\financas\\caso-x", iso(100 * MIN)),
      assistente({ sessionId: ID.K3, ts: iso(3 * DIA), model: "claude-opus-5-5", id: "msg_k3_a", usage: uso(700, 300, 0, 0, 0, { service_tier: "priority" }) }),
    ],
    em(90 * MIN)
  );

  // K4: PID que nao existe (ESRCH) com bootAt no futuro: identidade negada,
  // a rota fecha a sessao no banco. Transcript sem turno do assistente.
  gravar(path.join(pastaOutra, `${ID.K4}.jsonl`), [usuario(ID.K4, "E:\\exemplo\\comercial", iso(5 * HORA))], em(5 * HORA - 7 * MIN));

  // K5: encerrada; transcript com mtime fora da varredura de 8 dias. Some do
  // ultimoTurnoEm, mas o lerSessao acha o arquivo e conta os tokens. Modelo
  // com sufixo de data (tabelado) e modelo fora da tabela.
  gravar(
    path.join(pastaOutra, `${ID.K5}.jsonl`),
    [
      assistente({ sessionId: ID.K5, ts: iso(10 * DIA), model: "claude-haiku-4-5-20251001", id: "msg_k5_a", usage: uso(111, 222, 0, 0, 0) }),
      assistente({ sessionId: ID.K5, ts: iso(10 * DIA), model: "modelo-ficticio-x", id: "msg_k5_b", usage: uso(10, 20, 0, 0, 0) }),
    ],
    em(10 * DIA)
  );

  // O1: orfa com todas as anomalias do parser.
  gravar(
    path.join(pastaFinancas, `${ID.O1}.jsonl`),
    [
      JSON.stringify({ type: "summary", summary: "resumo ficticio sem cwd" }),
      usuario(ID.O1, "E:\\exemplo\\financas", iso(2 * HORA + 30 * MIN)),
      "{isto nao e json",
      "null",
      JSON.stringify({ type: "assistant", sessionId: ID.O1, timestamp: iso(2 * HORA + 20 * MIN), message: { id: "msg_o1_sem_usage", model: "claude-fable-5-1" } }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 20 * MIN), model: "claude-fable-5-1", usage: uso(50, 60, 70, 0, 0) }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 15 * MIN), model: "claude-fable-5-1", id: "msg_o1_lacuna", usage: { input_tokens: 5, output_tokens: 6, cache_creation_input_tokens: 500 } }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 12 * MIN), model: "claude-sonnet-5-5", requestId: "req_o1_a", usage: uso(800, 90, 12000, 0, 0) }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 12 * MIN), model: "claude-sonnet-5-5", requestId: "req_o1_a", usage: uso(800, 90, 12000, 0, 0) }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 10 * MIN), model: "claude-haiku-4-5", id: "msg_o1_inline", usage: uso(40, 30, 0, 0, 0), sidechain: true }),
      assistente({ sessionId: ID.O1, ts: "data-invalida", model: "claude-sonnet-5-5", id: "msg_o1_sem_hora", usage: uso(3, 4, 0, 0, 0) }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 8 * MIN), model: "<synthetic>", id: "msg_o1_sintetico", usage: uso(0, 0, 0, 0, 0) }),
      assistente({ sessionId: ID.O1, ts: iso(2 * HORA + 6 * MIN), model: "claude-fable-5-1", id: "msg_o1_padrao", usage: uso(17, 19, 2300, 0, 0, { service_tier: "standard" }) }),
    ],
    em(2 * HORA)
  );

  // O2: so subagentes, sem arquivo principal (cwd vem do WorkLog). Um
  // subagente traz outro sessionId na linha: divergencia contada, fora da soma.
  gravar(
    path.join(pastaProdutos, ID.O2, "subagents", "agent-ok.jsonl"),
    [assistente({ sessionId: ID.O2, ts: iso(3 * HORA), model: "claude-sonnet-5", id: "msg_o2_a", usage: uso(600, 60, 0, 0, 0), sidechain: true, cwd: "E:\\exemplo\\sub" })],
    em(3 * HORA)
  );
  gravar(
    path.join(pastaProdutos, ID.O2, "subagents", "agent-divergente.jsonl"),
    [assistente({ sessionId: ID.OUTRA, ts: iso(3 * HORA), model: "claude-sonnet-5", id: "msg_o2_b", usage: uso(9999, 9999, 0, 0, 0), sidechain: true })],
    em(3 * HORA + 2 * MIN)
  );

  // O3 (nome em maiusculo): linha nos 7 dias (fora das 5 h) e linha fora dos 7.
  const mtimeEmpate = em(4 * HORA);
  gravar(
    path.join(pastaOutra, `${ID.O3}.jsonl`),
    [
      usuario(ID.O3, "E:\\exemplo\\musica", iso(10 * DIA)),
      assistente({ sessionId: ID.O3, ts: iso(10 * DIA), model: "claude-opus-4-7", id: "msg_o3_velha", usage: uso(5000, 500, 0, 0, 0) }),
      assistente({ sessionId: ID.O3, ts: iso(3 * DIA), model: "claude-opus-4-7", id: "msg_o3_7d", usage: uso(2500, 250, 0, 0, 0) }),
    ],
    mtimeEmpate
  );

  // O4: mtime de 9 dias, fora da varredura. Nao aparece.
  gravar(
    path.join(pastaOutra, `${ID.O4}.jsonl`),
    [assistente({ sessionId: ID.O4, ts: iso(9 * DIA), model: "claude-sonnet-5", id: "msg_o4", usage: uso(1, 1, 0, 0, 0) })],
    em(9 * DIA)
  );

  // O5: mesmo sessionId em duas pastas de projeto; mtime EMPATADO com o O3.
  gravar(
    path.join(pastaFinancas, `${ID.O5}.jsonl`),
    [usuario(ID.O5, "E:\\exemplo\\financas\\primeira", iso(3 * HORA + 40 * MIN)), assistente({ sessionId: ID.O5, ts: iso(3 * HORA + 39 * MIN), model: "claude-opus-5", id: "msg_o5_a", usage: uso(123, 45, 0, 0, 0) })],
    mtimeEmpate
  );
  gravar(
    path.join(pastaOutra, `${ID.O5}.jsonl`),
    [usuario(ID.O5, "E:\\exemplo\\outra\\segunda", iso(3 * HORA + 35 * MIN)), assistente({ sessionId: ID.O5, ts: iso(3 * HORA + 34 * MIN), model: "claude-opus-5", id: "msg_o5_b", usage: uso(67, 89, 0, 0, 0) })],
    em(4 * HORA + 30 * MIN)
  );

  // Ruido que a varredura ignora: .jsonl com nome que nao e sessao, arquivo
  // solto na raiz, pasta com nome que nao e sessao.
  gravar(path.join(pastaOutra, "notas.jsonl"), ["{}"], em(HORA));
  gravar(path.join(projetos, "solto.jsonl"), ["{}"], em(HORA));
  gravar(path.join(pastaOutra, "nao-e-sessao", "subagents", "agent-x.jsonl"), ["{}"], em(HORA));

  // Transcript FORA da pasta de projetos, so apontado pelo sidecar do K2.
  const transcriptForaK2 = path.join(fora, `${ID.K2}.jsonl`);
  gravar(transcriptForaK2, [usuario(ID.K2, "E:\\exemplo\\financas\\caso", iso(3 * HORA))], em(3 * HORA));

  // Sidecars de aprovacao. `at` fixo onde existe (desde estavel no corpo).
  const sidecar = (id, obj, mtimeMs, bom = false) => {
    const caminho = path.join(aprovacao, `${id}.json`);
    writeFileSync(caminho, (bom ? "\uFEFF" : "") + JSON.stringify(obj), "utf8");
    const t = new Date(mtimeMs);
    utimesSync(caminho, t, t);
  };
  // K2: sem transcript na varredura; o transcript_path do sidecar e mais velho -> aguardando.
  sidecar(ID.K2, { at: "2099-01-05T10:00:00.000Z", message: "Claude precisa da sua permissão para usar \"Bash\"", transcript_path: transcriptForaK2 }, em(HORA));
  // K3: transcript (90 min) mais novo que o sidecar (3 h) -> nao aguarda.
  sidecar(ID.K3, { at: "2099-01-05T11:00:00.000Z", message: "permissão antiga" }, em(3 * HORA));
  // K5: encerrada no banco; o sidecar nunca e lido.
  sidecar(ID.K5, { at: "2099-01-05T12:00:00.000Z", message: "não deve aparecer" }, em(HORA));
  // K6: sem transcript, sidecar de 30 h -> nao conta.
  sidecar(ID.K6, { at: "2099-01-05T13:00:00.000Z", message: "sidecar velho" }, em(30 * HORA));
  // K7: sem transcript, sidecar de 2 h, mensagem vazia -> aguardando com mensagem nula.
  sidecar(ID.K7, { at: "2099-01-05T14:00:00.000Z", message: "" }, em(2 * HORA));
  // O1: sidecar (1 h) mais novo que o transcript (2 h), com BOM e sem `at` -> desde = mtime.
  sidecar(ID.O1, { message: "Orfã aguardando" }, em(HORA), true);
  // O3: sidecar ilegivel -> ignorado.
  writeFileSync(path.join(aprovacao, `${ID.O3}.json`), "{nao e json", "utf8");
  utimesSync(path.join(aprovacao, `${ID.O3}.json`), new Date(em(HORA)), new Date(em(HORA)));

  return {
    projetos,
    aprovacao,
  };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const r = gerarSessoes();
  console.log(`sessoes ficticias em ${SAIDA}`);
  console.log(JSON.stringify(r, null, 2));
}
