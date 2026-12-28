// No Windows, o export do Next 16 troca so "/" por "." no nome do segmento, e o caminho vem com "\":
// `__next.sessoes.__PAGE__.txt` sai como `__next.sessoes/__PAGE__.txt`, e o navegador recebe 404.
import { readdirSync, renameSync, rmdirSync } from "node:fs";
import { join } from "node:path";

/** Devolve quantos arquivos mudaram de nome. */
export function achatarSegmentos(pasta) {
  let movidos = 0;
  const achatar = (dir, destino, prefixo) => {
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const nome = `${prefixo}.${e.name}`;
      if (e.isDirectory()) achatar(join(dir, e.name), destino, nome);
      else {
        renameSync(join(dir, e.name), join(destino, nome));
        movidos++;
      }
    }
    rmdirSync(dir);
  };
  for (const e of readdirSync(pasta, { withFileTypes: true })) {
    if (!e.isDirectory()) continue;
    const caminho = join(pasta, e.name);
    if (e.name.startsWith("__next.")) achatar(caminho, pasta, e.name);
    else movidos += achatarSegmentos(caminho);
  }
  return movidos;
}
