//! Fatia 3: prazos do servidor, leitura das credenciais e o binário subindo de verdade.
//! Só 127.0.0.1, banco vazio em pasta temporária e credenciais inventadas. Nada sai da máquina.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::ConnectInfo;
use axum::routing::{get, post};
use tarefas_mcp_remoto::armazem::aleatorio;
use tarefas_mcp_remoto::config::ler_credenciais_google_com_arquivo;
use tarefas_mcp_remoto::servidor::{Prazos, servir};

fn pasta(nome: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mcp-fatia3-{nome}-{}-{}", std::process::id(), aleatorio(6)));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn levantar(prazos: Prazos) -> SocketAddr {
    let app = Router::new()
        .route("/par", get(|ConnectInfo(p): ConnectInfo<SocketAddr>| async move { p.ip().to_string() }))
        .route("/eco", post(|b: Bytes| async move { b.len().to_string() }));
    let ouvinte = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endereco = ouvinte.local_addr().unwrap();
    tokio::spawn(servir(ouvinte, app, prazos, std::future::pending()));
    endereco
}

/// Manda `pedido`, lê até o servidor fechar. `None` = não fechou em `espera`.
fn conversar(endereco: SocketAddr, pedido: &str, espera: Duration) -> Option<String> {
    let mut s = TcpStream::connect(endereco).unwrap();
    s.set_read_timeout(Some(espera)).unwrap();
    s.write_all(pedido.as_bytes()).unwrap();
    let mut tudo = Vec::new();
    let mut bloco = [0u8; 1024];
    loop {
        match s.read(&mut bloco) {
            Ok(0) => break,
            Ok(n) => tudo.extend_from_slice(&bloco[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                return None;
            }
            Err(_) => break,
        }
    }
    Some(String::from_utf8_lossy(&tudo).into_owned())
}

const COMPLETO: &str = "GET /par HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";

const CURTOS: Prazos = Prazos { cabecalho: Duration::from_millis(300), pedido: Duration::from_millis(600), conexoes: 8 };

#[tokio::test(flavor = "multi_thread")]
async fn o_endereco_do_par_chega_as_rotas() {
    let e = levantar(CURTOS).await;
    let r = conversar(e, COMPLETO, Duration::from_secs(3)).unwrap();
    assert!(r.starts_with("HTTP/1.1 200") && r.ends_with("127.0.0.1"), "{r}");
}

#[tokio::test(flavor = "multi_thread")]
async fn cabecalho_que_nao_chega_derruba_a_conexao() {
    let e = levantar(CURTOS).await;
    for pedido in ["", "GET /par HTTP/1.1\r\nHost: loc"] {
        assert!(conversar(e, pedido, Duration::from_secs(3)).is_some(), "ficou aberta: {pedido:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn corpo_que_nao_chega_vence_o_prazo_do_pedido() {
    let e = levantar(CURTOS).await;
    let inicio = Instant::now();
    let r = conversar(e, "POST /eco HTTP/1.1\r\nHost: localhost\r\nContent-Length: 10\r\n\r\nabc", Duration::from_secs(3));
    let r = r.expect("a conexão ficou aberta");
    assert!(r.starts_with("HTTP/1.1 408"), "{r}");
    assert!(inicio.elapsed() < Duration::from_secs(2));
}

#[tokio::test(flavor = "multi_thread")]
async fn acima_do_teto_a_conexao_espera_a_vez() {
    let e = levantar(Prazos { cabecalho: Duration::from_secs(2), conexoes: 1, ..CURTOS }).await;
    let ocupante = TcpStream::connect(e).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(conversar(e, COMPLETO, Duration::from_millis(500)).is_none(), "passou por cima do teto");
    drop(ocupante);
    assert!(conversar(e, COMPLETO, Duration::from_secs(3)).unwrap().starts_with("HTTP/1.1 200"));
}

#[test]
fn credenciais_do_ambiente_vencem_o_arquivo() {
    let dir = pasta("env");
    let arquivo = dir.join(".env");
    std::fs::write(&arquivo, "# nota\n GOOGLE_CLIENT_ID = \"do-arquivo\"\r\nGOOGLE_CLIENT_SECRET='s=1'\nOUTRA=x\n").unwrap();
    let vazio = |_: &str| None;
    let par = |a: &str, b: &str| (a.to_string(), b.to_string());
    assert_eq!(ler_credenciais_google_com_arquivo(&vazio, &arquivo).unwrap(), par("do-arquivo", "s=1"));
    let so_id = |k: &str| (k == "GOOGLE_CLIENT_ID").then(|| "do-ambiente".to_string());
    assert_eq!(ler_credenciais_google_com_arquivo(&so_id, &arquivo).unwrap(), par("do-ambiente", "s=1"));
    assert!(ler_credenciais_google_com_arquivo(&vazio, &dir.join("nao-existe")).is_err());
    // Editor do Windows grava BOM no começo.
    std::fs::write(&arquivo, "\u{feff}GOOGLE_CLIENT_ID=a\nGOOGLE_CLIENT_SECRET=b\n").unwrap();
    assert_eq!(ler_credenciais_google_com_arquivo(&vazio, &arquivo).unwrap(), par("a", "b"));
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---------------------------------------------------------------- o binário

const VARIAVEIS: [&str; 9] = [
    "TAREFAS_REMOTO_DB",
    "TAREFAS_REMOTO_DADOS",
    "TAREFAS_REMOTO_PORT",
    "TAREFAS_REMOTO_WORKSPACES",
    "TAREFAS_REMOTO_HOSTS",
    "TAREFAS_REMOTO_URL_PUBLICA",
    "TAREFAS_REMOTO_EMAIL_PERMITIDO",
    "GOOGLE_CLIENT_ID",
    "GOOGLE_CLIENT_SECRET",
];

fn binario(vars: &[(&str, &str)]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tarefas-mcp-remoto"));
    for v in VARIAVEIS {
        c.env_remove(v);
    }
    c.envs(vars.iter().copied());
    c
}

fn gerar_cliente(dados: &Path) {
    let r = binario(&[("TAREFAS_REMOTO_DADOS", dados.to_str().unwrap())]).arg("gerar-cliente").output().unwrap();
    assert!(r.status.success());
}

struct Processo(Child);
impl Drop for Processo {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn sem_configuracao_completa_nao_sobe_nem_cria_nada() {
    let dir = pasta("faltando");
    let db = dir.join("banco.db");
    std::fs::write(&db, b"").unwrap();
    let dados = dir.join("dados");
    let (db, dados_s) = (db.to_str().unwrap(), dados.to_str().unwrap());
    let todas = [
        ("TAREFAS_REMOTO_DB", db),
        ("TAREFAS_REMOTO_DADOS", dados_s),
        ("TAREFAS_REMOTO_EMAIL_PERMITIDO", "dono@exemplo.invalid"),
        ("GOOGLE_CLIENT_ID", "id"),
        ("GOOGLE_CLIENT_SECRET", "segredo"),
    ];
    // Falta uma variável por vez e, com todas, ainda falta o cliente OAuth.
    for falta in 0..=todas.len() {
        let vars: Vec<_> = todas.iter().enumerate().filter(|(i, _)| *i != falta).map(|(_, v)| *v).collect();
        let r = binario(&vars).output().unwrap();
        assert_eq!(r.status.code(), Some(1), "falta {falta}: {}", String::from_utf8_lossy(&r.stderr));
        assert!(!dados.exists(), "falta {falta} criou a pasta de dados");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn com_tudo_sobe_em_127_0_0_1_atras_do_oauth() {
    let dir = pasta("sobe");
    let db = dir.join("banco.db");
    std::fs::write(&db, b"").unwrap();
    gerar_cliente(&dir);
    let texto = std::fs::read_to_string(dir.join("cliente-claude.txt")).unwrap();
    let client_id = texto.lines().find_map(|l| l.strip_prefix("client_id: ")).unwrap().to_string();
    // Credenciais do Google pelo arquivo .env da pasta de dados.
    std::fs::write(dir.join(".env"), "GOOGLE_CLIENT_ID=id-falso\nGOOGLE_CLIENT_SECRET=segredo-falso\n").unwrap();

    let porta = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let porta_s = porta.to_string();
    let filho = binario(&[
        ("TAREFAS_REMOTO_DB", db.to_str().unwrap()),
        ("TAREFAS_REMOTO_DADOS", dir.to_str().unwrap()),
        ("TAREFAS_REMOTO_EMAIL_PERMITIDO", "dono@exemplo.invalid"),
        ("TAREFAS_REMOTO_PORT", &porta_s),
    ])
    .stdout(Stdio::null())
    .stderr(Stdio::inherit())
    .spawn()
    .unwrap();
    let mut filho = Processo(filho);
    let endereco: SocketAddr = format!("127.0.0.1:{porta}").parse().unwrap();
    let inicio = Instant::now();
    while TcpStream::connect(endereco).is_err() {
        assert!(filho.0.try_wait().unwrap().is_none(), "o servidor saiu antes de ouvir");
        assert!(inicio.elapsed() < Duration::from_secs(10), "não abriu a porta");
        std::thread::sleep(Duration::from_millis(50));
    }

    let pedir = |linha: &str| {
        let p = format!("{linha} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        conversar(endereco, &p, Duration::from_secs(5)).unwrap()
    };
    assert!(pedir("GET /.well-known/oauth-protected-resource/mcp").starts_with("HTTP/1.1 200"));
    assert!(pedir("POST /mcp").starts_with("HTTP/1.1 401"));
    let r = pedir(&format!(
        "GET /authorize?client_id={client_id}&response_type=code&code_challenge_method=S256&code_challenge={}",
        "a".repeat(43)
    ));
    assert!(r.starts_with("HTTP/1.1 302"), "{r}");
    assert!(r.contains("location: https://accounts.google.com/o/oauth2/v2/auth?client_id=id-falso&"), "{r}");
    assert!(!r.contains("segredo-falso"));
    drop(filho);
    std::fs::remove_dir_all(&dir).ok();
}
