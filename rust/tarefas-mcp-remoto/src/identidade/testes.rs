//! Google falso em 127.0.0.1 (porta 0), chaves RSA geradas na hora. Nada sai da máquina.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock, Mutex as Trava};

use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{EncodingKey, Header};
use rsa::PrivateKey;
use rsa::pkcs1::EncodeRsaPrivateKey;
use rsa::traits::PublicKeyParts;
use serde_json::json;

use super::*;

const CLIENTE: &str = "cliente.apps.exemplo.invalid";
const SEGREDO: &str = "segredo-de-teste";
const RETORNO: &str = "https://exemplo.invalid/oauth/google/callback";
const AGORA: i64 = 1_800_000_000;

struct Chave {
    privada: EncodingKey,
    n: String,
    e: String,
}

fn gerar_chave() -> Chave {
    let k = PrivateKey::new(&mut rand::rng(), 2048).unwrap();
    let publica = k.to_public_key();
    Chave {
        privada: EncodingKey::from_rsa_der(k.to_pkcs1_der().unwrap().as_bytes()),
        n: URL_SAFE_NO_PAD.encode(publica.n().to_be_bytes_trimmed_vartime()),
        e: URL_SAFE_NO_PAD.encode(publica.e().to_be_bytes_trimmed_vartime()),
    }
}

static CHAVE_A: LazyLock<Chave> = LazyLock::new(gerar_chave);
static CHAVE_B: LazyLock<Chave> = LazyLock::new(gerar_chave);

fn jwks(chaves: &[(&str, &Chave)]) -> String {
    let lista: Vec<_> = chaves
        .iter()
        .map(|(kid, c)| json!({"kty": "RSA", "alg": "RS256", "use": "sig", "kid": kid, "n": c.n, "e": c.e}))
        .collect();
    json!({"keys": lista}).to_string()
}

fn declaracoes() -> Value {
    json!({
        "iss": "https://accounts.google.com", "aud": CLIENTE, "exp": AGORA + 600,
        "nonce": "n1", "email": "dono@exemplo.invalid", "email_verified": true
    })
}

fn assinar(alg: Algorithm, kid: Option<&str>, chave: &EncodingKey, p: &Value) -> String {
    let mut h = Header::new(alg);
    h.kid = kid.map(str::to_string);
    jsonwebtoken::encode(&h, p, chave).unwrap()
}

fn token_bom() -> String {
    assinar(Algorithm::RS256, Some("a"), &CHAVE_A.privada, &declaracoes())
}

#[derive(Default)]
struct Falso {
    resposta_token: Trava<(u16, String)>,
    chaves: Trava<String>,
    corpos: Trava<Vec<String>>,
    buscas: Trava<u32>,
}

struct Ambiente {
    falso: Arc<Falso>,
    google: IdentidadeGoogle,
    relogio: Arc<AtomicI64>,
}

impl Ambiente {
    fn responder(&self, id_token: &str) {
        *self.falso.resposta_token.lock().unwrap() = (200, json!({"id_token": id_token}).to_string());
    }
    fn buscas(&self) -> u32 {
        *self.falso.buscas.lock().unwrap()
    }
    async fn confirmar(&self) -> Result<IdentidadeConfirmada, String> {
        self.google.confirmar("codigo-1", "n1").await
    }
}

