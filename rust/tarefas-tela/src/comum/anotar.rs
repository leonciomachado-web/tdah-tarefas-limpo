//! "Anotar": guarda uma ideia solta em segundos, de qualquer tela, sem prazo nem resumo.
//! O botão fica no topo, a tecla N abre de qualquer lugar e o que não foi enviado fica guardado
//! neste computador.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;
use leptos::{ev, web_sys};
use serde::Deserialize;
use serde_json::json;

use super::central::Central;
use super::dados::carregar;
use super::icone::icone;
use super::moldura::{guardado, guardar};
use super::pedidos::Pedido;

const CHAVE: &str = "tarefas:anotar";
const LAPIS: &str = "M10.5 2.5 13.5 5.5 5.5 13.5 2 14l.5-3.5ZM9 4l3 3";

/// A tecla é um atalho de verdade? Não quando se está escrevendo, com Ctrl, Alt ou Meta, segurando a
/// tecla, dentro da caixinha do Anotar ou com uma janela aberta.
pub fn tecla_solta(ev: &web_sys::KeyboardEvent) -> bool {
    if ev.ctrl_key() || ev.alt_key() || ev.meta_key() || ev.repeat() || ev.default_prevented() || janela_aberta() {
        return false;
    }
    let Some(alvo) = ev.target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return true };
    let escrevendo = matches!(alvo.tag_name().as_str(), "INPUT" | "TEXTAREA" | "SELECT")
        || alvo.dyn_ref::<web_sys::HtmlElement>().is_some_and(|e| e.is_content_editable());
    !escrevendo && alvo.closest(".an-caixa").ok().flatten().is_none()
}

fn janela_aberta() -> bool {
    document().query_selector("dialog[open]").ok().flatten().is_some()
}

#[derive(Clone, PartialEq, Deserialize)]
struct Contagem {
    total: usize,
}

#[component]
pub fn Anotar() -> impl IntoView {
    let pendentes = carregar::<Contagem>(|| "/api/capturas".into()).valor;
    let aberto = RwSignal::new(false);
    let botao = NodeRef::<html::Button>::new();
    let campo = NodeRef::<html::Textarea>::new();
    // Onde o foco estava, para voltar lá ao fechar.
    let antes = StoredValue::new_local(None::<web_sys::HtmlElement>);
    let abrir = move || {
        if aberto.get_untracked() {
            if let Some(c) = campo.get_untracked() {
                let _ = c.focus();
            }
            return;
        }
        antes.set_value(document().active_element().and_then(|e| e.dyn_into().ok()));
        aberto.set(true);
    };
    let fechar = move || {
        aberto.set(false);
        match antes.get_value().filter(|e| e.is_connected() && e.tag_name() != "BODY") {
            Some(e) => {
                let _ = e.focus();
            }
            None => {
                if let Some(b) = botao.get_untracked() {
                    let _ = b.focus();
                }
            }
        }
    };
    let teclas = window_event_listener(ev::keydown, move |ev| {
        if ev.key() == "Escape" && aberto.get_untracked() && !janela_aberta() {
            ev.prevent_default();
            fechar();
        } else if ev.key().eq_ignore_ascii_case("n") && tecla_solta(&ev) {
            // Sem isto, o próprio "n" cairia no campo.
            ev.prevent_default();
            // No modo foco o topo some; o campo do rodapé faz o mesmo papel.
            match document().get_element_by_id("ag-lembrei").and_then(|c| c.dyn_into::<web_sys::HtmlElement>().ok()) {
                Some(c) => {
                    let _ = c.focus();
                }
                None => abrir(),
            }
        }
    });
    on_cleanup(move || teclas.remove());
    view! {
        <div class="an">
            <button type="button" class="aba an-botao" node_ref=botao aria-expanded=move || aberto.get().to_string()
                aria-keyshortcuts="N" on:click=move |_| if aberto.get_untracked() { fechar() } else { abrir() }>
                {icone(LAPIS)}
                {move || match pendentes.get() {
                    Some(p) if p.total > 0 => format!("Note ({})", p.total),
                    _ => "Note".to_string(),
                }}
            </button>
            <Show when=move || aberto.get()>
                <div class="an-caixa" role="group" aria-label="Note">
                    <Campo campo=campo focar=true/>
                    <p class="an-pe">
                        <a href="/caixa">"See the inbox"</a>
                        <button type="button" on:click=move |_| fechar()>"Close"</button>
                    </p>
                </div>
            </Show>
        </div>
    }
}

