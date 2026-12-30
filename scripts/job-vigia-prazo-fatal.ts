// Rodado pela tarefa agendada "Claude-Rotina-TarefasVigiaPrazoFatal" a cada 10 min
// (_sistema/rotinas/job-vigia-prazo-fatal.cmd). Sem modelo, sem custo de token.
// Plano: docs/plano-alerta-prazo-fatal-celular-2026-11-24.md
//
// Tarefa fatal = aberta, com deadline e "#fatal" na descrição. Para cada uma, dispara o
// degrau devido (lib/prazoFatal.ts): push ntfy prioridade 5 (único canal desde 18/12/2026: Pushover removido).
// Nos degraus "confirmar" e "ultima" o alerta é reenviado a cada ~10 min até concluir a tarefa
// ou chegar o prazo. A ligação pelo Twilio (_sistema/rotinas/twilio-ligar.ps1) só sai com
// VIGIA_LIGAR=1 (desligada em 24/11: o filtro de chamada do Android a derruba). Concluir a
// tarefa (status done) interrompe a escada.
//
// Uso: npx tsx scripts/job-vigia-prazo-fatal.ts [--simular] [--agora=2026-11-24T21:00]
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { spawnSync } from "node:child_process";
import { prisma, initPrisma } from "../lib/prisma.ts";
import { chaveEstado, degrauDevido, ehFatal, ligaNoDegrau, textoAlerta, comTitulos, type Degrau } from "../lib/prazoFatal.ts";
import { topicoAlerta, topicoAlertaEhPublicoPadrao } from "../lib/ntfy.ts";
import { enviarSinalVivo, montarSinal } from "../lib/vigiaVivo.ts";
import { botaoJaEnviei, chavesPausadas, MAX_PAUSAS, ntfyPulado, pausaVale, lerRespostas, pausaAte, separarPausas, textoConfirmacaoPausa, topicoRespostaValido } from "./vigia-prazo-fatal-resposta.ts";

const ESTADO = process.env.TAREFAS_VIGIA_ESTADO || "E:/work/_sistema/rotinas/estado/vigia-prazo-fatal.json";
const LIGAR = process.env.TAREFAS_VIGIA_LIGAR || "E:\\work\\_sistema\\rotinas\\twilio-ligar.ps1";
const simular = process.argv.includes("--simular");
const argAgora = process.argv.find((a) => a.startsWith("--agora="));
const agora = argAgora ? new Date(argAgora.slice(8)) : new Date();

// Estado: { degraus: chave -> degraus já enviados, ultimo: chave -> ISO do último alerta,
// inicio: chave -> ISO do primeiro alerta, pausadoAte: chave -> ISO até quando a escada está pausada (botão "Já enviei"), pausas: chave -> nº de pausas usadas (máx. 2), respostaDesde: epoch s da última resposta lida }.
// Arquivo antigo (mapa plano chave -> degraus) é aceito e convertido.
interface Estado { degraus: Record<string, string[]>; ultimo: Record<string, string>; inicio: Record<string, string>; pausadoAte: Record<string, string>; pausas: Record<string, number>; respostaDesde?: number }
function carregarEstado(): Estado {
  if (!existsSync(ESTADO)) return { degraus: {}, ultimo: {}, inicio: {}, pausadoAte: {}, pausas: {} };
  const bruto = JSON.parse(readFileSync(ESTADO, "utf8"));
  if (bruto && typeof bruto === "object" && "degraus" in bruto) {
    return { degraus: bruto.degraus ?? {}, ultimo: bruto.ultimo ?? {}, inicio: bruto.inicio ?? bruto.ultimo ?? {}, pausadoAte: bruto.pausadoAte ?? {}, pausas: bruto.pausas ?? {}, respostaDesde: bruto.respostaDesde };
  }
  return { degraus: bruto ?? {}, ultimo: {}, inicio: {}, pausadoAte: {}, pausas: {} };
}
const estado = carregarEstado();

