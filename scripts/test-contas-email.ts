import { ok, report } from "./test-helpers.ts";
import { emailsDasContas } from "../lib/contasEmail.ts";

const padrao = emailsDasContas({});
ok(Object.keys(padrao).join() === "pessoal,trabalho", "sem variável, as duas contas têm endereço");
const troca = emailsDasContas({ TAREFAS_EMAIL_TRABALHO: "ana@exemplo.org", TAREFAS_EMAIL_PESSOAL: "  " });
ok(troca.trabalho === "ana@exemplo.org", "a variável vence o padrão");
ok(troca.pessoal === padrao.pessoal, "variável em branco não conta");

report();
