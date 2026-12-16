// chrono-node 2.x no longer exports a `pt` object from the main entrypoint
// ("chrono-node"). The Portuguese locale lives in its own subpath
// (node_modules/chrono-node/dist/{cjs,esm}/locales/pt/index.js, declared
// in package.json > exports["./*"]), which exposes parseDate/parse directly
// (not nested under a `pt` namespace). That's why we import the already
// resolved submodule instead of `import * as chrono from "chrono-node"` + `chrono.pt`.
import * as chronoPt from "chrono-node/pt";

export interface QuickAddResult {
  title: string;
  workspace?: string;
  plannedFor?: string;
  deadline?: string;
  estimateMin?: number;
}

export function parseQuickAdd(texto: string, hoje: string): QuickAddResult {
  let resto = texto;
  const result: QuickAddResult = { title: texto };

  const workspaceMatch = resto.match(/#(\w+)/);
  if (workspaceMatch) {
    result.workspace = workspaceMatch[1];
    resto = resto.replace(workspaceMatch[0], "");
  }

  const estimativaMatch = resto.match(/~(\d+)(m|min|h)\b/);
  if (estimativaMatch) {
    const valor = Number(estimativaMatch[1]);
    result.estimateMin = estimativaMatch[2] === "h" ? valor * 60 : valor;
    resto = resto.replace(estimativaMatch[0], "");
  }

  const prazoMatch = resto.match(/!(\d{1,2})\/(\d{1,2})/);
  if (prazoMatch) {
    const [, dia, mes] = prazoMatch;
    const ano = Number(hoje.slice(0, 4));
    const candidato = `${ano}-${mes.padStart(2, "0")}-${dia.padStart(2, "0")}`;
    // Same problem as `@quando` (forwardDate): "!DD/MM" with no year always
    // assumed the current year. In December, "!05/01" resolved to a deadline
    // ~11 months in the PAST, not next January. If the candidate with the
    // current year has already fallen behind `hoje`, roll it to the next year.
    result.deadline = candidato < hoje ? `${ano + 1}-${mes.padStart(2, "0")}-${dia.padStart(2, "0")}` : candidato;
    resto = resto.replace(prazoMatch[0], "");
  }

  const quandoMatch = resto.match(/@(\S+)/);
  if (quandoMatch) {
    const parsed = chronoPt.parseDate(quandoMatch[1], new Date(`${hoje}T12:00:00`), { forwardDate: true });
    if (parsed) result.plannedFor = parsed.toISOString().slice(0, 10);
    resto = resto.replace(quandoMatch[0], "");
  }

  result.title = resto.replace(/\s+/g, " ").trim();
  return result;
}
