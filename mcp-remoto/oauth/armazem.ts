// Armazém de OAuth do conector remoto: arquivo SQLite PRÓPRIO (nunca tarefas.db).
// Guarda só HASHES de segredo, código e token (sha256 de valores aleatórios longos).
// O relógio é injetável (segundos) para os testes de expiração.
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { mkdirSync } from "node:fs";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

export const TTL_CODIGO_S = 5 * 60;
export const TTL_ACESSO_S = 60 * 60;
export const TTL_RENOVACAO_S = 30 * 24 * 60 * 60;
export const TTL_ESTADO_GOOGLE_S = 10 * 60;

export const sha256 = (valor: string): string => createHash("sha256").update(valor).digest("hex");
export const aleatorio = (bytes = 32): string => randomBytes(bytes).toString("base64url");

export interface PedidoClaude {
  clientId: string;
  redirectUri: string;
  codeChallenge: string;
  stateClaude?: string;
  resource?: string;
  scopes: string[];
}

export interface CodigoRow extends PedidoClaude {
  familia: string;
  expira: number;
  usado: boolean;
}

export type ResultadoRenovacao =
  | { tipo: "ok"; clientId: string; familia: string; resource?: string; scopes: string[] }
  | { tipo: "invalido" }
  | { tipo: "reuso" };

export type Relogio = () => number; // segundos

const SQL = `
CREATE TABLE IF NOT EXISTS cliente (
  id TEXT PRIMARY KEY,
  segredo_hash TEXT NOT NULL,
  criado_em INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS estado_google (
  estado_hash TEXT PRIMARY KEY,
  nonce TEXT NOT NULL,
  pedido TEXT NOT NULL,
  expira INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS codigo (
  hash TEXT PRIMARY KEY,
  pedido TEXT NOT NULL,
  familia TEXT NOT NULL,
  expira INTEGER NOT NULL,
  usado INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS acesso (
  hash TEXT PRIMARY KEY,
  client_id TEXT NOT NULL,
  familia TEXT NOT NULL,
  resource TEXT,
  scopes TEXT NOT NULL,
  expira INTEGER NOT NULL,
  revogado INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS renovacao (
  hash TEXT PRIMARY KEY,
  client_id TEXT NOT NULL,
  familia TEXT NOT NULL,
  resource TEXT,
  scopes TEXT NOT NULL,
  expira INTEGER NOT NULL,
  usado INTEGER NOT NULL DEFAULT 0,
  revogado INTEGER NOT NULL DEFAULT 0
);
`;

export class Armazem {
  private db: DatabaseSync;

  constructor(
    caminhoArquivo: string,
    private agora: Relogio = () => Math.floor(Date.now() / 1000),
  ) {
    mkdirSync(path.dirname(caminhoArquivo), { recursive: true });
    this.db = new DatabaseSync(caminhoArquivo);
    this.db.exec("PRAGMA journal_mode = WAL");
    this.db.exec(SQL);
    this.limparExpirados();
  }

  fechar(): void {
    this.db.close();
  }

  // Tudo que muda mais de uma linha roda numa transação (o Node é de uma thread só; isto protege de erro no meio).
  private transacao<T>(fn: () => T): T {
    this.db.exec("BEGIN IMMEDIATE");
    try {
      const r = fn();
      this.db.exec("COMMIT");
      return r;
    } catch (e) {
      this.db.exec("ROLLBACK");
      throw e;
    }
  }

  limparExpirados(): void {
    const t = this.agora();
    // Margem de 1 dia nos tokens de renovação usados, para detectar reuso logo depois da troca.
    this.db.prepare("DELETE FROM estado_google WHERE expira < ?").run(t);
    this.db.prepare("DELETE FROM codigo WHERE expira < ?").run(t - 86400);
    this.db.prepare("DELETE FROM acesso WHERE expira < ?").run(t - 86400);
    this.db.prepare("DELETE FROM renovacao WHERE expira < ?").run(t - 86400);
  }

  // ---- cliente (um só, pré-cadastrado)
  existeCliente(): boolean {
    return this.db.prepare("SELECT 1 AS x FROM cliente LIMIT 1").get() !== undefined;
  }

