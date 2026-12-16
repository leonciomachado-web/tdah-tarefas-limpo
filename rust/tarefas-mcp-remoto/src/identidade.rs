//! `mcp-remoto/oauth/identidade.ts`: quem entrou. A única implementação da crate é o Google, com
//! endereços constantes. Nenhuma variável troca o Google nem desliga a verificação.
//! Diverge do TS: a assinatura RS256 do `id_token` é conferida com as chaves públicas do Google.
//! Nada aqui registra código, segredo, token nem erro em log.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::Value;
use tokio::sync::Mutex;
use url::{Url, form_urlencoded};

use crate::armazem::{Relogio, relogio_do_sistema};

#[derive(Debug, Clone)]
pub struct IdentidadeConfirmada {
    pub email: String,
    pub email_verificado: bool,
}

pub type FuturoIdentidade<'a> = Pin<Box<dyn Future<Output = Result<IdentidadeConfirmada, String>> + Send + 'a>>;

pub trait Identidade: Send + Sync {
    fn url_de_login(&self, estado: &str, nonce: &str) -> String;
    /// Troca o código do retorno por e-mail confirmado. `Err` se o Google recusar ou o id_token for inválido.
    fn confirmar<'a>(&'a self, codigo: &'a str, nonce: &'a str) -> FuturoIdentidade<'a>;
}

/// Confere as declarações do id_token: emissor, público, validade, nonce e e-mail.
/// NÃO confere assinatura: isso é do `IdentidadeGoogle`.
pub fn conferir_id_token(
    p: &Value,
    client_id: &str,
    nonce: &str,
    agora_s: i64,
) -> Result<IdentidadeConfirmada, &'static str> {
    let texto = |k: &str| p.get(k).and_then(Value::as_str);
    if !matches!(texto("iss"), Some("https://accounts.google.com" | "accounts.google.com")) {
        return Err("emissor inválido");
    }
    if texto("aud") != Some(client_id) {
        return Err("público inválido");
    }
    if !p.get("exp").and_then(Value::as_f64).is_some_and(|exp| exp >= agora_s as f64) {
        return Err("id_token vencido");
    }
    if texto("nonce") != Some(nonce) {
        return Err("nonce inválido");
    }
    let email = texto("email").filter(|e| !e.is_empty()).ok_or("sem e-mail")?;
    let email_verificado =
        matches!(p.get("email_verified"), Some(Value::Bool(true))) || texto("email_verified") == Some("true");
    Ok(IdentidadeConfirmada { email: email.to_string(), email_verificado })
}

const GOOGLE_AUTORIZACAO: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_CHAVES: &str = "https://www.googleapis.com/oauth2/v3/certs";
const PRAZO_GOOGLE: Duration = Duration::from_secs(8);
/// Validade do cache das chaves públicas.
const VALIDADE_CHAVES_S: i64 = 3600;
/// Intervalo mínimo entre duas buscas de chaves.
const INTERVALO_BUSCA_S: i64 = 60;
/// Depois de uma busca que falhou.
const INTERVALO_APOS_FALHA_S: i64 = 5;

struct Enderecos {
    autorizacao: String,
    token: String,
    chaves: String,
    so_https: bool,
}

#[derive(Default)]
struct Chaves {
    /// kid -> chave pública RSA.
    por_kid: HashMap<String, DecodingKey>,
    buscadas_em: Option<i64>,
    proxima_busca: Option<i64>,
}

pub struct IdentidadeGoogle {
    client_id: String,
    client_secret: String,
    redirect_uri: String,
    url_autorizacao: Url,
    url_token: String,
    url_chaves: String,
    http: reqwest::Client,
    agora: Relogio,
    chaves: Mutex<Chaves>,
}

impl IdentidadeGoogle {
    pub fn nova(client_id: String, client_secret: String, redirect_uri: String) -> Result<Self, String> {
        let enderecos = Enderecos {
            autorizacao: GOOGLE_AUTORIZACAO.into(),
            token: GOOGLE_TOKEN.into(),
            chaves: GOOGLE_CHAVES.into(),
            so_https: true,
        };
        Self::com_enderecos(client_id, client_secret, redirect_uri, enderecos, relogio_do_sistema())
    }

    fn com_enderecos(
        client_id: String,
        client_secret: String,
        redirect_uri: String,
        enderecos: Enderecos,
        agora: Relogio,
    ) -> Result<Self, String> {
        // Sem redirect e sem proxy do ambiente: o segredo só vai ao endereço constante.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .https_only(enderecos.so_https)
            .no_proxy()
            .timeout(PRAZO_GOOGLE)
            .build()
            .map_err(|_| "Falha ao preparar a conexão com o Google.")?;
        Ok(Self {
            client_id,
            client_secret,
            redirect_uri,
            url_autorizacao: Url::parse(&enderecos.autorizacao).map_err(|_| "Endereço do Google inválido.")?,
            url_token: enderecos.token,
            url_chaves: enderecos.chaves,
            http,
            agora,
            chaves: Mutex::default(),
        })
    }

