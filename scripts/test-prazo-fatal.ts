import { ok, report } from "./test-helpers.ts";
import { degrauDevido, ehFatal, horariosDegraus, textoAlerta, type TarefaFatal } from "../lib/prazoFatal.ts";

const t: TarefaFatal = { id: "x", deadline: "2026-11-24", deadlineTime: "23:59", plannedFor: null, plannedTime: null };
const em = (hhmm: string, dia = "2026-11-24") => new Date(`${dia}T${hhmm}:00`);
const hm = (d: Date) => `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;

console.log("marca #fatal");
ok(ehFatal("Recurso. #fatal"), "detecta #fatal");
ok(ehFatal("#FATAL no início"), "ignora maiúsculas");
ok(!ehFatal("fatalidade"), "não confunde palavra sem #");
ok(!ehFatal(null), "descrição nula não é fatal");

console.log("horários para prazo 23:59 (regra 17h/21h)");
const h = horariosDegraus(t);
ok(hm(h.comecar) === "16:59", `comecar 16:59 (veio ${hm(h.comecar)})`);
ok(hm(h.confirmar) === "20:59", `confirmar 20:59 (veio ${hm(h.confirmar)})`);
ok(hm(h.ultima) === "22:29", `ultima 22:29 (veio ${hm(h.ultima)})`);
ok(hm(horariosDegraus({ ...t, deadlineTime: null }).comecar) === "16:59", "deadlineTime nulo vale 23:59");

console.log("hora planejada não desloca o aviso das 17h (regra do usuário)");
ok(hm(horariosDegraus({ ...t, plannedFor: "2026-11-24", plannedTime: "08:30" }).comecar) === "16:59", "planejado 08:30 mantém 16:59");

console.log("degrau devido");
ok(degrauDevido(t, em("10:00"), []).disparar === null, "10h: nada");
ok(degrauDevido(t, em("17:05"), []).disparar === "comecar", "17h05: comecar");
ok(degrauDevido(t, em("17:20"), ["comecar"]).disparar === null, "não repete o comecar");
ok(degrauDevido(t, em("21:00"), ["comecar"]).disparar === "confirmar", "21h: confirmar");
const voltou = degrauDevido(t, em("22:40"), []);
ok(voltou.disparar === "ultima" && voltou.marcar.length === 3, "PC volta 22h40: só 'ultima', marca os 3");
ok(degrauDevido(t, em("23:59"), []).disparar === null, "no prazo: nada (tarde demais)");
ok(degrauDevido(t, em("09:00", "2026-11-25"), []).disparar === null, "dia seguinte: nada");

console.log("reenvio depois de confirmar/ultima (a cada ~10 min, até concluir ou chegar o prazo)");
const ms = (d: Date) => d.getTime();
ok(degrauDevido(t, em("21:10"), ["comecar", "confirmar"], ms(em("21:00"))).disparar === "confirmar", "21h10: reenvia confirmar");
ok(degrauDevido(t, em("21:05"), ["comecar", "confirmar"], ms(em("21:00"))).disparar === null, "21h05: ainda cedo, sem reenvio");
ok(degrauDevido(t, em("17:10"), ["comecar"], ms(em("17:00"))).disparar === null, "comecar não reenvia");
ok(degrauDevido(t, em("22:40"), ["comecar", "confirmar", "ultima"], ms(em("22:30"))).disparar === "ultima", "22h40: reenvia ultima");
ok(degrauDevido(t, em("23:59"), ["comecar", "confirmar", "ultima"], ms(em("23:50"))).disparar === null, "no prazo: nada, mesmo com reenvio");
ok(degrauDevido(t, em("21:30"), ["comecar", "confirmar"]).disparar === null, "sem registro do último envio: não reenvia");

console.log("texto sem dado de cliente");
const tx = textoAlerta("confirmar", "23:59", 1);
ok(tx.titulo === "PRAZO FATAL hoje 23:59" && tx.fala.includes("23 e 59"), "título e fala");
ok(textoAlerta("comecar", "23:59", 2).titulo.includes("(2 prazos)"), "plural");

report();
