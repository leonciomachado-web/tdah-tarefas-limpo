//! Laço de aceitação próprio. O `axum::serve` não arma prazo nenhum: cabeçalho e corpo lentos
//! seguram a conexão para sempre.

use std::convert::Infallible;
use std::future::{Future, poll_fn};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::response::IntoResponse;
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tower_service::Service;

#[derive(Debug, Clone, Copy)]
pub struct Prazos {
    /// Para os cabeçalhos chegarem. Vale também para a conexão ociosa entre dois pedidos.
    pub cabecalho: Duration,
    /// Do cabeçalho lido até a resposta pronta, corpo incluído.
    pub pedido: Duration,
    /// Conexões ao mesmo tempo. Acima disso, a próxima espera na fila do sistema.
    pub conexoes: usize,
}

pub const PRAZOS: Prazos =
    Prazos { cabecalho: Duration::from_secs(30), pedido: Duration::from_secs(30), conexoes: 128 };

/// Só HTTP/1.1: o único cliente é o `cloudflared` local. Cada pedido leva o `ConnectInfo` do par.
pub async fn servir(ouvinte: TcpListener, app: Router, prazos: Prazos, desligar: impl Future<Output = ()>) {
    let vagas = Arc::new(Semaphore::new(prazos.conexoes));
    let mut desligar = std::pin::pin!(desligar);
    loop {
        let proxima = async {
            let vaga = vagas.clone().acquire_owned().await;
            (vaga, ouvinte.accept().await)
        };
        let (vaga, aceita) = tokio::select! {
            () = &mut desligar => return,
            p = proxima => p,
        };
        let (fluxo, par) = match aceita {
            Ok(p) => p,
            Err(_) => {
                // Falta de descritores e afins: espera em vez de girar.
                tokio::time::sleep(Duration::from_secs(1)).await;
                continue;
            }
        };
        let app = app.clone();
        tokio::spawn(async move {
            let _vaga = vaga;
            conexao(fluxo, par, app, prazos).await;
        });
    }
}

async fn conexao(fluxo: tokio::net::TcpStream, par: SocketAddr, app: Router, prazos: Prazos) {
    let servico = service_fn(move |pedido: Request<Incoming>| {
        let mut app = app.clone();
        async move {
            let mut pedido = pedido.map(Body::new);
            pedido.extensions_mut().insert(ConnectInfo(par));
            let resposta = async {
                let _ = poll_fn(|cx| Service::<Request<Body>>::poll_ready(&mut app, cx)).await;
                app.call(pedido).await
            };
            Ok::<_, Infallible>(match tokio::time::timeout(prazos.pedido, resposta).await {
                Ok(Ok(r)) => r,
                Err(_) => (StatusCode::REQUEST_TIMEOUT, [("connection", "close")]).into_response(),
            })
        }
    });
    // Erro de conexão não vai para o log: a linha do pedido pode carregar código.
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(prazos.cabecalho)
        .serve_connection(TokioIo::new(fluxo), servico)
        .await;
}
