import { ok, report } from "./test-helpers.ts";
import { botaoJaEnviei, chavesPausadas, estaPausada, MAX_PAUSAS, ntfyPulado, separarPausas, lerRespostas, pausaAte, textoConfirmacaoPausa, topicoRespostaValido, CORPO_RESPOSTA, PAUSA_MS } from "./vigia-prazo-fatal-resposta.ts";

const TOPICO_FALSO = "tarefas-resp-TESTE0000000000000000"; // valor de teste, não é o tópico real
const BASE = "https://ntfy.example.com/";

console.log("botão");
const b = botaoJaEnviei(BASE, TOPICO_FALSO)!;
ok(b.length === 1 && b[0].action === "http" && b[0].method === "POST", "um botão http POST");
ok(b[0].url === `https://ntfy.example.com/${TOPICO_FALSO}`, "url aponta ao tópico de resposta, sem barra dupla");
ok(!("headers" in b[0]) && !JSON.stringify(b).toLowerCase().includes("bearer") && !JSON.stringify(b).toLowerCase().includes("authorization"), "nenhum token ou header no botão");
ok(b[0].label === "Já enviei" && b[0].clear === true, "rótulo e clear");
ok(botaoJaEnviei(BASE, undefined) === undefined, "sem variável: sem botão");
ok(botaoJaEnviei(BASE, "curto") === undefined, "nome curto demais: sem botão");
ok(botaoJaEnviei(BASE, "tarefas-prazo-fatal") === undefined || topicoRespostaValido("tarefas-prazo-fatal"), "validador coerente");
ok(!topicoRespostaValido("a/b/../../x" + "x".repeat(20)), "barra no nome é rejeitada");

console.log("leitura do tópico de resposta");
const linhas = [
  JSON.stringify({ event: "open", time: 1000 }),
  JSON.stringify({ event: "message", time: 2000, message: CORPO_RESPOSTA }),
  JSON.stringify({ event: "message", time: 2100, message: "outra coisa" }),
  "lixo que não é json",
  JSON.stringify({ event: "message", time: 2200, message: "ja-enviei\n".trim() }),
].join("\n");
let ultimaUrl = "", ultimoHeaders: unknown;
const fake = async (u: string, init?: RequestInit) => { ultimaUrl = u; ultimoHeaders = init?.headers; return { ok: true, status: 200, text: async () => linhas }; };
const rs = await lerRespostas(fake, BASE, TOPICO_FALSO, undefined, "tk_x");
ok(rs.length === 2 && rs[0].time === 2000 && rs[1].time === 2200, "só mensagens com o corpo combinado");
ok(ultimaUrl.endsWith(`/${TOPICO_FALSO}/json?poll=1&since=12h`), "primeira leitura: since=12h");
ok(JSON.stringify(ultimoHeaders).includes("Bearer tk_x"), "leitura usa o token do PC (só na leitura)");
await lerRespostas(fake, BASE, TOPICO_FALSO, 2200);
ok(ultimaUrl.endsWith("since=2201"), "cursor avança");
const ruim = async () => ({ ok: false, status: 403, text: async () => "" });
let erro = "";
try { await lerRespostas(ruim, BASE, TOPICO_FALSO, undefined); } catch (e) { erro = (e as Error).message; }
ok(erro.includes("403"), "erro HTTP vira exceção");

console.log("quais escadas a resposta pausa (nunca conclui)");
const t0 = (sec: number) => new Date(sec * 1000).toISOString();
const inicio = { "A|2026-11-27T23:59": t0(1500), "B|2026-11-27T23:59": t0(5000) };
const alvo = chavesPausadas(rs, inicio);
ok(alvo.length === 1 && alvo[0].startsWith("A|"), "pausa A (escada iniciada antes da resposta), não B (iniciada depois: resposta antiga não pausa escada nova)");
ok(chavesPausadas([], inicio).length === 0, "sem resposta: nada");
ok(chavesPausadas(rs, {}).length === 0, "tarefa sem escada iniciada nunca é pausada");

console.log("pausa de 2h e retomada");
ok(PAUSA_MS === 2 * 60 * 60_000, "pausa = 2 horas");
const agora = new Date("2026-11-27T20:00:00");
const ate = pausaAte(agora);
ok(ate.getTime() - agora.getTime() === 7_200_000, "pausaAte = agora + 2h");
ok(estaPausada(ate.toISOString(), new Date("2026-11-27T21:59:00")), "21h59: ainda pausada");
ok(!estaPausada(ate.toISOString(), new Date("2026-11-27T22:00:00")), "22h00: pausa acabou, alertas voltam");
ok(!estaPausada(ate.toISOString(), new Date("2026-11-27T22:30:00")), "depois da pausa: não pausada");
ok(!estaPausada(undefined, agora), "sem pausa registrada: não pausada");

