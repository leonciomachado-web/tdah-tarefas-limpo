import { ok, report } from "./test-helpers.ts";
import { ESTADOS_SESSAO, isValidEstadoSessao } from "../lib/validation.ts";

ok(ESTADOS_SESSAO.length === 4, "exatamente 4 estados de sessao (design 3.3)");
ok(isValidEstadoSessao("aberta"), "aberta existe");
ok(isValidEstadoSessao("aberta_parada"), "aberta_parada existe");
ok(isValidEstadoSessao("encerrada"), "encerrada existe");
ok(isValidEstadoSessao("indeterminada"), "indeterminada existe (o 'nao sei' explicito)");
ok(!isValidEstadoSessao("fechada"), "REJEITA 'fechada': o vocabulario e 'encerrada'");
report();
