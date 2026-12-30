//! O alarme de prazo fatal de ponta a ponta com o estado ruim: banco e estado em pasta temporária e um
//! ntfy de mentira em 127.0.0.1. Nada sai para o celular: toda variável do ntfy real é apagada.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tarefas_dados::tempo::Ms;
use tarefas_dados::tasks;

const RESPOSTA: &str = "tarefas-resp-TESTE0000000000000000";
const VIVO: &str = "vivo-teste";

#[derive(Default)]
struct Ntfy {
    url: String,
    publicados: Arc<Mutex<Vec<Value>>>,
    respostas: Arc<Mutex<String>>,
}

impl Ntfy {
    fn novo() -> Ntfy {
        let ouvinte = TcpListener::bind("127.0.0.1:0").unwrap();
        let ntfy = Ntfy { url: format!("http://{}", ouvinte.local_addr().unwrap()), ..Ntfy::default() };
        let (publicados, respostas) = (ntfy.publicados.clone(), ntfy.respostas.clone());
        std::thread::spawn(move || {
            for c in ouvinte.incoming().flatten() {
                atender(c, &publicados, &respostas);
            }
        });
        ntfy
    }

    /// Só os alertas de prazo (prioridade 5).
    fn alarmes(&self) -> usize {
        self.publicados.lock().unwrap().iter().filter(|m| m["priority"] == 5).count()
    }

    fn com_prioridade(&self, p: i64) -> usize {
        self.publicados.lock().unwrap().iter().filter(|m| m["priority"] == p).count()
    }
}

fn atender(mut c: TcpStream, publicados: &Mutex<Vec<Value>>, respostas: &Mutex<String>) {
    c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (mut pedido, mut pedaco) = (Vec::new(), [0u8; 4096]);
    loop {
        if let Some(fim) = pedido.windows(4).position(|w| w == b"\r\n\r\n") {
            let cabeca = String::from_utf8_lossy(&pedido[..fim]).to_lowercase();
            let tamanho: usize = cabeca
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .map_or(0, |v| v.trim().parse().unwrap());
            if pedido.len() >= fim + 4 + tamanho {
                let corpo = if cabeca.starts_with("post") {
                    publicados.lock().unwrap().push(serde_json::from_slice(&pedido[fim + 4..]).unwrap());
                    String::new()
                } else {
                    respostas.lock().unwrap().clone()
                };
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}", corpo.len());
                return;
            }
        }
        match c.read(&mut pedaco) {
            Ok(n) if n > 0 => pedido.extend_from_slice(&pedaco[..n]),
            _ => return,
        }
    }
}

struct Cena {
    pasta: PathBuf,
    banco: PathBuf,
    estado: PathBuf,
    ntfy: Ntfy,
}

/// Uma tarefa `#fatal` com prazo em 20/12/2026 23:59.
async fn cena(nome: &str) -> Cena {
    let pasta = std::env::temp_dir().join(format!("tarefas-alarme-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    std::fs::create_dir_all(&pasta).unwrap();
    let banco = pasta.join("teste.db");
    std::fs::File::create(&banco).unwrap();
    let pool = tarefas_dados::conectar(banco.to_str().unwrap()).await.unwrap();
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../prisma/migrations");
    let mut migracoes: Vec<_> = std::fs::read_dir(raiz).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    migracoes.sort();
    for p in migracoes {
        let sql = std::fs::read_to_string(p.join("migration.sql")).unwrap();
        sqlx::raw_sql(&sql).execute(&pool).await.unwrap();
    }
    let tarefa = tasks::TaskNova {
        title: "entregar (teste)".into(),
        description: Some("#fatal".into()),
        workspace: "produtos".into(),
        deadline: Some("2026-12-20".into()),
        ..Default::default()
    };
    tasks::criar_task(&pool, tarefa).await.unwrap();
    pool.close().await;
    let estado = pasta.join("estado.json");
    Cena { pasta, banco, estado, ntfy: Ntfy::novo() }
}

impl Cena {
    fn comando(&self, hora_utc: &str, extra: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_conferir-job"));
        c.args(["vigia-prazo-fatal", &Ms::de_iso(hora_utc).unwrap().0.to_string()])
            .arg(&self.estado)
            .arg(self.pasta.join("nao-liga.ps1"))
            .args(extra);
        for v in ["NTFY_TOKEN", "NTFY_TOPIC", "NTFY_TOPICO_PRAZO", "VIGIA_LIGAR", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
            c.env_remove(v);
        }
        c.env("DATABASE_URL", &self.banco)
            .env("NTFY_URL", &self.ntfy.url)
            .env("NTFY_TOPICO_RESPOSTA", RESPOSTA)
            .env("NTFY_TOPICO_VIVO", VIVO)
            .env("NO_PROXY", "127.0.0.1");
        c
    }

    fn rodar(&self) -> Output {
        self.comando(NOVE_DA_NOITE, &[]).output().unwrap()
    }

    fn outros_arquivos(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.pasta)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("estado.json.") && p.is_file())
            .collect()
    }

    fn estado_gravado(&self) -> Value {
        serde_json::from_slice(&std::fs::read(&self.estado).unwrap()).unwrap()
    }
}

/// 23:00 em Brasília de 20/12.
const NOVE_DA_NOITE: &str = "2026-12-21T02:00:00Z";

fn log(s: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&s.stdout), String::from_utf8_lossy(&s.stderr))
}