async function push(titulo: string, mensagem: string, confirmacao = false): Promise<void> {
  const url = process.env.NTFY_URL;
  const topic = topicoAlerta();
  if (!url) throw new Error("NTFY_URL ausente");
  const r = await fetch(url.replace(/\/$/, ""), {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      ...(process.env.NTFY_TOKEN ? { Authorization: `Bearer ${process.env.NTFY_TOKEN}` } : {}),
    },
    // Botão "Já enviei": só existe com NTFY_TOPICO_RESPOSTA válido. Sem token no botão (tópico público).
    body: JSON.stringify({
      topic, title: titulo, message: mensagem, priority: confirmacao ? 3 : 5, tags: [confirmacao ? "white_check_mark" : "rotating_light"],
      // Confirmação de pausa não leva botão.
      ...(confirmacao ? {} : { actions: botaoJaEnviei(url, process.env.NTFY_TOPICO_RESPOSTA) }),
    }),
  });
  if (!r.ok) throw new Error(`ntfy respondeu ${r.status}`);
}

function ligar(fala: string): void {
  const r = spawnSync("pwsh", ["-NoProfile", "-File", LIGAR, "-Mensagem", fala], { encoding: "utf8", timeout: 60_000 });
  if (r.status !== 0) throw new Error(`twilio-ligar saiu com ${r.status}: ${r.stderr ?? ""}`);
}

await initPrisma();
const abertas = await prisma.task.findMany({
  where: { deadline: { not: null }, status: { not: "done" } },
  select: { id: true, title: true, description: true, deadline: true, deadlineTime: true, plannedFor: true, plannedTime: true },
});
const fatais = abertas.filter((t) => ehFatal(t.description));

// Respostas do botão "Já enviei": NÃO conclui a tarefa (o botão é público). Pausa a escada das
// fatais com escada em curso por 2h e confirma no tópico de alerta. Falha de leitura nunca derruba
// o alerta: loga e segue.
const topicoResposta = process.env.NTFY_TOPICO_RESPOSTA;
if (topicoRespostaValido(topicoResposta) && process.env.NTFY_URL) {
  try {
    const respostas = await lerRespostas(fetch as never, process.env.NTFY_URL, topicoResposta, estado.respostaDesde, process.env.NTFY_TOKEN);
    const abertasPorChave = new Set(fatais.map((t) => chaveEstado({ id: t.id, deadline: t.deadline!, deadlineTime: t.deadlineTime, plannedFor: t.plannedFor, plannedTime: t.plannedTime })));
    const candidatas = chavesPausadas(respostas, estado.inicio).filter((c) => abertasPorChave.has(c));
    const { pausar, ignoradas } = separarPausas(candidatas, estado.pausas);
    for (const c of ignoradas) console.error(`IGNORADA: resposta "Já enviei" para ${c}: limite de ${MAX_PAUSAS} pausas já usado; escada segue normal`);
    if (pausar.length) {
      const ate = pausaAte(agora);
      const tx = textoConfirmacaoPausa(ate, pausar.length);
      if (simular) console.log(`[simular] "Já enviei" pausaria o ntfy de ${pausar.length} escada(s) até ${ate.toISOString()}: ${tx.mensagem}`);
      else {
        // Só registra a pausa se a confirmação chegou ao tópico; senão a resposta é relida na próxima rodada.
        await push(tx.titulo, tx.mensagem, true);
        for (const c of pausar) { estado.pausadoAte[c] = ate.toISOString(); estado.pausas[c] = (estado.pausas[c] ?? 0) + 1; }
        console.log(`"Já enviei": ntfy de ${pausar.length} escada(s) pausado até ${ate.toISOString()}; menos o degrau ultima; tarefas seguem abertas`);
      }
    }
    // Chegou aqui sem exceção: as respostas foram tratadas (pausadas ou ignoradas).
    if (respostas.length && !simular) estado.respostaDesde = Math.max(...respostas.map((r) => r.time));
  } catch (e) {
    console.error(`ERRO lendo o tópico de resposta ou confirmando a pausa: ${(e as Error).message}`);
  }
}