  cadastrarCliente(id: string, segredo: string): void {
    this.transacao(() => {
      if (this.existeCliente()) throw new Error("Já existe um cliente cadastrado.");
      this.db.prepare("INSERT INTO cliente (id, segredo_hash, criado_em) VALUES (?, ?, ?)").run(id, sha256(segredo), this.agora());
    });
  }

  idDoCliente(): string | undefined {
    const r = this.db.prepare("SELECT id FROM cliente LIMIT 1").get();
    return r ? String(r.id) : undefined;
  }

  // Comparação em tempo constante. Cliente desconhecido também gasta o hash.
  segredoConfere(clientId: string, segredo: string): boolean {
    const r = this.db.prepare("SELECT segredo_hash FROM cliente WHERE id = ?").get(clientId);
    const esperado = Buffer.from(r ? String(r.segredo_hash) : sha256("sem-cliente"), "hex");
    const recebido = Buffer.from(sha256(segredo), "hex");
    const igual = esperado.length === recebido.length && timingSafeEqual(esperado, recebido);
    return r !== undefined && igual;
  }

  // ---- estado da ida ao Google (uso único)
  guardarEstadoGoogle(estado: string, nonce: string, pedido: PedidoClaude): void {
    this.limparExpirados();
    this.db
      .prepare("INSERT INTO estado_google (estado_hash, nonce, pedido, expira) VALUES (?, ?, ?, ?)")
      .run(sha256(estado), nonce, JSON.stringify(pedido), this.agora() + TTL_ESTADO_GOOGLE_S);
  }

  consumirEstadoGoogle(estado: string): { nonce: string; pedido: PedidoClaude } | undefined {
    return this.transacao(() => {
      const h = sha256(estado);
      const r = this.db.prepare("SELECT nonce, pedido, expira FROM estado_google WHERE estado_hash = ?").get(h);
      if (!r) return undefined;
      this.db.prepare("DELETE FROM estado_google WHERE estado_hash = ?").run(h);
      if (Number(r.expira) < this.agora()) return undefined;
      return { nonce: String(r.nonce), pedido: JSON.parse(String(r.pedido)) as PedidoClaude };
    });
  }

  // ---- código de autorização (uso único, 5 min)
  emitirCodigo(pedido: PedidoClaude): string {
    const codigo = aleatorio();
    this.db
      .prepare("INSERT INTO codigo (hash, pedido, familia, expira, usado) VALUES (?, ?, ?, ?, 0)")
      .run(sha256(codigo), JSON.stringify(pedido), aleatorio(16), this.agora() + TTL_CODIGO_S);
    return codigo;
  }

  // Chamado pelo SDK ANTES da troca, para conferir o desafio PKCE. Código vencido ou inexistente: undefined.
  // Código já USADO = reuso: revoga a família (os tokens emitidos a partir dele) e devolve undefined.
  lerCodigo(codigo: string): CodigoRow | undefined {
    return this.transacao(() => {
      const r = this.db.prepare("SELECT pedido, familia, expira, usado FROM codigo WHERE hash = ?").get(sha256(codigo));
      if (!r) return undefined;
      if (Number(r.usado) === 1) {
        this.revogarFamilia(String(r.familia));
        return undefined;
      }
      if (Number(r.expira) < this.agora()) return undefined;
      return { ...(JSON.parse(String(r.pedido)) as PedidoClaude), familia: String(r.familia), expira: Number(r.expira), usado: false };
    });
  }

  // Consome o código. Se já estava usado, revoga a família (tokens emitidos a partir dele) e devolve undefined.
  consumirCodigo(codigo: string): CodigoRow | undefined {
    return this.transacao(() => {
      const h = sha256(codigo);
      const r = this.db.prepare("SELECT pedido, familia, expira, usado FROM codigo WHERE hash = ?").get(h);
      if (!r) return undefined;
      const familia = String(r.familia);
      if (Number(r.usado) === 1) {
        this.revogarFamilia(familia);
        return undefined;
      }
      this.db.prepare("UPDATE codigo SET usado = 1 WHERE hash = ?").run(h);
      if (Number(r.expira) < this.agora()) return undefined;
      return { ...(JSON.parse(String(r.pedido)) as PedidoClaude), familia, expira: Number(r.expira), usado: true };
    });
  }

