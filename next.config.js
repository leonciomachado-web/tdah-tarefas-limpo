/** @type {import('next').NextConfig} */
const nextConfig = {
  // Sem isso, stack trace de erro no browser em produção vem só com nomes de
  // chunk minificados (ilegível). App single-user local, sem preocupação de
  // expor código-fonte a terceiros — o custo (source maps publicados junto
  // do build) não compensa esconder nada aqui.
  productionBrowserSourceMaps: true,
};
// F6 do projeto Rust: TAREFAS_EXPORT=1 gera a interface como site estatico.
// `pageExtensions` sem "ts" deixa de fora as rotas de API (route.ts).
const estatico = {
  ...nextConfig,
  output: "export",
  distDir: ".next-estatico",
  pageExtensions: ["tsx", "jsx"], // dois itens: com um so o build quebra
};

export default process.env.TAREFAS_EXPORT === "1" ? estatico : nextConfig;