async fn levantar() -> Ambiente {
    let falso = Arc::new(Falso::default());
    *falso.chaves.lock().unwrap() = jwks(&[("a", &CHAVE_A)]);
    let (f1, f2, f3) = (falso.clone(), falso.clone(), falso.clone());
    let app = Router::new()
        .route(
            "/token",
            post(move |corpo: String| async move {
                f1.corpos.lock().unwrap().push(corpo);
                let (status, texto) = f1.resposta_token.lock().unwrap().clone();
                if status == 302 {
                    return (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, "/desvio")]).into_response();
                }
                (StatusCode::from_u16(status).unwrap(), texto).into_response()
            }),
        )
        .route("/desvio", post(move || async move { json!({"id_token": token_bom()}).to_string() }))
        .route(
            "/certs",
            get(move || async move {
                *f2.buscas.lock().unwrap() += 1;
                f3.chaves.lock().unwrap().clone()
            }),
        );
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", ouvinte.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(ouvinte, app).await.unwrap() });
    let relogio = Arc::new(AtomicI64::new(AGORA));
    let r = relogio.clone();
    let google = IdentidadeGoogle::com_enderecos(
        CLIENTE.into(),
        SEGREDO.into(),
        RETORNO.into(),
        Enderecos {
            autorizacao: format!("{base}/auth"),
            token: format!("{base}/token"),
            chaves: format!("{base}/certs"),
            so_https: false,
        },
        Arc::new(move || r.load(Ordering::SeqCst)),
    )
    .unwrap();
    let a = Ambiente { falso, google, relogio };
    a.responder(&token_bom());
    a
}

#[test]
fn url_de_login_vai_ao_google_com_os_parametros_do_ts() {
    let g = IdentidadeGoogle::nova(CLIENTE.into(), SEGREDO.into(), RETORNO.into()).unwrap();
    let u = Url::parse(&g.url_de_login("e&1", "n 1")).unwrap();
    assert_eq!(u.as_str().split('?').next().unwrap(), "https://accounts.google.com/o/oauth2/v2/auth");
    let q: Vec<(String, String)> = u.query_pairs().into_owned().collect();
    let esperado = [
        ("client_id", CLIENTE),
        ("redirect_uri", RETORNO),
        ("response_type", "code"),
        ("scope", "openid email"),
        ("state", "e&1"),
        ("nonce", "n 1"),
        ("prompt", "select_account"),
    ];
    assert_eq!(q, esperado.map(|(k, v)| (k.to_string(), v.to_string())));
}

#[tokio::test]
async fn troca_o_codigo_e_devolve_o_email() {
    let a = levantar().await;
    let id = a.confirmar().await.unwrap();
    assert_eq!((id.email.as_str(), id.email_verificado), ("dono@exemplo.invalid", true));
    let corpo = a.falso.corpos.lock().unwrap()[0].clone();
    let q: Vec<(String, String)> = form_urlencoded::parse(corpo.as_bytes()).into_owned().collect();
    let esperado = [
        ("code", "codigo-1"),
        ("client_id", CLIENTE),
        ("client_secret", SEGREDO),
        ("redirect_uri", RETORNO),
        ("grant_type", "authorization_code"),
    ];
    assert_eq!(q, esperado.map(|(k, v)| (k.to_string(), v.to_string())));
}

#[tokio::test]
async fn email_nao_verificado_chega_marcado() {
    let a = levantar().await;
    let mut p = declaracoes();
    p["email_verified"] = json!(false);
    a.responder(&assinar(Algorithm::RS256, Some("a"), &CHAVE_A.privada, &p));
    assert!(!a.confirmar().await.unwrap().email_verificado);
}

