import { ok, report } from "./test-helpers.ts";
import {
  WORKSPACES,
  STATUSES,
  isValidWorkspace,
  isValidStatus,
  assertValidWorkspace,
  assertValidStatus,
} from "../lib/validation.ts";

ok(WORKSPACES.includes("pessoal"), "WORKSPACES inclui pessoal");
ok(WORKSPACES.includes("musica"), "WORKSPACES inclui musica");
ok(STATUSES.length === 4, "STATUSES tem 4 valores");

ok(isValidWorkspace("financas"), "financas é workspace válido");
ok(!isValidWorkspace("marketing"), "marketing NÃO é workspace válido");
ok(isValidStatus("doing"), "doing é status válido");
ok(!isValidStatus("blocked"), "blocked NÃO é status válido");

ok(assertValidWorkspace("comercial") === "comercial", "assertValidWorkspace devolve o valor quando válido");
ok(assertValidStatus("todo") === "todo", "assertValidStatus devolve o valor quando válido");

let threw = false;
try {
  assertValidWorkspace("invalido");
} catch {
  threw = true;
}
ok(threw, "assertValidWorkspace lança erro para valor inválido");

threw = false;
try {
  assertValidStatus("invalido");
} catch {
  threw = true;
}
ok(threw, "assertValidStatus lança erro para valor inválido");

report();