console.log("integração com a escada (degrauDevido): pausa suprime e retomada reenvia");
const { degrauDevido } = await import("../lib/prazoFatal.ts");
const tf = { id: "A", deadline: "2026-11-27", deadlineTime: "23:59", plannedFor: null, plannedTime: null };
const em = (hhmm: string) => new Date(`2026-11-27T${hhmm}:00`);
const ult = em("20:59").getTime();
const pausa = pausaAte(em("21:00")).toISOString(); // até 23:00
const alertaEm = (hhmm: string) => !estaPausada(pausa, em(hhmm)) && degrauDevido(tf, em(hhmm), ["comecar", "confirmar"], ult).disparar !== null;
ok(!alertaEm("21:30"), "21h30 em pausa: ntfy não sai");
ok(!alertaEm("22:45"), "22h45 em pausa: ntfy não sai");
ok(degrauDevido(tf, em("22:45"), ["comecar", "confirmar"], ult).disparar !== null, "22h45: a escada seguiria devida (é o que mantém o Pushover)");
ok(alertaEm("23:00"), "23h00 pausa acabou: ntfy volta sozinho");

console.log("limite de 2 pausas por tarefa e escada");
ok(MAX_PAUSAS === 2, "limite = 2");
const kA = "A|2026-11-27T23:59", kB = "B|2026-11-27T23:59";
let r = separarPausas([kA, kB], {});
ok(r.pausar.length === 2 && r.ignoradas.length === 0, "1ª pausa: ambas passam");
r = separarPausas([kA, kB], { [kA]: 1 });
ok(r.pausar.length === 2, "2ª pausa de A ainda passa");
r = separarPausas([kA, kB], { [kA]: 2, [kB]: 1 });
ok(r.pausar.join() === kB && r.ignoradas.join() === kA, "3ª resposta de A é ignorada; B (1 pausa) passa");

console.log("a pausa suprime só o ntfy; Pushover segue");
const pausadoAte = { [kA]: pausaAte(new Date("2026-11-27T21:00:00")).toISOString() }; // até 23:00
ok(ntfyPulado([kA], pausadoAte, new Date("2026-11-27T22:00:00")), "grupo todo pausado: ntfy pulado (Pushover não depende dessa função e é sempre enviado)");
ok(!ntfyPulado([kA, kB], pausadoAte, new Date("2026-11-27T22:00:00")), "grupo com tarefa não pausada: ntfy sai");
ok(!ntfyPulado([kA], pausadoAte, new Date("2026-11-27T23:00:00")), "pausa acabou: ntfy volta");
ok(!ntfyPulado([], pausadoAte, new Date("2026-11-27T22:00:00")), "grupo vazio: não pula");
const jobFonte = (await import("node:fs")).readFileSync("scripts/job-vigia-prazo-fatal.ts", "utf8");
ok(/pulaNtfy \? Promise\.resolve\(\) : push\(/.test(jobFonte) && /pushPushover\(tx\.titulo, tx\.mensagem\)\]/.test(jobFonte), "no job só o push ntfy é condicionado à pausa; pushPushover é sempre chamado");
ok(!/estaPausada\(estado\.pausadoAte[^)]*\)\) continue/.test(jobFonte), "o laço de degraus não pula mais a tarefa pausada (senão o Pushover também pararia)");

console.log("texto da confirmação e tarefa continua aberta");
const c = textoConfirmacaoPausa(new Date("2026-11-27T23:00:00"), 1);
ok(c.mensagem.includes("23:00") && c.mensagem.includes("continua aberta") && c.mensagem.includes("concluí-la no app"), "confirmação diz até HH:MM e que a tarefa segue aberta");
const fonte = (await import("node:fs")).readFileSync("scripts/job-vigia-prazo-fatal.ts", "utf8") + (await import("node:fs")).readFileSync("scripts/vigia-prazo-fatal-resposta.ts", "utf8");
ok(!/completeTask|status:\s*"done"/.test(fonte.replace(/status:\s*\{\s*not:\s*"done"\s*\}/g, "")), "caminho da resposta não conclui tarefa (sem completeTask)");

report();
