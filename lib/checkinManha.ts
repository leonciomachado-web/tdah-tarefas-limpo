export type ModoCheckinManha = "normal" | "disfuncao";

// Accepts variation in accents/case (the ntfy phone app has no
// autocomplete or correction; text is typed by hand). Anything else
// returns null: no recognized answer, never guesses.
export function interpretarRespostaCheckinManha(texto: string): ModoCheckinManha | null {
  const normalizado = texto
    .trim()
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "");
  if (normalizado === "normal") return "normal";
  if (normalizado === "disfuncao") return "disfuncao";
  return null;
}
