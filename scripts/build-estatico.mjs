// Projeto Tarefas, F6: gera a interface estatica em .next-estatico/ so quando preciso.
// O servidor serve .next-estatico-bom/, copia do ultimo export que deu certo: um build com falha
// nao a toca. Saida 0 = export atual; diferente de 0 = a copia, se existir, e a anterior.
// O carimbo so e gravado depois de um build com sucesso; o `next build` apaga a pasta no inicio.
import { spawnSync } from "node:child_process";
import {
  cpSync, existsSync, readdirSync, readFileSync, renameSync, rmSync, statSync, unlinkSync, writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { achatarSegmentos } from "./achatar-segmentos.mjs";

const raiz = join(dirname(fileURLToPath(import.meta.url)), "..");
const carimbo = join(raiz, ".next-estatico", "export-ok");
const bom = join(raiz, ".next-estatico-bom");

// Copia ao lado e so entao troca: a pasta servida nunca fica pela metade.
function promover() {
  const [novo, antigo] = [`${bom}.novo`, `${bom}.antigo`];
  for (const p of [novo, antigo]) rmSync(p, { recursive: true, force: true });
  cpSync(join(raiz, ".next-estatico"), novo, { recursive: true });
  if (existsSync(bom)) renameSync(bom, antigo);
  renameSync(novo, bom);
  rmSync(antigo, { recursive: true, force: true });
}

function maisRecente(caminho) {
  if (!existsSync(caminho)) return 0;
  const info = statSync(caminho);
  if (!info.isDirectory()) return info.mtimeMs;
  // A data da pasta entra na conta: apagar ou renomear um arquivo so muda ela.
  return readdirSync(caminho).reduce((m, n) => Math.max(m, maisRecente(join(caminho, n))), info.mtimeMs);
}

const fontes = ["app", "lib", "public", "next.config.js", "package.json"];
const atual =
  existsSync(carimbo) &&
  fontes.every((f) => maisRecente(join(raiz, f)) <= statSync(carimbo).mtimeMs);
if (atual) {
  // Carimbo diferente = a troca falhou numa rodada anterior: tentar de novo.
  const copiado = join(bom, "export-ok");
  if (!existsSync(copiado) || readFileSync(copiado, "utf8") !== readFileSync(carimbo, "utf8")) promover();
  process.exit(0);
}

console.log("Compilando a interface estatica...");
if (existsSync(carimbo)) unlinkSync(carimbo);
// O Next reescreve estes dois com a pasta de saida: guardar e devolver.
const guardados = ["tsconfig.json", "next-env.d.ts"]
  .map((n) => join(raiz, n))
  .filter(existsSync)
  .map((p) => [p, readFileSync(p)]);
const nextBuild = (exportar) =>
  spawnSync(process.execPath, [join(raiz, "node_modules/next/dist/bin/next"), "build"], {
    cwd: raiz,
    stdio: "inherit",
    env: { ...process.env, TAREFAS_EXPORT: exportar },
  }).status ?? 1;

// O export tambem regrava `.next`, sem as rotas de API: refazer o build normal depois, mesmo
// que o export falhe. O BUILD_ID sai antes; se parar no meio, o iniciar.bat recompila.
const buildId = join(raiz, ".next", "BUILD_ID");
let status = 1;
let normal = 1;
try {
  status = nextBuild("1");
  if (existsSync(buildId)) unlinkSync(buildId);
  console.log("Refazendo o build normal...");
  normal = nextBuild("");
} finally {
  for (const [p, conteudo] of guardados) writeFileSync(p, conteudo);
}
const exportou = status === 0 && existsSync(join(raiz, ".next-estatico", "index.html"));
if (exportou) {
  achatarSegmentos(join(raiz, ".next-estatico"));
  writeFileSync(carimbo, String(Date.now()));
  promover();
}
if (normal !== 0 && existsSync(buildId)) unlinkSync(buildId);
process.exit(exportou && normal === 0 ? 0 : 1);
