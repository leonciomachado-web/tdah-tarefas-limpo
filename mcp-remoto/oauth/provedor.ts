// Provedor OAuth do conector: implementa a interface do SDK sobre o Armazém.
// Um único cliente pré-cadastrado (sem /register). O Google só confirma a identidade; o resto é nosso.
import type { OAuthServerProvider, AuthorizationParams } from "@modelcontextprotocol/sdk/server/auth/provider.js";
import type { OAuthRegisteredClientsStore } from "@modelcontextprotocol/sdk/server/auth/clients.js";
import type { AuthInfo } from "@modelcontextprotocol/sdk/server/auth/types.js";
import type { OAuthClientInformationFull, OAuthTokenRevocationRequest, OAuthTokens } from "@modelcontextprotocol/sdk/shared/auth.js";
import { InvalidGrantError, InvalidTargetError, InvalidTokenError } from "@modelcontextprotocol/sdk/server/auth/errors.js";
import { Armazem, TTL_ACESSO_S, aleatorio } from "./armazem.ts";
import type { Identidade } from "./identidade.ts";

export const ESCOPOS_SUPORTADOS = ["offline_access"];

// O state da ida ao Google fica preso ao navegador que pediu: sem este cookie, o retorno é recusado.
// Sem isso, um link de login iniciado por outra pessoa poderia ser concluído no navegador da vítima.
export const COOKIE_ESTADO = "__Host-tarefas_oauth_state";
export const OPCOES_COOKIE_ESTADO = { httpOnly: true, secure: true, sameSite: "lax", path: "/" } as const;

export interface OpcoesProvedor {
  armazem: Armazem;
  identidade: Identidade;
  urlRecurso: string; // ex.: https://tarefas.example.com/mcp (campo `resource` igual à URL digitada no Claude)
  redirectUris: string[]; // https://claude.ai/api/mcp/auth_callback (+ um de loopback, só em teste)
  emailPermitido: string;
}

export class ProvedorOAuth implements OAuthServerProvider {
  // Segredo interno por processo. O passo de verificação (autenticacao.ts) confere o segredo REAL por hash
  // e só então o troca por este valor; sem esse passo, nenhuma requisição ao /token ou /revoke autentica.
  readonly segredoInterno = aleatorio(32);

  constructor(private o: OpcoesProvedor) {}

  get clientsStore(): OAuthRegisteredClientsStore {
    return {
      getClient: (clientId: string): OAuthClientInformationFull | undefined => {
        if (this.o.armazem.idDoCliente() !== clientId) return undefined;
        return {
          client_id: clientId,
          client_secret: this.segredoInterno,
          redirect_uris: this.o.redirectUris,
          token_endpoint_auth_method: "client_secret_post",
          grant_types: ["authorization_code", "refresh_token"],
          response_types: ["code"],
          client_name: "Claude",
        };
      },
      // sem registerClient: o SDK não monta /register e o endereço responde 404.
    };
  }

  // Passo 1: guarda o pedido do Claude e manda o navegador ao Google.
  async authorize(client: OAuthClientInformationFull, params: AuthorizationParams, res: any): Promise<void> {
    if (params.resource && params.resource.href !== this.o.urlRecurso) {
      throw new InvalidTargetError("resource não confere com este servidor");
    }
    const estado = aleatorio(32);
    const nonce = aleatorio(24);
    this.o.armazem.guardarEstadoGoogle(estado, nonce, {
      clientId: client.client_id,
      redirectUri: params.redirectUri,
      codeChallenge: params.codeChallenge,
      stateClaude: params.state,
      resource: params.resource?.href,
      scopes: (params.scopes ?? []).filter((s) => ESCOPOS_SUPORTADOS.includes(s)),
    });
    res.cookie(COOKIE_ESTADO, estado, { ...OPCOES_COOKIE_ESTADO, maxAge: 10 * 60 * 1000 });
    res.setHeader("Cache-Control", "no-store");
    res.redirect(302, this.o.identidade.urlDeLogin(estado, nonce));
  }

  // Passo 2 (rota /oauth/google/callback, em callback.ts): confere o e-mail e chama emitirCodigo.
  async challengeForAuthorizationCode(client: OAuthClientInformationFull, codigo: string): Promise<string> {
    const c = this.o.armazem.lerCodigo(codigo);
    if (!c || c.clientId !== client.client_id) throw new InvalidGrantError("código inválido");
    return c.codeChallenge;
  }

  async exchangeAuthorizationCode(
    client: OAuthClientInformationFull,
    codigo: string,
    _verifier?: string,
    redirectUri?: string,
    resource?: URL,
  ): Promise<OAuthTokens> {
    const c = this.o.armazem.consumirCodigo(codigo);
    if (!c || c.clientId !== client.client_id) throw new InvalidGrantError("código inválido");
    if (redirectUri !== undefined && redirectUri !== c.redirectUri) throw new InvalidGrantError("redirect_uri não confere");
    if (resource && c.resource && resource.href !== c.resource) throw new InvalidGrantError("resource não confere");
    return this.montarResposta(c.clientId, c.familia, c.scopes, c.resource);
  }

  async exchangeRefreshToken(client: OAuthClientInformationFull, refreshToken: string): Promise<OAuthTokens> {
    const r = this.o.armazem.consumirRenovacao(refreshToken, client.client_id);
    if (r.tipo !== "ok") throw new InvalidGrantError("token de renovação inválido");
    return this.montarResposta(r.clientId, r.familia, r.scopes, r.resource);
  }

  async verifyAccessToken(token: string): Promise<AuthInfo> {
    const a = this.o.armazem.lerAcesso(token);
    if (!a) throw new InvalidTokenError("token inválido ou vencido");
    return {
      token,
      clientId: a.clientId,
      scopes: a.scopes,
      expiresAt: a.expira,
      resource: a.resource ? new URL(a.resource) : undefined,
    };
  }

  async revokeToken(client: OAuthClientInformationFull, request: OAuthTokenRevocationRequest): Promise<void> {
    this.o.armazem.revogarPorToken(request.token, client.client_id);
  }

  private montarResposta(clientId: string, familia: string, scopes: string[], resource?: string): OAuthTokens {
    const par = this.o.armazem.emitirParDeTokens(clientId, familia, scopes, resource);
    return {
      access_token: par.acesso,
      token_type: "bearer",
      expires_in: TTL_ACESSO_S,
      refresh_token: par.renovacao,
      ...(scopes.length ? { scope: scopes.join(" ") } : {}),
    };
  }

  // Chamado pelo callback depois que o Google confirmou o e-mail permitido.
  emitirCodigoParaPedido(pedido: Parameters<Armazem["emitirCodigo"]>[0]): string {
    return this.o.armazem.emitirCodigo(pedido);
  }

  get emailPermitido(): string {
    return this.o.emailPermitido;
  }
  get identidade(): Identidade {
    return this.o.identidade;
  }
  get armazem(): Armazem {
    return this.o.armazem;
  }
}
