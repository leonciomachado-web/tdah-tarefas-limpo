import { ok, report } from "./test-helpers.ts";
import { custoUsd, somaTokens, modeloDeCobranca, MULT_CACHE, DATA_TABELA_PRECOS } from "../lib/custoTokens.ts";

const aprox = (a: number, b: number) => Math.abs(a - b) < 1e-9;

// Multipliers. Plan correction 2: 1h is NOT 1.25x.
ok(MULT_CACHE.read === 0.1, "cache_read custa 0,1x o input");
ok(MULT_CACHE.write5m === 1.25, "cache write 5m custa 1,25x o input");
ok(MULT_CACHE.write1h === 2.0, "cache write 1h custa 2,0x o input (nao 1,25x)");

const uso = {
  input: 1_000_000, output: 0,
  cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 0,
};
ok(custoUsd(uso, "claude-sonnet-5")!.usd === 2, "Sonnet 5: 1 MTok de input = US$ 2,00 (preco padrao)");
ok(custoUsd({ ...uso, input: 0, output: 1_000_000 }, "claude-opus-5")!.usd === 25, "Opus 5: 1 MTok de output = US$ 25,00");

// Models in use since mid-September (checked on 2026-09-29 against the official pricing page).
ok(custoUsd(uso, "claude-sonnet-5-5")!.usd === 2, "Sonnet 5.5: 1 MTok de input = US$ 2,00");
ok(custoUsd({ ...uso, input: 0, output: 1_000_000 }, "claude-sonnet-5-5")!.usd === 10, "Sonnet 5.5: 1 MTok de output = US$ 10,00");
ok(custoUsd(uso, "claude-opus-5-5")!.usd === 4, "Opus 5.5: 1 MTok de input = US$ 4,00");
ok(custoUsd({ ...uso, input: 0, output: 1_000_000 }, "claude-opus-5-5")!.usd === 20, "Opus 5.5: 1 MTok de output = US$ 20,00");

// Cache hit: 0,1x by default; 0,05x on Opus/Sonnet 5.5 and 5.6, 0,025x on Fable 5.1/5.2 (official pricing page).
const soLeitura = { input: 0, output: 0, cacheRead: 1_000_000, cacheWrite5m: 0, cacheWrite1h: 0 };
ok(aprox(custoUsd(soLeitura, "claude-sonnet-5-5")!.usd, 0.1), "Sonnet 5.5: cache hit 0,05x = US$ 0,10 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-fable-5")!.usd, 1), "Fable 5: cache hit padrao 0,1x = US$ 1,00 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-opus-5-5")!.usd, 0.2), "Opus 5.5: cache hit 0,05x = US$ 0,20 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-fable-5-1")!.usd, 0.25), "Fable 5.1: cache hit 0,025x = US$ 0,25 por MTok");

// Current models (checked on 2026-12-22 against the official pricing page).
const soSaida = { ...uso, input: 0, output: 1_000_000 };
for (const [modelo, entrada, saida, leitura] of [
  ["claude-opus-5-6", 4, 20, 0.2],
  ["claude-sonnet-5-6", 2, 10, 0.1],
  ["claude-fable-5-2", 8, 40, 0.2],
] as const) {
  ok(custoUsd(uso, modelo)?.usd === entrada, `${modelo}: 1 MTok de input = US$ ${entrada}`);
  ok(custoUsd(soSaida, modelo)?.usd === saida, `${modelo}: 1 MTok de output = US$ ${saida}`);
  ok(aprox(custoUsd(soLeitura, modelo)?.usd ?? NaN, leitura), `${modelo}: 1 MTok de cache lido = US$ ${leitura}`);
}

// Haiku 5.5: two price tiers by prompt length (checked on 2026-12-23 against the official pricing page).
for (const [modelo, entrada, saida, leitura, w5m, w1h] of [
  ["claude-haiku-5-5", 0.1, 0.5, 0.01, 0.125, 0.2],
  ["claude-haiku-5-5 (>100k)", 0.5, 2.5, 0.05, 0.625, 1],
] as const) {
  const caso = { input: 1_000_000, output: 1_000_000, cacheRead: 1_000_000, cacheWrite5m: 1_000_000, cacheWrite1h: 1_000_000 };
  ok(aprox(custoUsd(caso, modelo)?.usd ?? NaN, entrada + saida + leitura + w5m + w1h), `${modelo}: os 5 precos da faixa`);
}
ok(modeloDeCobranca("claude-haiku-5-5", 100_000) === "claude-haiku-5-5", "100.000 tokens de prompt ainda e a faixa baixa");
ok(modeloDeCobranca("claude-haiku-5-5", 100_001) === "claude-haiku-5-5 (>100k)", "100.001 tokens de prompt cai na faixa alta");
ok(modeloDeCobranca("claude-haiku-5-5-20261001", 100_001) === "claude-haiku-5-5 (>100k)", "id com data de snapshot tambem cai na faixa alta");
ok(modeloDeCobranca("claude-haiku-5-5-20261001", 10) === "claude-haiku-5-5-20261001", "faixa baixa nao muda o nome do modelo");
ok(modeloDeCobranca("claude-opus-5-6", 900_000) === "claude-opus-5-6", "modelo de preco unico nao muda com prompt grande");

// The dollar difference correction 2 buys.
const so1h = { input: 0, output: 0, cacheRead: 0, cacheWrite5m: 0, cacheWrite1h: 1_000_000 };
const so5m = { input: 0, output: 0, cacheRead: 0, cacheWrite5m: 1_000_000, cacheWrite1h: 0 };
ok(custoUsd(so1h, "claude-sonnet-5")!.usd === 4, "1 MTok de cache 1h no Sonnet 5 = US$ 4,00");
ok(custoUsd(so5m, "claude-sonnet-5")!.usd === 2.5, "1 MTok de cache 5m no Sonnet 5 = US$ 2,50");

// Unknown model is NOT guessed at.
const desconhecido = custoUsd(uso, "claude-modelo-que-nao-existe-9");
ok(desconhecido === null, "modelo fora da tabela devolve null, nunca um preco chutado");

// Tokens keep summing even without a price.
ok(somaTokens({ input: 1, output: 2, cacheRead: 4, cacheWrite5m: 8, cacheWrite1h: 16 }) === 31,
   "somaTokens soma os 5 componentes");

ok(DATA_TABELA_PRECOS === "2026-12-23", "a data de corte da tabela e explicita e exibivel na UI");

// Finding 1 from the Task 11 gate (2026-09-08): a snapshot-date suffix (8
// digits) is stripped before lookup, a real version suffix is not.
ok(custoUsd(uso, "claude-haiku-4-5-20251001")!.usd === custoUsd(uso, "claude-haiku-4-5")!.usd,
   "modelo com sufixo de data de snapshot usa o mesmo preco do modelo base");
ok(custoUsd(uso, "claude-fable-5-1") !== null,
   "claude-fable-5-1 (modelo real, nao snapshot datado) tem entrada propria na tabela");
ok(custoUsd(uso, "claude-fable-5-999999999") === null,
   "sufixo que nao tem exatamente 8 digitos nao e tratado como data, continua nao tabelado");

report();
