import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { achatarSegmentos } from "./achatar-segmentos.mjs";

const pasta = mkdtempSync(join(tmpdir(), "segmentos-"));
const grava = (p, c) => {
  mkdirSync(join(pasta, p, ".."), { recursive: true });
  writeFileSync(join(pasta, p), c);
};
try {
  grava("sessoes/__next.sessoes/__PAGE__.txt", "a");
  grava("objetivos/_/__next.objetivos/$d$raizId/__PAGE__.txt", "b");
  grava("sessoes/__next._tree.txt", "c");
  grava("_next/static/chunks/x.js", "d");

  assert.equal(achatarSegmentos(pasta), 2);
  const le = (p) => readFileSync(join(pasta, p), "utf8");
  assert.equal(le("sessoes/__next.sessoes.__PAGE__.txt"), "a");
  assert.equal(le("objetivos/_/__next.objetivos.$d$raizId.__PAGE__.txt"), "b");
  assert.equal(le("sessoes/__next._tree.txt"), "c");
  assert.equal(le("_next/static/chunks/x.js"), "d");
  assert.ok(!existsSync(join(pasta, "sessoes/__next.sessoes")));
  assert.equal(achatarSegmentos(pasta), 0, "segunda passada nao muda nada");
  console.log("ok - achatar segmentos do export");
} finally {
  rmSync(pasta, { recursive: true, force: true });
}
