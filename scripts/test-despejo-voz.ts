import { ok, report } from "./test-helpers.ts";
import { mkdtempSync, writeFileSync, existsSync, utimesSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

const { resolverPastas, garantirPastas, listarAudiosPendentes, arquivarTranscricoesAntigas, caminhoSemColisao } =
  await import("../lib/despejoVoz.ts");
const { transcreverAudio } = await import("../lib/transcricao.ts");

const base = mkdtempSync(path.join(tmpdir(), "tarefas-test-despejo-voz-"));

// --- resolverPastas / garantirPastas ---

const pastas = resolverPastas(base);
ok(pastas.entrada === path.join(base, "entrada"), "resolverPastas monta o caminho de entrada certo");
ok(pastas.pendentes === path.join(base, "pendentes"), "resolverPastas monta o caminho de pendentes certo");
ok(pastas.processadosAudio === path.join(base, "processados-audio"), "resolverPastas monta processados-audio certo");
ok(pastas.processadosTexto === path.join(base, "processados-texto"), "resolverPastas monta processados-texto certo");
ok(pastas.falhou === path.join(base, "falhou"), "resolverPastas monta falhou certo");

garantirPastas(pastas);
ok(
  existsSync(pastas.entrada) &&
    existsSync(pastas.pendentes) &&
    existsSync(pastas.processadosAudio) &&
    existsSync(pastas.processadosTexto) &&
    existsSync(pastas.falhou),
  "garantirPastas cria as 5 pastas"
);

// --- listarAudiosPendentes ---

ok(listarAudiosPendentes(path.join(base, "nao-existe")).length === 0, "pasta inexistente devolve lista vazia");

writeFileSync(path.join(pastas.entrada, "memo1.m4a"), "");
writeFileSync(path.join(pastas.entrada, "memo2.mp3"), "");
writeFileSync(path.join(pastas.entrada, "nota.txt"), "não é áudio");
writeFileSync(path.join(pastas.entrada, "foto.jpg"), "");

const audios = listarAudiosPendentes(pastas.entrada);
ok(audios.length === 2, "listarAudiosPendentes só pega extensões de áudio conhecidas");
ok(
  audios.some((a) => a.endsWith("memo1.m4a")) && audios.some((a) => a.endsWith("memo2.mp3")),
  "listarAudiosPendentes identifica os dois arquivos de áudio certos"
);

// --- arquivarTranscricoesAntigas ---

const agora = Date.now();
const antigoPath = path.join(pastas.pendentes, "antigo.txt");
const novoPath = path.join(pastas.pendentes, "novo.txt");
const outroPath = path.join(pastas.pendentes, "outro.jpg");
writeFileSync(antigoPath, "transcrição antiga");
writeFileSync(novoPath, "transcrição nova");
writeFileSync(outroPath, "não é transcrição");

const duasHorasMs = 2 * 60 * 60 * 1000;
const dataAntiga = new Date(agora - duasHorasMs - 1000);
utimesSync(antigoPath, dataAntiga, dataAntiga);

const arquivadas = arquivarTranscricoesAntigas(pastas.pendentes, pastas.processadosTexto, agora, duasHorasMs);
ok(
  arquivadas.length === 1 && arquivadas[0] === "antigo.txt",
  "arquivarTranscricoesAntigas só move o arquivo velho o bastante"
);
ok(
  !existsSync(antigoPath) && existsSync(path.join(pastas.processadosTexto, "antigo.txt")),
  "arquivo antigo foi movido de verdade"
);
ok(existsSync(novoPath), "arquivo novo continua em pendentes");
ok(existsSync(outroPath), "arquivo que não é .txt nunca é tocado");

// arquivarTranscricoesAntigas doesn't overwrite a file that already exists in
// processados-texto/ (fix review finding: age-based archiving was the
// only one of the 4 rename points that didn't use caminhoSemColisao; two
// recordings with the same base name, e.g. a phone recorder's "Gravação.txt",
// would silently destroy the transcript archived before).
const colideJaArquivado = path.join(pastas.processadosTexto, "colide.txt");
writeFileSync(colideJaArquivado, "transcrição já arquivada antes");
const colidePendente = path.join(pastas.pendentes, "colide.txt");
writeFileSync(colidePendente, "transcrição nova com mesmo nome");
utimesSync(colidePendente, dataAntiga, dataAntiga);

const arquivadasColisao = arquivarTranscricoesAntigas(pastas.pendentes, pastas.processadosTexto, agora, duasHorasMs);
ok(
  arquivadasColisao.length === 1 &&
    arquivadasColisao[0] === "colide-2.txt" &&
    existsSync(colideJaArquivado) &&
    existsSync(path.join(pastas.processadosTexto, "colide-2.txt")) &&
    !existsSync(colidePendente),
  "arquivarTranscricoesAntigas evita colisão de nome (arquiva como colide-2.txt, sem sobrescrever o já arquivado)"
);

// --- transcreverAudio ---

const executorOk = () => "  texto transcrito com sucesso  ";
const textoTranscrito = await transcreverAudio("/caminho/fake.m4a", executorOk);
ok(textoTranscrito === "texto transcrito com sucesso", "transcreverAudio devolve o texto do executor, sem espaço nas pontas");

const executorVazio = () => "   ";
let lancouVazio = false;
try {
  await transcreverAudio("/caminho/fake.m4a", executorVazio);
} catch {
  lancouVazio = true;
}
ok(lancouVazio, "transcreverAudio lança quando o executor devolve texto vazio (áudio sem fala reconhecível)");

const executorFalha = () => {
  throw new Error("processo python falhou");
};
let propagouErro = false;
try {
  await transcreverAudio("/caminho/fake.m4a", executorFalha);
} catch {
  propagouErro = true;
}
ok(propagouErro, "erro do executor propaga, não é engolido");

// --- caminhoSemColisao ---

const semColisaoPath = path.join(pastas.pendentes, "unico.txt");
ok(caminhoSemColisao(semColisaoPath) === semColisaoPath, "caminhoSemColisao devolve o mesmo caminho se ele não existe ainda");

writeFileSync(semColisaoPath, "já existe");
const comColisao = caminhoSemColisao(semColisaoPath);
ok(comColisao === path.join(pastas.pendentes, "unico-2.txt"), "caminhoSemColisao sufixa com -2 na primeira colisão");

writeFileSync(comColisao, "também já existe");
const comColisaoDupla = caminhoSemColisao(semColisaoPath);
ok(comColisaoDupla === path.join(pastas.pendentes, "unico-3.txt"), "caminhoSemColisao avança pro próximo número livre em colisões sucessivas");

report();
