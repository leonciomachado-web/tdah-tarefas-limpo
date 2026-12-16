import { ok, report } from "./test-helpers.ts";
import { ANGULO_AUREO, contraste, corAurea, matizAureo, melhorTexto, menorSeparacaoDeMatiz } from "../lib/coresAureas.ts";
import { WORKSPACES_CONFIG } from "../lib/config.ts";

console.log("contraste WCAG (valores de referência)");
ok(Math.abs(contraste("#000000", "#ffffff") - 21) < 0.01, "preto sobre branco = 21:1");
ok(Math.abs(contraste("#ffffff", "#ffffff") - 1) < 0.001, "igual = 1:1");
ok(Math.abs(contraste("#777777", "#ffffff") - 4.48) < 0.02, "#777 sobre branco = 4,48:1");

console.log("matizes áureos");
ok(Math.abs(matizAureo(1, 0) - ANGULO_AUREO) < 1e-9, "índice 1 = 137,508°");
ok(matizAureo(0, 250) === 250, "índice 0 = matiz base");
ok(matizAureo(-1, 0) > 0 && matizAureo(-1, 0) < 360, "índice negativo continua entre 0 e 360");
const dez = Array.from({ length: 10 }, (_, i) => matizAureo(i));
ok(menorSeparacaoDeMatiz(dez) > 20, `10 itens: matizes separados em pelo menos 20° (veio ${menorSeparacaoDeMatiz(dez).toFixed(1)}°)`);
const seis = Array.from({ length: 6 }, (_, i) => matizAureo(i));
ok(menorSeparacaoDeMatiz(seis) > 30, `6 itens (workspaces): pelo menos 30° (veio ${menorSeparacaoDeMatiz(seis).toFixed(1)}°)`);
const vinte = Array.from({ length: 20 }, (_, i) => matizAureo(i));
ok(menorSeparacaoDeMatiz(vinte) > 8, `20 itens: pelo menos 8° (veio ${menorSeparacaoDeMatiz(vinte).toFixed(1)}°)`);
ok(corAurea(3).fundo === corAurea(3).fundo && corAurea(3).fundo !== corAurea(4).fundo, "estável: mesmo índice, mesma cor");

console.log("contraste do texto em 200 cores (todos os padrões de saturação e luminosidade)");
let pior = 99;
for (const op of [{}, { saturacao: 0.7, luminosidade: 0.4 }, { saturacao: 0.45, luminosidade: 0.55 }, { saturacao: 0.8, luminosidade: 0.5 }]) {
  for (let i = 0; i < 200; i++) pior = Math.min(pior, corAurea(i, op).contrasteTexto);
}
ok(pior >= 4.5, `pior contraste de texto >= 4,5:1 (veio ${pior.toFixed(2)})`);
ok(/^#[0-9a-f]{6}$/.test(corAurea(7).fundo), "fundo é hex de 6 dígitos");

console.log("comparação com as cores atuais dos workspaces (informativo)");
for (const w of WORKSPACES_CONFIG) {
  const t = melhorTexto(w.cor);
  console.log(`  ${w.id.padEnd(10)} ${w.cor} texto ${t} ${contraste(w.cor, t).toFixed(2)}:1`);
}

report();
