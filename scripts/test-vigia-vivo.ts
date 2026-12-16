import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { ok, report } from "./test-helpers.ts";
import {
  decidirAvisoPcDesligado,
  enviarSinalVivo,
  montarSinal,
  topicoVivo,
  type SinalVivo,
} from "../lib/vigiaVivo.ts";

const agora = new Date("2026-11-30T20:00:00.000Z");
const tarefa = (id: string, deadline: string, hora: string | null, desc: string | null) => ({
  id, description: desc, deadline, deadlineTime: hora, plannedFor: null, plannedTime: null,
});

console.log("montarSinal");
const s1 = montarSinal(
  [tarefa("a", "2026-12-01", "23:59", "x #fatal"), tarefa("b", "2026-12-05", "10:00", "#fatal"), tarefa("c", "2026-11-30", "10:00", "sem marca"), tarefa("d", "2026-11-20", "10:00", "#fatal")],
  agora,
);
ok(s1.fatais === 3, `conta fatais abertas (${s1.fatais})`);
ok(s1.proximoFatal === new Date("2026-12-01T23:59:00").toISOString(), "proximoFatal = o mais cedo ainda por vir (ignora passado e sem marca)");
const s2 = montarSinal([tarefa("c", "2026-12-01", null, "sem marca")], agora);
ok(s2.proximoFatal === null && s2.fatais === 0, "sem fatal: proximoFatal nulo");
ok(s2.v === 1 && s2.ts === agora.toISOString(), "versão e ts");

console.log("decidirAvisoPcDesligado");
const sinal = (minAtras: number, prazoEmH: number | null): SinalVivo => ({
  v: 1,
  ts: new Date(agora.getTime() - minAtras * 60_000).toISOString(),
  proximoFatal: prazoEmH === null ? null : new Date(agora.getTime() + prazoEmH * 3600_000).toISOString(),
  fatais: prazoEmH === null ? 0 : 1,
});
const vazio = { sinalTs: null, avisoEm: null };
ok(!decidirAvisoPcDesligado(null, agora, vazio).alertar, "sem sinal nenhum: não avisa");
ok(!decidirAvisoPcDesligado(sinal(10, 5), agora, vazio).alertar, "sinal de 10 min: não avisa");
ok(!decidirAvisoPcDesligado(sinal(59, 5), agora, vazio).alertar, "sinal de 59 min: não avisa");
ok(decidirAvisoPcDesligado(sinal(61, 5), agora, vazio).alertar, "sinal de 61 min com prazo em 5 h: avisa");
ok(!decidirAvisoPcDesligado(sinal(300, null), agora, vazio).alertar, "sinal parado mas sem prazo fatal: não avisa");
ok(!decidirAvisoPcDesligado(sinal(300, -1), agora, vazio).alertar, "prazo do último sinal já passou: não avisa");
ok(!decidirAvisoPcDesligado(sinal(300, 30), agora, vazio).alertar, "prazo daqui a 30 h (além de 24 h): não avisa");
ok(decidirAvisoPcDesligado(sinal(300, 23), agora, vazio).alertar, "prazo daqui a 23 h: avisa");
const ult = sinal(120, 5);
ok(!decidirAvisoPcDesligado(ult, agora, { sinalTs: ult.ts, avisoEm: new Date(agora.getTime() - 20 * 60_000).toISOString() }).alertar, "avisou há 20 min para o mesmo sinal: não repete");
ok(decidirAvisoPcDesligado(ult, agora, { sinalTs: ult.ts, avisoEm: new Date(agora.getTime() - 61 * 60_000).toISOString() }).alertar, "avisou há 61 min: repete");
ok(decidirAvisoPcDesligado(ult, agora, { sinalTs: "outro", avisoEm: new Date(agora.getTime() - 5 * 60_000).toISOString() }).alertar, "aviso de sinal antigo não segura o novo");
ok(!decidirAvisoPcDesligado({ ...ult, ts: "lixo" }, agora, vazio).alertar, "data inválida: não avisa");

