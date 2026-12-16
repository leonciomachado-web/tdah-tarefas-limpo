import { ok, report } from "./test-helpers.ts";
import { montarDigest } from "../lib/digest.ts";

ok(
  montarDigest({ atrasadas: 0, hoje: 0, recorrenciasDevidasHoje: 0, sugestoesPendentes: 0 }) === null,
  "nada digno de nota => null (hidden entirely when all is well)"
);

const texto = montarDigest({ atrasadas: 2, hoje: 3, recorrenciasDevidasHoje: 1, sugestoesPendentes: 1 });
ok(texto !== null, "com conteúdo, devolve string");
ok(texto!.includes("Atrasadas: 2"), "inclui contagem de atrasadas");
ok(texto!.includes("Hoje: 3"), "inclui contagem de hoje");
ok(texto!.includes("Recorrentes hoje: 1"), "inclui contagem de recorrências devidas hoje");
ok(texto!.includes("Sugestões esperando: 1"), "inclui contagem de sugestões pendentes");

const soAtrasadas = montarDigest({ atrasadas: 1, hoje: 0, recorrenciasDevidasHoje: 0, sugestoesPendentes: 0 });
ok(soAtrasadas === "Atrasadas: 1.", "só o que existe aparece — sem zeros inúteis no texto");

const comEmail = montarDigest({
  atrasadas: 0,
  hoje: 0,
  recorrenciasDevidasHoje: 0,
  sugestoesPendentes: 0,
  emailDigestPendentes: 4,
});
ok(comEmail === "E-mails novos no digest: 4.", "conta de e-mails pendentes aparece sozinha quando é a única coisa");

const semEmail = montarDigest({
  atrasadas: 1,
  hoje: 0,
  recorrenciasDevidasHoje: 0,
  sugestoesPendentes: 0,
  emailDigestPendentes: 0,
});
ok(semEmail === "Atrasadas: 1.", "emailDigestPendentes:0 não aparece no texto (mesma regra dos outros zeros)");

report();
