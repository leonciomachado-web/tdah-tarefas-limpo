// Projeto Rust, F3 (sessoes, subfatia 1): confere que um corpo de
// `GET /api/sessoes` traz CADA ramo que a base ficticia (gerar-sessoes.mjs +
// acrescentar-base.mjs) planejou. Serve para o corpo gravado
// (rust/app-cases/http/024-sessoes.body, com "[..]" no lugar de datas) e para
// uma resposta ao vivo. Uso:
//   node rust/f3/conferir-sessoes.mjs <arquivo.json | http://127.0.0.1:PORTA/api/sessoes>
// Sai com codigo 1 se algum ramo faltar.
import { readFileSync } from "node:fs";

const fonte = process.argv[2] ?? "rust/app-cases/http/024-sessoes.body";
const texto = fonte.startsWith("http") ? await (await fetch(fonte)).text() : readFileSync(fonte, "utf8");
const j = JSON.parse(texto);

const porFim = (sufixo) => j.sessoes.find((s) => s.claudeSessionId.toLowerCase().endsWith(sufixo.toLowerCase()));
const falhas = [];
const conferir = (nome, ok) => {
  if (!ok) falhas.push(nome);
  console.log(`${ok ? "ok  " : "FALTA"} ${nome}`);
};
const data = (v) => typeof v === "string" && v.length > 0; // "[..]" no corpo gravado

const k1 = porFim("000000000001");
const k2 = porFim("000000000002");
const k3 = porFim("000000000003");
const k4 = porFim("000000000004");
const k5 = porFim("000000000005");
const k6 = porFim("000000000006");
const k7 = porFim("000000000007");
const o1 = porFim("000000000011");
const o2 = porFim("000000000012");
const o3 = porFim("0000000000AB");
const o5 = porFim("000000000015");

conferir("11 sessoes (7 do app + 4 orfas; O4 fora da varredura)", j.sessoes.length === 11 && !porFim("000000000014"));
conferir("ordem: app por spawnedAt desc, depois orfas por mtime desc (empate O5 antes de O3)",
  j.sessoes.map((s) => s.claudeSessionId.slice(-4).toUpperCase()).join(",") === "0007,0006,0004,0003,0002,0001,0005,0011,0012,0015,00AB");
conferir("(a) K1 encerrada_no_banco, 2 turnos, resumo do turno mais novo", k1?.motivo === "encerrada_no_banco" && k1.turnos === 2 && k1.ultimoTurnoResumo?.includes("mais novo"));
conferir("K1 dedup entre arquivos: tokens 23858, subagentes 5581, custo numerico", k1?.tokens === 23858 && k1.tokensSubagentes === 5581 && typeof k1.custoUsd === "number");
conferir("(b) K2 sem_spawn_pid; aguardando pelo transcript_path do sidecar", k2?.motivo === "sem_spawn_pid_registrado" && k2.ultimoTurnoEm === null && ["2099-01-05T10:00:00.000Z", "[..]"].includes(k2.aguardandoAprovacao?.desde) && k2.aguardandoAprovacao.mensagem?.includes("Bash"));
conferir("(c) K3 reboot_invalidou_pid; service_tier: custo nulo; sidecar mais velho que o transcript", k3?.motivo === "reboot_invalidou_pid" && k3.custoUsd === null && k3.tokens === 1000 && k3.aguardandoAprovacao === null);
conferir("(d) K4 identidade_rejeitada, encerradaEm gravado agora, sem turno: tokens 0 e custo nulo", k4?.motivo === "identidade_rejeitada" && k4.estado === "encerrada" && data(k4.encerradaEm) && k4.tokens === 0 && k4.custoUsd === null);
conferir("K5 fora da varredura: ultimoTurnoEm nulo, tokens contados, modelo nao tabelado, sidecar ignorado", k5?.ultimoTurnoEm === null && k5.tokens === 363 && k5.modelosNaoTabelados.join() === "modelo-ficticio-x" && k5.aguardandoAprovacao === null && k5.workspace === "fora dos workspaces");
conferir("K6 sidecar de 30 h sem transcript nao conta", k6 && k6.aguardandoAprovacao === null);
conferir("K7 sidecar de 2 h: aguardando com mensagem nula; cwd com barra normal resolve workspace", k7?.aguardandoAprovacao?.mensagem === null && k7.workspace === "produtos");
conferir("O1 orfa: cwd da 1a linha com cwd, workspace do WorkLog, aguardando com BOM e desde = mtime", o1?.origemApp === false && o1.cwd === "E:\\exemplo\\financas" && o1.turnos === 1 && data(o1.aguardandoAprovacao?.desde) && o1.aguardandoAprovacao.desde !== "2099-01-05T10:00:00.000Z");
conferir("O1 <synthetic> zerado entra como nao tabelado na sessao (custo nulo)", o1?.modelosNaoTabelados.join() === "<synthetic>" && o1.custoUsd === null && o1.tokens === 15494 && o1.tokensSubagentes === 70);
conferir("O2 so subagente: cwd do WorkLog, workspace pelo cwd", o2?.cwd === "E:\\exemplo\\comercial" && o2.workspace === "comercial" && o2.tokens === 660);
conferir("O3 nome maiusculo achado; tokens das duas linhas", o3?.tokens === 8250 && o3.workspace === "musica");
conferir("O5 em duas pastas: cwd da primeira, tokens somados", o5?.cwd === "E:\\exemplo\\financas\\primeira" && o5.tokens === 324);

const d = j.diagnostico;
conferir("diagnostico: rejeitada 1, sem pid 3, reboot 1", d.identidadeRejeitada === 1 && d.semSpawnPidRegistrado === 3 && d.rebootInvalidouPid === 1 && d.identidadeErro === 0);
const a = d.anomaliasTranscript;
conferir("anomalias: descartadas 3, sem chave 1, divergencia 1, lacuna 1 (500)", a.linhasDescartadas === 3 && a.linhasSemChave === 1 && a.divergenciasSessionId === 1 && a.linhasSemQuebraDeCache === 1 && a.tokensCacheSemQuebra === 500);

const c5 = j.janelas.cincoHoras;
const c7 = j.janelas.seteDias;
conferir("5 h: custo numerico; <synthetic> zerado fora dos nao tabelados", typeof c5.custoUsd === "number" && c5.modelosNaoTabelados.length === 0 && "<synthetic>" in c5.porModelo);
conferir("7 d: custo nulo pelo service_tier do K3 (so nesta janela)", c7.custoUsd === null && c7.tokens > c5.tokens);
conferir("7 d tem opus-4-7 (3 dias) e nao a linha de 10 dias", c7.porModelo["claude-opus-4-7"]?.input === 2500 && !("claude-opus-4-7" in c5.porModelo));

console.log(falhas.length === 0 ? "\nTODOS os ramos presentes." : `\n${falhas.length} ramo(s) faltando.`);
process.exit(falhas.length === 0 ? 0 : 1);
