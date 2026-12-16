// Sanitização de texto que entra por fora do app: MCP (create_task, update_task, propose_*), Stop hook
// (log_work) e qualquer sessão Claude. O texto pode vir de e-mail ou de resposta do modelo, então é tratado
// como não confiável. A saída segura é feita na ENTRADA (aqui) e na renderização (React escapa por padrão;
// só app/layout.tsx usa dangerouslySetInnerHTML, com script próprio). Nada aqui chama shell.
// Referência: bug anterior do sourcePath indo parar no explorer.exe (auditoria de 12/08/2026).

// Controles C0 (exceto \t e \n), DEL e C1; U+2028/2029; zero-width (200B-200F); marcas bidi (202A-202E, 2066-2069);
// BOM/ZWNBSP (FEFF); caractere de substituição de interlinear (FFF9-FFFB).
const CONTROLES = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u2028\u2029\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff\ufff9-\ufffb]/g;

// Uma linha: título, nome, trecho de notificação. Controles e quebras viram espaço; espaços repetidos colapsam.
export function limparLinha(s: string): string {
  return s.normalize("NFC").replace(/[\r\n\t]/g, " ").replace(CONTROLES, " ").replace(/ {2,}/g, " ").trim();
}

// Várias linhas: descrição, resumo, justificativa. Mantém \n e \t; CRLF vira \n; o resto dos controles some.
export function limparTexto(s: string): string {
  return s.normalize("NFC").replace(/\r\n?/g, "\n").replace(CONTROLES, "").trim();
}

export const LIMITE_CAMINHO = 500;

// Caminho gravado em Task.sourcePath. O app depois resolve esse caminho, confere que está dentro de E:\work e
// abre uma sessão ali (app/api/abrir-claude, abrir-pasta). Aqui só barramos o que nunca é caminho válido do
// Windows ou serve para injeção: controles, NUL, aspas, < > | * ? e crase/cifrão/ponto e vírgula/chaves.
// "&", "%" e "^" ficam de fora de propósito (nomes de pasta reais); a rota já tira esses de títulos de janela.
// Contenção em E:\work continua sendo da rota, que roda no momento de abrir.
const CAMINHO_PROIBIDO = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff"<>|*?`$;{}]/;

export function validarSourcePath(p: string): string {
  // Confere o texto cru: uma quebra de linha no fim não pode sumir no trim e passar.
  if (CAMINHO_PROIBIDO.test(p)) {
    throw new Error("sourcePath tem caractere inválido (controle, aspas, < > | * ? ` $ ; { } ou marca invisível)");
  }
  const t = p.trim();
  if (t.length > LIMITE_CAMINHO) throw new Error(`sourcePath longo demais (máximo ${LIMITE_CAMINHO} caracteres)`);
  // Só um ":" é válido, logo depois da letra do drive (E:\...). Evita fluxo alternativo NTFS (arquivo.txt:stream)
  // e esquemas (file:, http:).
  const semDrive = /^[A-Za-z]:[\\/]/.test(t) ? t.slice(2) : t;
  if (semDrive.includes(":")) throw new Error("sourcePath tem ':' fora da letra do drive");
  // UNC e prefixos de dispositivo do Windows (\\server\share, \\?\, \\.\) nunca são pasta de trabalho.
  if (/^[\\/]{2}/.test(t)) throw new Error("sourcePath não pode ser caminho UNC nem de dispositivo");
  // Não normaliza aqui (testes e dados existentes usam outras formas); quem abre o caminho normaliza (CONTEXT.md: "/" quebra o explorer.exe).
  return t;
}
