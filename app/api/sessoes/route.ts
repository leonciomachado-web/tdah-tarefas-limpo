import { NextResponse } from "next/server";
import { listarSessoes, janelasDeConsumo, type JanelaConsumo } from "@/lib/sessoes";
import type { UsoTokens } from "@/lib/custoTokens";

// Sem parametro de request (nem cookies()/headers()/searchParams), o Next
// trataria este GET como estatico e executaria o handler so uma vez, no
// `next build` -- servindo pra sempre a mesma foto de sessoes/tokens do
// momento do build. Achado da revisao da Task 8, confirmado contra os docs
// do Next 14.2 e o proprio output do build (aparecia como rota estatica "O").
// Esta rota existe especificamente pra um painel com poll de 20s: precisa
// rodar a cada requisicao, nunca cache de rota inteira.
export const dynamic = "force-dynamic";

// Map -> objeto plano: `JanelaConsumo.porModelo` e um `Map<string, UsoTokens>`
// (lib/sessoes.ts), util pro resto do codigo Node, mas `JSON.stringify`
// (o que `NextResponse.json` chama por baixo) serializa qualquer `Map` como
// "{}" (sem `toJSON`), perdendo o dado inteiro em silencio. Isto e pura
// forma de transporte HTTP (nao logica de negocio: nenhuma regra do
// dominio mora aqui), entao cabe nesta rota fina -- e exatamente "moldar a
// resposta HTTP" que o brief permite.
function serializarJanela(janela: JanelaConsumo) {
  return { ...janela, porModelo: Object.fromEntries(janela.porModelo) as Record<string, UsoTokens> };
}

// Rota fina (padrao de app/api/worklog/route.ts): toda regra de correlacao,
// liveness e janela de consumo mora em lib/sessoes.ts, aqui so chama as
// duas funcoes e molda a resposta. Diretorio de transcript ausente/
// inacessivel nunca chega a lancar (lib/transcripts.ts e best-effort em
// toda borda de I/O, ver descobrirArquivos/listarSessoesRecentes), entao
// esta rota nunca precisa de try/catch pra cumprir "nunca 500 em entrada
// degradada" -- a garantia ja vem de baixo.
//
// `?resumo=contagem` (27/11/2026): a agenda (app/page.tsx) só usa o selo "sessões abertas e paradas".
// Para ela, devolve só `{ contagemAbertaParada }` (poucos bytes) em vez dos ~1 MB da lista completa
// e pula janelasDeConsumo. O custo de listarSessoes continua o mesmo; o ganho é o corpo e o JSON.
// Sem o parâmetro, a resposta é a de sempre (a página /sessoes não muda).
export async function GET(request: Request) {
  const agora = new Date();
  const resumo = new URL(request.url).searchParams.get("resumo");
  if (resumo === "contagem") {
    const { sessoes } = await listarSessoes({ agora });
    return NextResponse.json({ contagemAbertaParada: sessoes.filter((s) => s.origemApp && s.estado === "aberta_parada").length });
  }
  const [resultado, janelas] = await Promise.all([listarSessoes({ agora }), janelasDeConsumo(agora)]);

  return NextResponse.json({
    sessoes: resultado.sessoes,
    diagnostico: resultado.diagnostico,
    janelas: {
      ...janelas,
      cincoHoras: serializarJanela(janelas.cincoHoras),
      seteDias: serializarJanela(janelas.seteDias),
    },
  });
}
