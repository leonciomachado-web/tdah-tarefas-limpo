//! Modo foco: só o cartão, e um campo para o que passar pela cabeça não se perder.

use leptos::ev;
use leptos::html::Input;
use leptos::wasm_bindgen::JsCast;

use super::Estado;
use crate::comum::moldura::{guardado, guardar};
use crate::comum::prelude::*;

const CHAVE: &str = "tarefas:foco";

/// A tecla F liga e desliga. Não vale digitando, com atalho do navegador nem com janela aberta.
fn atalho_vale(tecla: &str, modificada: bool, digitando: bool, janela: bool) -> bool {
    tecla.eq_ignore_ascii_case("f") && !modificada && !digitando && !janela
}

fn janela_aberta() -> bool {
    document().query_selector("dialog[open]").ok().flatten().is_some()
}

fn digitando(ev: &web_sys::KeyboardEvent) -> bool {
    ev.target().and_then(|a| a.dyn_into::<web_sys::Element>().ok()).is_some_and(|a| {
        matches!(a.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT") || a.has_attribute("contenteditable")
    })
}

fn marcar(ligado: bool) {
    if let Some(raiz) = document().document_element() {
        let _ = if ligado { raiz.set_attribute("data-foco", "") } else { raiz.remove_attribute("data-foco") };
    }
}

/// Lê o que ficou ligado e liga o teclado. Chamar uma vez, na tela.
pub fn iniciar(e: Estado) {
    e.modo_foco.set(guardado(CHAVE).is_some_and(|v| v == "sim"));
    Effect::new(move |_| {
        let ligado = e.modo_foco.get();
        marcar(ligado);
        guardar(CHAVE, if ligado { "sim" } else { "" });
    });
    let tecla = window_event_listener(ev::keydown, move |ev| {
        if ev.key() == "Escape" && !janela_aberta() {
            if e.parando.with_untracked(Option::is_some) {
                e.parando.set(None);
                e.quer_foco.set_value(true);
            } else {
                e.modo_foco.set(false);
            }
            return;
        }
        let modificada = ev.ctrl_key() || ev.alt_key() || ev.meta_key() || ev.repeat();
        if atalho_vale(&ev.key(), modificada, digitando(&ev), janela_aberta()) {
            ev.prevent_default();
            e.modo_foco.update(|f| *f = !*f);
        }
    });
    on_cleanup(move || {
        tecla.remove();
        marcar(false);
    });
}

/// Embaixo do cartão: o botão e, no modo foco, "Lembrei de outra coisa".
pub fn rodape(e: Estado) -> impl IntoView {
    let campo = NodeRef::<Input>::new();
    let anotar = move || {
        let Some(c) = campo.get_untracked() else { return };
        let texto = c.value().trim().to_string();
        if !texto.is_empty() {
            // Em erro, o texto fica no campo.
            e.c.agir(Pedido::post("/api/capturas", json!({ "texto": texto, "origem": "foco" })), move |_| {
                c.set_value("");
                e.c.avisar("Saved to the inbox.", vec![]);
            });
        }
    };
    view! {
        <div class="ag-rodape">
            <Show when=move || e.modo_foco.get()>
                <div class="ag-lembrei">
                    <label for="ag-lembrei">"I remembered something else"</label>
                    <input id="ag-lembrei" type="text" autocomplete="off" placeholder="Write and press Enter" node_ref=campo
                        on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() { anotar() }/>
                </div>
            </Show>
            <button type="button" class="ag-modo" aria-pressed=move || e.modo_foco.get().to_string()
                on:click=move |_| e.modo_foco.update(|f| *f = !*f)>
                {move || if e.modo_foco.get() { "Leave focus mode (Esc)" } else { "Focus mode (F key)" }}
            </button>
        </div>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_tecla_f_tem_trava() {
        assert!(atalho_vale("f", false, false, false) && atalho_vale("F", false, false, false));
        assert!(!atalho_vale("g", false, false, false));
        assert!(!atalho_vale("f", true, false, false), "Ctrl+F é do navegador");
        assert!(!atalho_vale("f", false, true, false), "digitando");
        assert!(!atalho_vale("f", false, false, true), "janela aberta");
    }
}