/// O campo de anotar: Enter guarda e deixa pronto para a próxima; Shift+Enter quebra a linha.
#[component]
pub fn Campo(#[prop(optional)] campo: NodeRef<html::Textarea>, #[prop(optional)] focar: bool) -> impl IntoView {
    let c = Central::usar();
    let texto = RwSignal::new(guardado(CHAVE).unwrap_or_default());
    let separar = RwSignal::new(false);
    let enviando = RwSignal::new(false);
    let falha = RwSignal::new(None::<String>);
    // O que acabou de ser guardado: os ids e o texto, para o Desfazer.
    let guardada = RwSignal::new(None::<(Vec<String>, String)>);
    let varias = move || texto.with(|t| t.trim().contains('\n'));
    if focar {
        Effect::new(move |_| {
            if let Some(x) = campo.get() {
                request_animation_frame(move || {
                    let _ = x.focus();
                });
            }
        });
    }
    let escrever = move |t: String| {
        guardar(CHAVE, &t);
        texto.set(t);
    };
    let enviar = move || {
        let enviado = texto.get_untracked();
        if enviado.trim().is_empty() || enviando.get_untracked() {
            return;
        }
        enviando.set(true);
        falha.set(None);
        guardada.set(None);
        let corpo = json!({ "texto": enviado, "separar": separar.get_untracked() && enviado.trim().contains('\n') });
        spawn_local(async move {
            // `try_`: a caixinha pode ter sido fechada enquanto o pedido ia.
            match Pedido::post("/api/capturas", corpo).enviar().await {
                Ok(r) => {
                    if guardado(CHAVE).as_deref() == Some(enviado.as_str()) {
                        guardar(CHAVE, "");
                    }
                    let ids = r["capturas"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(String::from));
                    let _ = guardada.try_set(Some((ids.collect(), enviado)));
                    let _ = texto.try_set(String::new());
                    let _ = separar.try_set(false);
                    c.recarregar();
                }
                Err(e) => {
                    let _ = falha.try_set(Some(e));
                }
            }
            let _ = enviando.try_set(false);
        });
    };
    let desfazer = move || {
        let Some((ids, antes)) = guardada.get_untracked() else { return };
        guardada.set(None);
        spawn_local(async move {
            for id in ids {
                if let Err(e) = Pedido::patch(format!("/api/capturas/{id}"), json!({ "estado": "descartada" })).enviar().await {
                    let _ = falha.try_set(Some(e));
                }
            }
            if texto.try_with_untracked(String::is_empty) == Some(true) {
                guardar(CHAVE, &antes);
                let _ = texto.try_set(antes);
            }
            c.recarregar();
        });
    };
    view! {
        <form class="an-form" on:submit=move |ev| { ev.prevent_default(); enviar(); }>
            <label>"What crossed your mind?"
                <textarea rows="3" node_ref=campo readonly=move || enviando.get()
                    prop:value=move || texto.get()
                    on:input=move |ev| { guardada.set(None); escrever(event_target_value(&ev)); }
                    on:keydown=move |ev| if ev.key() == "Enter" && !ev.shift_key() && !ev.is_composing() {
                        ev.prevent_default();
                        enviar();
                    }></textarea>
            </label>
            <Show when=varias>
                <label class="an-linhas"><input type="checkbox" prop:checked=move || separar.get()
                    on:change=move |ev| separar.set(event_target_checked(&ev))/>" One per line"</label>
            </Show>
            {move || falha.get().map(|m| view! { <p class="falta" role="alert">{m}</p> })}
            <div class="an-acoes">
                <button type="submit" class="an-guardar" aria-busy=move || enviando.get().to_string()>"Save"</button>
                <span role="status">{move || guardada.with(Option::is_some).then_some("Saved.")}</span>
                <Show when=move || guardada.with(Option::is_some)>
                    <button type="button" class="an-desfazer" on:click=move |_| desfazer()>"Undo"</button>
                </Show>
            </div>
        </form>
    }
}