console.log("topicoVivo e enviarSinalVivo");
ok(topicoVivo({}) === null, "sem variável: desligado");
ok(topicoVivo({ NTFY_TOPICO_VIVO: "tarefas-vivo-x9K2" }) === "tarefas-vivo-x9K2", "aceita nome válido");
ok(topicoVivo({ NTFY_TOPICO_VIVO: "a/b" }) === null && topicoVivo({ NTFY_TOPICO_VIVO: "x".repeat(65) }) === null, "rejeita barra e nome longo");
let chamadas = 0;
const falso = (async () => { chamadas++; return { ok: true, status: 200 } as Response; }) as unknown as typeof fetch;
const r0 = await enviarSinalVivo(s1, { NTFY_URL: "http://x" }, falso);
ok(!r0.enviado && chamadas === 0, "sem tópico não chama a rede");
let corpo: Record<string, unknown> = {};
let cab: Record<string, string> = {};
const espia = (async (_u: string, init: RequestInit) => {
  corpo = JSON.parse(String(init.body));
  cab = init.headers as Record<string, string>;
  return { ok: true, status: 200 } as Response;
}) as unknown as typeof fetch;
const r1 = await enviarSinalVivo(s1, { NTFY_URL: "http://x/", NTFY_TOPICO_VIVO: "tarefas-vivo-abc", NTFY_TOKEN: "tk" }, espia);
ok(r1.enviado && corpo.topic === "tarefas-vivo-abc" && corpo.priority === 1, "publica no tópico, prioridade mínima");
ok(JSON.parse(String(corpo.message)).fatais === 3 && cab.Authorization === "Bearer tk", "corpo é o sinal em JSON; usa token");
const quebra = (async () => { throw new Error("rede caiu"); }) as unknown as typeof fetch;
const r2 = await enviarSinalVivo(s1, { NTFY_URL: "http://x", NTFY_TOPICO_VIVO: "tarefas-vivo-abc" }, quebra);
ok(!r2.enviado && /rede caiu/.test(r2.motivo ?? ""), "falha de rede não lança");
const r3 = await enviarSinalVivo(s1, { NTFY_URL: "http://x", NTFY_TOPICO_VIVO: "tarefas-vivo-abc" }, (async () => ({ ok: false, status: 403 }) as Response) as unknown as typeof fetch);
ok(!r3.enviado && /403/.test(r3.motivo ?? ""), "403 vira motivo, sem lançar");

console.log("paridade com scripts/vps/verificar-vigia-vivo.py (mesma regra)");
let pythonOk = true;
try { execFileSync("python", ["-V"], { stdio: "pipe" }); } catch { pythonOk = false; }
if (!pythonOk) console.log("  (python ausente: paridade não executada)");
else {
  const dir = mkdtempSync(join(tmpdir(), "vigia-vivo-"));
  const rodar = (s: SinalVivo | null, estado: object): boolean => {
    const msgs = s ? [{ event: "open" }, { event: "message", message: JSON.stringify(s) }, { event: "message", message: "lixo" }] : [];
    const arq = join(dir, "m.json");
    writeFileSync(arq, JSON.stringify(msgs));
    const est = join(dir, "estado.json");
    writeFileSync(est, JSON.stringify(estado));
    const saida = execFileSync("python", ["-I", "scripts/vps/verificar-vigia-vivo.py", "--mensagens", arq, "--agora", agora.toISOString(), "--simular"], {
      env: { ...process.env, NTFY_TOPICO_VIVO: "tarefas-vivo-abc", VIGIA_VIVO_ESTADO: est },
      encoding: "utf8",
    });
    return /alertar=True/.test(saida);
  };
  const casos: Array<[string, SinalVivo | null, { sinalTs: string | null; avisoEm: string | null }]> = [
    ["sem sinal", null, vazio],
    ["recente", sinal(10, 5), vazio],
    ["parado, prazo 5 h", sinal(61, 5), vazio],
    ["parado, sem prazo", sinal(300, null), vazio],
    ["prazo passou", sinal(300, -1), vazio],
    ["prazo 30 h", sinal(300, 30), vazio],
    ["prazo 23 h", sinal(300, 23), vazio],
    ["aviso 20 min", ult, { sinalTs: ult.ts, avisoEm: new Date(agora.getTime() - 20 * 60_000).toISOString() }],
    ["aviso 61 min", ult, { sinalTs: ult.ts, avisoEm: new Date(agora.getTime() - 61 * 60_000).toISOString() }],
  ];
  for (const [nome, s, est] of casos) {
    ok(rodar(s, est) === decidirAvisoPcDesligado(s, agora, est).alertar, `python = ts: ${nome}`);
  }
  rmSync(dir, { recursive: true, force: true });
}

report();
