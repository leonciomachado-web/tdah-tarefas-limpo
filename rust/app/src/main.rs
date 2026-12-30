mod estatico;
mod original;
mod sem_node;
mod units;

use std::net::SocketAddr;

use axum::serve::ListenerExt;
use original::shutdown_signal;

#[tokio::main]
async fn main() {
    original::report_fallbacks();
    let original = original::Original::start().await;
    // `restaurar_allow` por fora do roteador gerado pelo `wire` (ver original.rs).
    // `Router::layer` entraria por dentro de cada `MethodRouter`, antes do `allow`
    // que ele põe; como `fallback_service`, a camada vê a resposta já pronta.
    let app = axum::Router::new()
        .fallback_service(units::router().with_state(original.clone()))
        // Caminho com `%` malformado: o Next decide (página de 400), nunca a rota em Rust.
        .layer(axum::middleware::from_fn_with_state(original.clone(), original::desviar_malformado))
        // F6: com TAREFAS_ESTATICO, as paginas saem do export e nao do Node.
        .layer(axum::middleware::from_fn_with_state(estatico::Estatico::do_ambiente(), estatico::servir))
        .layer(axum::middleware::map_response(original::restaurar_allow));
    let port = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    // Só loopback: atrás deste proxy o Node vê todo pedido como 127.0.0.1, e a
    // regra "só /api/feed.ics na LAN" do server.mjs deixaria de valer. Por isso
    // TAREFAS_LISTEN_LAN=1 não é suportado com o Rust na frente (lista D5).
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))
        .await
        .expect("binding the port");
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    tarefas_api::aquecer();
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("serving");
    original.stop();
}
