//! Telas do Tarefas, em Rust (Leptos), rodando no navegador como WebAssembly.
//!
//! Um programa só atende todas as telas: `telas::escolher` olha o endereço. Cada link recarrega a
//! página (menos de 0,1 s). Quais endereços o servidor entrega para cá está em `telas.txt`, na pasta
//! instalada (`rust/app/src/estatico.rs`).
//!
//! Compilar: `cargo leptos build --release --frontend-only` nesta pasta; sai em `target/site`, que
//! vira a pasta `tela-agora` ao lado do `server.exe`. Testar as regras: `cargo test`.

mod comum;
mod telas;

use leptos::prelude::*;
use leptos::wasm_bindgen::JsCast;

#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn iniciar() {
    console_error_panic_hook::set_once();
    let Some(raiz) = document().get_element_by_id("app") else { return };
    raiz.set_inner_html("");
    let caminho = window().location().pathname().unwrap_or_default();
    comum::moldura::letra_salva();
    leptos::mount::mount_to(raiz.unchecked_into(), move || telas::escolher(&caminho)).forget();
}