#[tokio::test]
async fn assinatura_e_algoritmo_sao_obrigatorios() {
    let a = levantar().await;
    let p = declaracoes();
    let hmac = EncodingKey::from_secret(CHAVE_A.n.as_bytes()).unwrap();
    let sem_assinatura = format!(
        "{}.{}.",
        URL_SAFE_NO_PAD.encode(r#"{"alg":"none","kid":"a"}"#),
        URL_SAFE_NO_PAD.encode(p.to_string())
    );
    let bom = token_bom();
    let partes: Vec<&str> = bom.split('.').collect();
    let mut outro = p.clone();
    outro["email"] = json!("intruso@exemplo.invalid");
    let trocado = format!("{}.{}.{}", partes[0], URL_SAFE_NO_PAD.encode(outro.to_string()), partes[2]);
    for (caso, token) in [
        ("chave de outro", assinar(Algorithm::RS256, Some("a"), &CHAVE_B.privada, &p)),
        ("HS256 com o módulo", assinar(Algorithm::HS256, Some("a"), &hmac, &p)),
        ("RS384", assinar(Algorithm::RS384, Some("a"), &CHAVE_A.privada, &p)),
        ("alg none", sem_assinatura),
        ("sem kid", assinar(Algorithm::RS256, None, &CHAVE_A.privada, &p)),
        ("kid desconhecido", assinar(Algorithm::RS256, Some("z"), &CHAVE_A.privada, &p)),
        ("corpo trocado", trocado),
        ("lixo", "a.b".into()),
    ] {
        a.responder(&token);
        assert!(a.confirmar().await.is_err(), "{caso}");
    }
}

#[tokio::test]
async fn cada_declaracao_e_conferida() {
    let a = levantar().await;
    for (campo, valor) in [
        ("iss", json!("https://accounts.google.com.exemplo.invalid")),
        ("aud", json!("outro-cliente")),
        ("aud", json!([CLIENTE, "outro-cliente"])),
        ("exp", json!(AGORA - 1)),
        ("exp", Value::Null),
        ("nonce", json!("n2")),
        ("email", json!("")),
    ] {
        let mut p = declaracoes();
        p[campo] = valor.clone();
        a.responder(&assinar(Algorithm::RS256, Some("a"), &CHAVE_A.privada, &p));
        assert!(a.confirmar().await.is_err(), "{campo}={valor}");
    }
}

#[tokio::test]
async fn resposta_ruim_do_google_recusa_sem_vazar_codigo_nem_segredo() {
    let a = levantar().await;
    for (status, texto) in [
        (400, r#"{"error":"invalid_grant"}"#),
        (500, ""),
        (200, "{}"),
        (200, "não é json"),
        (302, ""),
    ] {
        *a.falso.resposta_token.lock().unwrap() = (status, texto.into());
        let e = a.confirmar().await.unwrap_err();
        assert!(!e.contains("codigo-1") && !e.contains(SEGREDO), "{e}");
    }
}

#[tokio::test]
async fn chaves_ficam_em_cache_e_a_troca_do_google_e_percebida() {
    let a = levantar().await;
    a.confirmar().await.unwrap();
    a.confirmar().await.unwrap();
    assert_eq!(a.buscas(), 1, "a segunda usa o cache");
    // O Google troca a chave.
    *a.falso.chaves.lock().unwrap() = jwks(&[("b", &CHAVE_B)]);
    a.responder(&assinar(Algorithm::RS256, Some("b"), &CHAVE_B.privada, &declaracoes()));
    assert!(a.confirmar().await.is_err(), "antes de 1 min não busca de novo");
    assert_eq!(a.buscas(), 1);
    a.relogio.fetch_add(61, Ordering::SeqCst);
    a.confirmar().await.unwrap();
    assert_eq!(a.buscas(), 2);
    // Vencida a validade, busca de novo mesmo com o kid conhecido.
    a.relogio.fetch_add(3601, Ordering::SeqCst);
    let mut p = declaracoes();
    p["exp"] = json!(AGORA + 10_000);
    a.responder(&assinar(Algorithm::RS256, Some("b"), &CHAVE_B.privada, &p));
    a.confirmar().await.unwrap();
    assert_eq!(a.buscas(), 3);
}

#[tokio::test]
async fn falha_na_busca_das_chaves_libera_nova_tentativa_logo() {
    let a = levantar().await;
    *a.falso.chaves.lock().unwrap() = "fora do ar".into();
    assert!(a.confirmar().await.is_err());
    *a.falso.chaves.lock().unwrap() = jwks(&[("a", &CHAVE_A)]);
    assert!(a.confirmar().await.is_err(), "não martela o Google");
    assert_eq!(a.buscas(), 1);
    a.relogio.fetch_add(5, Ordering::SeqCst);
    a.confirmar().await.unwrap();
    assert_eq!(a.buscas(), 2);
}