// Agrupa por degrau para mandar um alerta só, mesmo com vários prazos.
const porDegrau = new Map<Degrau, { hora: string; chaves: { chave: string; marcar: Degrau[] }[]; titulos: string[] }>();
for (const t of fatais) {
  const tf = { id: t.id, deadline: t.deadline!, deadlineTime: t.deadlineTime, plannedFor: t.plannedFor, plannedTime: t.plannedTime };
  const chave = chaveEstado(tf);
  const ult = estado.ultimo[chave];
  const { disparar, marcar } = degrauDevido(tf, agora, estado.degraus[chave] ?? [], ult ? new Date(ult).getTime() : undefined);
  if (!disparar) continue;
  const g = porDegrau.get(disparar) ?? { hora: tf.deadlineTime ?? "23:59", chaves: [], titulos: [] };
  g.chaves.push({ chave, marcar });
  g.titulos.push(t.title);
  porDegrau.set(disparar, g);
}

console.log(
  `${agora.toISOString()} fatais abertas: ${fatais.length}; degraus a disparar: ${[...porDegrau.keys()].join(", ") || "nenhum"}; ` +
    `topico do alerta: ${topicoAlertaEhPublicoPadrao() ? "padrao (leitura exige login)" : "NTFY_TOPICO_PRAZO"}`,
);

let erro = false;
for (const [degrau, g] of porDegrau) {
  const base = textoAlerta(degrau, g.hora, g.chaves.length);
  const tx = { ...base, mensagem: comTitulos(g.titulos, base.mensagem) };
  try {
    const comLigacao = ligaNoDegrau(degrau) && process.env.VIGIA_LIGAR === "1";
    if (simular) {
      console.log(`[simular] push ${pausaVale(degrau) && ntfyPulado(g.chaves.map((c) => c.chave), estado.pausadoAte, agora) ? "(ntfy PAUSADO) " : "ntfy 5 "}"${tx.titulo}: ${tx.mensagem}"${comLigacao ? " + LIGAÇÃO" : ""}`);
    } else {
      // Único canal: ntfy. Falhou = não conta como enviado; a próxima rodada (10 min) tenta de novo.
      // A pausa do botão "Já enviei" suprime o ntfy, menos no degrau "ultima" (sem segundo canal).
      const pulaNtfy = pausaVale(degrau) && ntfyPulado(g.chaves.map((c) => c.chave), estado.pausadoAte, agora);
      if (!pulaNtfy) await push(tx.titulo, tx.mensagem);
      if (comLigacao) ligar(tx.fala);
      for (const { chave, marcar } of g.chaves) {
        estado.degraus[chave] = [...new Set([...(estado.degraus[chave] ?? []), ...marcar])];
        estado.ultimo[chave] = agora.toISOString();
        estado.inicio[chave] ??= agora.toISOString();
      }
      console.log(`enviado: ${degrau} (${g.chaves.length} tarefa(s)) ntfy=${pulaNtfy ? "pausado" : "fulfilled"}`);
    }
  } catch (e) {
    erro = true; // não marca como enviado: tenta de novo na próxima rodada
    console.error(`ERRO no degrau ${degrau}: ${(e as Error).message}`);
  }
}

if (!simular) {
  mkdirSync(dirname(ESTADO), { recursive: true });
  writeFileSync(ESTADO, JSON.stringify(estado, null, 2));
}

// Fase 2 (PC desligado): sinal "estou vivo" para o verificador do VPS (lib/vigiaVivo.ts). Sai no fim da rodada, depois dos
// alertas, e só se a rodada chegou até aqui. Sem NTFY_TOPICO_VIVO fica desligado. Falha nunca derruba o vigia.
{
  const sinal = montarSinal(
    abertas.map((t) => ({ id: t.id, description: t.description, deadline: t.deadline!, deadlineTime: t.deadlineTime, plannedFor: t.plannedFor, plannedTime: t.plannedTime })),
    agora,
  );
  if (simular) console.log(`[simular] sinal vivo: ${JSON.stringify(sinal)}`);
  else {
    const rs = await enviarSinalVivo(sinal);
    if (!rs.enviado) console.error(`AVISO sinal vivo nao enviado: ${rs.motivo}`);
  }
}
await prisma.$disconnect();
process.exit(erro ? 1 : 0);
