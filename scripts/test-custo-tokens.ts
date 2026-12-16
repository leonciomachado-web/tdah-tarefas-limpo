import { ok, report } from "./test-helpers.ts";
import { custoUsd, somaTokens, MULT_CACHE, DATA_TABELA_PRECOS } from "../lib/custoTokens.ts";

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

// Cache hit: 0,1x by default; 0,05x on Opus 5.5 and 0,025x on Fable 5.1 (official pricing page).
const soLeitura = { input: 0, output: 0, cacheRead: 1_000_000, cacheWrite5m: 0, cacheWrite1h: 0 };
ok(aprox(custoUsd(soLeitura, "claude-sonnet-5-5")!.usd, 0.2), "Sonnet 5.5: cache hit padrao 0,1x = US$ 0,20 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-fable-5")!.usd, 1), "Fable 5: cache hit padrao 0,1x = US$ 1,00 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-opus-5-5")!.usd, 0.2), "Opus 5.5: cache hit 0,05x = US$ 0,20 por MTok");
ok(aprox(custoUsd(soLeitura, "claude-fable-5-1")!.usd, 0.25), "Fable 5.1: cache hit 0,025x = US$ 0,25 por MTok");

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

ok(DATA_TABELA_PRECOS === "2026-09-29", "a data de corte da tabela e explicita e exibivel na UI");

// Finding 1 from the Task 11 gate (2026-09-08): a snapshot-date suffix (8
// digits) is stripped before lookup, a real version suffix is not.
ok(custoUsd(uso, "claude-haiku-4-5-20251001")!.usd === custoUsd(uso, "claude-haiku-4-5")!.usd,
   "modelo com sufixo de data de snapshot usa o mesmo preco do modelo base");
ok(custoUsd(uso, "claude-fable-5-1") !== null,
   "claude-fable-5-1 (modelo real, nao snapshot datado) tem entrada propria na tabela");
ok(custoUsd(uso, "claude-fable-5-999999999") === null,
   "sufixo que nao tem exatamente 8 digitos nao e tratado como data, continua nao tabelado");

report();