    /// Chave pública do `kid`. Busca no Google se o cache venceu ou o `kid` é novo, no máximo uma vez
    /// por `INTERVALO_BUSCA_S` (`INTERVALO_APOS_FALHA_S` se a busca falhou).
    async fn chave(&self, kid: &str) -> Result<DecodingKey, &'static str> {
        let mut c = self.chaves.lock().await;
        let t = (self.agora)();
        let vale = c.buscadas_em.is_some_and(|b| t - b < VALIDADE_CHAVES_S);
        if vale && let Some(k) = c.por_kid.get(kid) {
            return Ok(k.clone());
        }
        if c.proxima_busca.is_none_or(|p| t >= p) {
            // Marcada antes: um pedido cancelado no meio não libera outra busca na hora.
            c.proxima_busca = Some(t + INTERVALO_APOS_FALHA_S);
            c.por_kid = self.buscar_chaves().await?;
            c.buscadas_em = Some(t);
            c.proxima_busca = Some(t + INTERVALO_BUSCA_S);
        }
        let vale = c.buscadas_em.is_some_and(|b| t - b < VALIDADE_CHAVES_S);
        c.por_kid.get(kid).filter(|_| vale).cloned().ok_or("chave do id_token desconhecida")
    }

    async fn buscar_chaves(&self) -> Result<HashMap<String, DecodingKey>, &'static str> {
        const FALHA: &str = "não foi possível ler as chaves do Google";
        let r = self.http.get(&self.url_chaves).send().await.map_err(|_| FALHA)?;
        if !r.status().is_success() {
            return Err(FALHA);
        }
        let corpo: Value = serde_json::from_slice(&r.bytes().await.map_err(|_| FALHA)?).map_err(|_| FALHA)?;
        let lista = corpo.get("keys").and_then(Value::as_array).ok_or(FALHA)?;
        Ok(lista
            .iter()
            .filter_map(|k| {
                let texto = |n: &str| k.get(n).and_then(Value::as_str);
                if texto("kty") != Some("RSA") {
                    return None;
                }
                let chave = DecodingKey::from_rsa_components(texto("n")?, texto("e")?).ok()?;
                Some((texto("kid")?.to_string(), chave))
            })
            .collect())
    }

    /// Assinatura RS256, fixa. As declarações ficam com `conferir_id_token`.
    async fn conferir_assinatura(&self, id_token: &str) -> Result<Value, &'static str> {
        let cabecalho = jsonwebtoken::decode_header(id_token).map_err(|_| "id_token malformado")?;
        if cabecalho.alg != Algorithm::RS256 {
            return Err("algoritmo do id_token inválido");
        }
        let kid = cabecalho.kid.ok_or("id_token sem kid")?;
        let chave = self.chave(&kid).await?;
        let mut v = Validation::new(Algorithm::RS256);
        v.validate_exp = false;
        v.validate_aud = false;
        v.required_spec_claims.clear();
        jsonwebtoken::decode::<Value>(id_token, &chave, &v).map(|d| d.claims).map_err(|_| "assinatura inválida")
    }

    async fn trocar(&self, codigo: &str, nonce: &str) -> Result<IdentidadeConfirmada, &'static str> {
        let corpo = form_urlencoded::Serializer::new(String::new())
            .extend_pairs([
                ("code", codigo),
                ("client_id", &self.client_id),
                ("client_secret", &self.client_secret),
                ("redirect_uri", &self.redirect_uri),
                ("grant_type", "authorization_code"),
            ])
            .finish();
        let r = self
            .http
            .post(&self.url_token)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(corpo)
            .send()
            .await
            .map_err(|_| "o Google não respondeu")?;
        if !r.status().is_success() {
            return Err("o Google recusou o código");
        }
        let bytes = r.bytes().await.map_err(|_| "o Google não respondeu")?;
        let resposta: Value = serde_json::from_slice(&bytes).map_err(|_| "resposta do Google inválida")?;
        // O id_token só vem daqui: da resposta direta do endpoint de token.
        let id_token = resposta.get("id_token").and_then(Value::as_str).ok_or("resposta sem id_token")?;
        let declaracoes = self.conferir_assinatura(id_token).await?;
        conferir_id_token(&declaracoes, &self.client_id, nonce, (self.agora)())
    }
}

impl Identidade for IdentidadeGoogle {
    fn url_de_login(&self, estado: &str, nonce: &str) -> String {
        let mut u = self.url_autorizacao.clone();
        u.query_pairs_mut().extend_pairs([
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", &self.redirect_uri),
            ("response_type", "code"),
            ("scope", "openid email"),
            ("state", estado),
            ("nonce", nonce),
            ("prompt", "select_account"),
        ]);
        u.into()
    }

    fn confirmar<'a>(&'a self, codigo: &'a str, nonce: &'a str) -> FuturoIdentidade<'a> {
        Box::pin(async move { self.trocar(codigo, nonce).await.map_err(str::to_string) })
    }
}

#[cfg(test)]
mod testes;