#[tokio::test]
async fn estado_ausente_vale_o_padrao_sem_aviso() {
    let c = cena("ausente").await;
    let s = c.rodar();
    assert!(s.status.success(), "{}", log(&s));
    assert_eq!(c.ntfy.alarmes(), 1, "{}", log(&s));
    assert!(!log(&s).contains("AVISO estado"), "{}", log(&s));
    assert!(c.estado_gravado()["degraus"].as_object().unwrap().len() == 1);
    assert!(c.outros_arquivos().is_empty());
}

async fn estado_ruim(nome: &str, conteudo: &[u8]) {
    let c = cena(nome).await;
    std::fs::write(&c.estado, conteudo).unwrap();
    let s = c.rodar();
    assert!(s.status.success(), "{nome}: {}", log(&s));
    assert_eq!(c.ntfy.alarmes(), 1, "{nome}: {}", log(&s));
    assert!(log(&s).contains("AVISO estado"), "{nome}: {}", log(&s));
    let guardados = c.outros_arquivos();
    assert_eq!(guardados.len(), 1, "{nome}: {guardados:?}");
    assert_eq!(std::fs::read(&guardados[0]).unwrap(), conteudo, "{nome}");
    assert!(c.estado_gravado()["degraus"].is_object(), "{nome}");
    // A rodada seguinte lê o estado novo: não repete nem guarda outra cópia.
    let s = c.comando("2026-12-21T02:05:00Z", &[]).output().unwrap();
    assert!(s.status.success() && !log(&s).contains("AVISO estado"), "{nome}: {}", log(&s));
    assert_eq!((c.ntfy.alarmes(), c.outros_arquivos().len()), (1, 1), "{nome}");
}

#[tokio::test]
async fn estado_com_zero_byte() {
    estado_ruim("zero", b"").await;
}

#[tokio::test]
async fn estado_com_json_cortado() {
    estado_ruim("cortado", b"{\n  \"degraus\": {\n    \"x|2026-12-20\": [\n      \"come").await;
}

#[tokio::test]
async fn estado_com_formato_errado() {
    for (i, conteudo) in [
        "[1,2]",
        "null",
        "\"texto\"",
        r#"{"degraus":5}"#,
        r#"{"degraus":{},"pausadoAte":[]}"#,
        r#"{"ultimo":{"k":"2026-01-01T00:00:00.000Z"}}"#,
    ]
    .iter()
    .enumerate()
    {
        estado_ruim(&format!("formato{i}"), conteudo.as_bytes()).await;
    }
}

#[tokio::test]
async fn ensaio_nao_mexe_no_arquivo_ruim() {
    let c = cena("ensaio").await;
    std::fs::write(&c.estado, b"").unwrap();
    let s = c.comando(NOVE_DA_NOITE, &["--simular"]).output().unwrap();
    assert!(s.status.success() && log(&s).contains("AVISO estado"), "{}", log(&s));
    assert_eq!(std::fs::read(&c.estado).unwrap(), b"");
    assert!(c.outros_arquivos().is_empty() && c.ntfy.publicados.lock().unwrap().is_empty());
}

/// Uma pasta no lugar do arquivo temporário faz a gravação falhar, como o disco cheio.
fn travar_gravacao(c: &Cena) {
    std::fs::create_dir(c.pasta.join("estado.json.tmp")).unwrap();
}

#[tokio::test]
async fn gravacao_que_falha_ainda_alarma_e_sai_com_erro() {
    let c = cena("sem-gravar").await;
    let antes = br#"{"degraus":{},"ultimo":{},"inicio":{},"pausadoAte":{},"pausas":{}}"#;
    std::fs::write(&c.estado, antes).unwrap();
    travar_gravacao(&c);
    let s = c.rodar();
    assert_eq!(s.status.code(), Some(1), "{}", log(&s));
    assert!(log(&s).contains("não gravou o estado"), "{}", log(&s));
    assert_eq!(c.ntfy.alarmes(), 1);
    assert_eq!(c.ntfy.com_prioridade(1), 1, "o sinal vivo tem de sair");
    assert_eq!(std::fs::read(&c.estado).unwrap(), antes);
}

#[tokio::test]
async fn pausa_que_nao_grava_nao_cala_o_alarme() {
    let c = cena("pausa").await;
    // 18:00 em Brasília: degrau que a pausa cobre.
    let hora = "2026-12-20T21:00:00Z";
    assert!(c.comando(hora, &[]).output().unwrap().status.success());
    let mut estado = c.estado_gravado();
    estado["degraus"] = json!({});
    estado["ultimo"] = json!({});
    std::fs::write(&c.estado, estado.to_string()).unwrap();
    let resposta = json!({ "event": "message", "time": Ms::de_iso(hora).unwrap().0 / 1000 + 60, "message": "ja-enviei" });
    *c.ntfy.respostas.lock().unwrap() = resposta.to_string();
    travar_gravacao(&c);
    let s = c.comando(hora, &[]).output().unwrap();
    assert_eq!(s.status.code(), Some(1), "{}", log(&s));
    assert_eq!(c.ntfy.alarmes(), 2, "{}", log(&s));
    assert_eq!(c.ntfy.com_prioridade(3), 0, "não confirma pausa que não vale");
}

/// Disco cheio também derruba o log: sem onde escrever, o alarme sai do mesmo jeito.
#[tokio::test]
async fn log_que_nao_grava_nao_derruba_o_alarme() {
    let c = cena("sem-log").await;
    let mut filho = c.comando(NOVE_DA_NOITE, &[]).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(filho.stdout.take());
    drop(filho.stderr.take());
    let status = filho.wait().unwrap();
    assert_eq!(c.ntfy.alarmes(), 1, "saiu com {status}");
    assert!(status.success(), "{status}");
}