  // ---- tokens
  emitirParDeTokens(clientId: string, familia: string, scopes: string[], resource?: string): { acesso: string; renovacao: string } {
    const acesso = aleatorio();
    const renovacao = aleatorio();
    const t = this.agora();
    const esc = scopes.join(" ");
    this.db
      .prepare("INSERT INTO acesso (hash, client_id, familia, resource, scopes, expira, revogado) VALUES (?, ?, ?, ?, ?, ?, 0)")
      .run(sha256(acesso), clientId, familia, resource ?? null, esc, t + TTL_ACESSO_S);
    this.db
      .prepare("INSERT INTO renovacao (hash, client_id, familia, resource, scopes, expira, usado, revogado) VALUES (?, ?, ?, ?, ?, ?, 0, 0)")
      .run(sha256(renovacao), clientId, familia, resource ?? null, esc, t + TTL_RENOVACAO_S);
    return { acesso, renovacao };
  }

  // Só para teste: token de acesso conhecido, válido por 1 h.
  inserirAcessoConhecido(token: string, clientId: string): void {
    this.db
      .prepare("INSERT INTO acesso (hash, client_id, familia, resource, scopes, expira, revogado) VALUES (?, ?, ?, NULL, '', ?, 0)")
      .run(sha256(token), clientId, aleatorio(16), this.agora() + TTL_ACESSO_S);
  }

  lerAcesso(token: string): { clientId: string; scopes: string[]; expira: number; resource?: string } | undefined {
    const r = this.db.prepare("SELECT client_id, scopes, resource, expira, revogado FROM acesso WHERE hash = ?").get(sha256(token));
    if (!r || Number(r.revogado) === 1 || Number(r.expira) < this.agora()) return undefined;
    const escopos = String(r.scopes);
    return {
      clientId: String(r.client_id),
      scopes: escopos ? escopos.split(" ") : [],
      expira: Number(r.expira),
      resource: r.resource === null ? undefined : String(r.resource),
    };
  }

  // Rotação: consome o token de renovação e diz se pode emitir o novo par.
  // Token já usado = reuso: revoga a família inteira (acesso e renovação) e devolve "reuso".
  consumirRenovacao(token: string, clientId: string): ResultadoRenovacao {
    return this.transacao((): ResultadoRenovacao => {
      const h = sha256(token);
      const r = this.db.prepare("SELECT client_id, familia, resource, scopes, expira, usado, revogado FROM renovacao WHERE hash = ?").get(h);
      if (!r || String(r.client_id) !== clientId) return { tipo: "invalido" };
      const familia = String(r.familia);
      if (Number(r.revogado) === 1) return { tipo: "invalido" };
      if (Number(r.usado) === 1) {
        this.revogarFamilia(familia);
        return { tipo: "reuso" };
      }
      if (Number(r.expira) < this.agora()) return { tipo: "invalido" };
      this.db.prepare("UPDATE renovacao SET usado = 1 WHERE hash = ?").run(h);
      const escopos = String(r.scopes);
      return {
        tipo: "ok",
        clientId,
        familia,
        resource: r.resource === null ? undefined : String(r.resource),
        scopes: escopos ? escopos.split(" ") : [],
      };
    });
  }

  revogarFamilia(familia: string): void {
    this.db.prepare("UPDATE acesso SET revogado = 1 WHERE familia = ?").run(familia);
    this.db.prepare("UPDATE renovacao SET revogado = 1 WHERE familia = ?").run(familia);
  }

  // Revoga pelo valor do token (acesso ou renovação): derruba a família inteira. Sempre silencioso.
  revogarPorToken(token: string, clientId: string): void {
    this.transacao(() => {
      const h = sha256(token);
      for (const tabela of ["acesso", "renovacao"]) {
        const r = this.db.prepare(`SELECT client_id, familia FROM ${tabela} WHERE hash = ?`).get(h);
        if (r && String(r.client_id) === clientId) this.revogarFamilia(String(r.familia));
      }
    });
  }
}
