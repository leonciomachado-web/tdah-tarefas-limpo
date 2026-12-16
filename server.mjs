// Servidor customizado (em vez de `next dev`/`next start` direto) — o único
// motivo é controlar bind + acesso de rede local aqui, num só lugar:
//
// - Por padrão escuta só 127.0.0.1 (nada na LAN alcança o servidor).
// - TAREFAS_LISTEN_LAN=1 liga o bind em todas as interfaces (0.0.0.0), pra
//   voltar a permitir a assinatura do feed.ics no celular pela rede local.
// - MESMO com TAREFAS_LISTEN_LAN=1, só /api/feed.ics aceita pedido de fora
//   da própria máquina — checado pelo endereço real do socket TCP, não por
//   Host header (que qualquer atacante já dentro da LAN forjaria trivialmente
//   com curl). Isso fecha app/api/abrir-claude, app/api/abrir-pasta e o CRUD
//   de tarefas pra quem só está na mesma rede Wi-Fi, sem exigir login algum
//   (o app continua sem sistema de auth — single-user local, por design).
import { createServer } from "node:http";
import next from "next";
import { origemPermitida } from "./lib/originGuard.ts";

const dev = process.argv.includes("--dev");
const lan = process.env.TAREFAS_LISTEN_LAN === "1";
const hostname = lan ? "0.0.0.0" : "127.0.0.1";
const idxPorta = process.argv.indexOf("-p");
const port = Number(idxPorta !== -1 ? process.argv[idxPorta + 1] : (process.env.PORT ?? 3010));

const ROTAS_LIVRES_NA_LAN = new Set(["/api/feed.ics"]);

// Projeto Rust (30/11/2026): atras da "porta da frente" em Rust, este servidor
// escuta numa porta interna, mas o navegador continua falando com a porta
// publica (3010). O check de Origin abaixo tem de usar a porta PUBLICA, senao
// toda escrita vira 403. Sem a variavel, vale a propria porta (como antes).
const portaPublica = Number(process.env.TAREFAS_PORTA_PUBLICA ?? port);

// Só os métodos que mudam estado precisam do check de Origin (achado I-1).
// GET fica de fora de propósito: navegação normal (clicar num link, digitar
// a URL) não manda header Origin nenhum, só Referer — aplicar o mesmo gate
// em GET quebraria o carregamento normal das páginas. HMR do Next também usa
// GET (WebSocket de upgrade), então não é afetado; o projeto não usa Server
// Actions ("use server") em lugar nenhum, então não há esse caso especial de
// POST a considerar.
const METODOS_MUTAVEIS = new Set(["POST", "PUT", "PATCH"]);

function ehLoopback(endereco) {
  return endereco === "127.0.0.1" || endereco === "::1" || endereco === "::ffff:127.0.0.1";
}

const app = next({ dev });
const handle = app.getRequestHandler();

app.prepare().then(() => {
  createServer((req, res) => {
    // Base fixa, não o Host da requisição: só o pathname importa aqui (pra
    // bater com ROTAS_LIVRES_NA_LAN), e um Host malformado faria o `new URL`
    // lançar uma exceção não capturada dentro do callback do createServer —
    // derrubando o processo inteiro. `url.parse` (versão anterior) nunca
    // lançava nesse caso; com base fixa, `new URL` também não lança.
    const pathname = new URL(req.url ?? "/", "http://localhost").pathname;
    const remoto = req.socket.remoteAddress ?? "";
    const livre = ROTAS_LIVRES_NA_LAN.has(pathname);
    if (!livre && !ehLoopback(remoto)) {
      res.statusCode = 403;
      res.setHeader("Content-Type", "text/plain; charset=utf-8");
      res.end("Acesso restrito à máquina local.");
      return;
    }
    // Anti-CSRF (achado I-1): o check de ehLoopback acima olha só o socket,
    // que continua sendo 127.0.0.1 mesmo quando o pedido vem de uma página
    // maliciosa aberta no próprio navegador do usuário. Origin (com fallback
    // pra Referer) fecha esse vetor especificamente para POST/PUT/PATCH.
    if (METODOS_MUTAVEIS.has(req.method ?? "") && !origemPermitida(req.headers, portaPublica)) {
      res.statusCode = 403;
      res.setHeader("Content-Type", "text/plain; charset=utf-8");
      res.end("Origem não confiável.");
      return;
    }
    handle(req, res);
  }).listen(port, hostname, () => {
    const modo = lan ? "LAN habilitada (TAREFAS_LISTEN_LAN=1) — só /api/feed.ics aceita fora de localhost" : "só localhost";
    console.log(`> Tarefas rodando em http://${hostname === "0.0.0.0" ? "localhost" : hostname}:${port} (${modo})`);
  });
});
