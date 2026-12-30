//! O topo igual em todas as telas, os avisos e as duas janelas (ficha e tarefa nova).

use leptos::{ev, html};
use leptos::prelude::*;
use serde::Deserialize;
use serde_json::json;

use super::anotar::Anotar;
use super::central::Central;
use super::dados::carregar;
use super::ficha::Ficha;
use super::nova::Nova;
use super::pedidos::{self, Pedido};

const NIVEIS: [f64; 5] = [0.85, 1.0, 1.15, 1.3, 1.5];
const CHAVE_ZOOM: &str = "tarefas:nivelZoom";
const CHAVE_TEMA: &str = "tarefas:tema";

const MENU: [(&str, &str, &str); 11] = [
    ("comecar", "/comecar", "Start the day"),
    ("fechar", "/fechar", "Close the day"),
    ("caixa", "/caixa", "Inbox"),
    ("pastas", "/pastas", "Folders"),
    ("historico", "/historico", "History"),
    ("metricas", "/metricas", "Metrics"),
    ("roadmap", "/roadmap", "Goals"),
    ("email", "/email", "E-mail"),
    ("sessoes", "/sessoes", "Sessions"),
    ("orquestrador", "/orquestrador", "Orchestrator"),
    ("perfil", "/perfil", "Profile"),
];

pub fn guardado(chave: &str) -> Option<String> {
    window().local_storage().ok().flatten()?.get_item(chave).ok().flatten()
}

pub fn guardar(chave: &str, valor: &str) {
    if let Ok(Some(g)) = window().local_storage() {
        let _ = g.set_item(chave, valor);
    }
}

#[derive(Clone, PartialEq, Deserialize)]
struct Pendentes {
    total: usize,
}

/// Erro e aviso com Desfazer. Aparece também dentro das janelas, que cobrem a página.
#[component]
pub fn Avisos() -> impl IntoView {
    let c = Central::usar();
    view! {
        <div role="alert">
            {move || c.erro.get().map(|m| view! {
                <p class="faixa erro">
                    <span>{m}</span>
                    <button type="button" on:click=move |_| { c.erro.set(None); c.recarregar(); }>"Try again"</button>
                </p>
            })}
        </div>
        <div role="status">
            {move || c.aviso.get().map(|a| view! {
                <p class="faixa">
                    <span>{a.texto}</span>
                    {(!a.desfazer.is_empty()).then(|| view! {
                        <button type="button" on:click=move |_| c.desfazer()>"Undo"</button>
                    })}
                    <button type="button" on:click=move |_| c.aviso.set(None)>"Close"</button>
                </p>
            })}
        </div>
    }
}

fn aplicar_letra(nivel: usize) {
    if let Some(raiz) = document().get_element_by_id("app") {
        let _ = raiz.set_attribute("style", &format!("zoom:{}", NIVEIS[nivel]));
    }
}

#[component]
fn Aparencia() -> impl IntoView {
    let nivel = RwSignal::new(guardado(CHAVE_ZOOM).and_then(|v| v.parse().ok()).filter(|n| *n < NIVEIS.len()).unwrap_or(1));
    Effect::new(move |_| aplicar_letra(nivel.get()));
    let mudar = move |para: usize| {
        nivel.set(para);
        guardar(CHAVE_ZOOM, &para.to_string());
    };
    let escuro = RwSignal::new(guardado(CHAVE_TEMA).as_deref() == Some("escuro"));
    let trocar_tema = move |_| {
        let novo = !escuro.get_untracked();
        escuro.set(novo);
        guardar(CHAVE_TEMA, if novo { "escuro" } else { "claro" });
        if let Some(html) = document().document_element() {
            let _ = if novo { html.set_attribute("data-tema", "escuro") } else { html.remove_attribute("data-tema") };
        }
    };
    view! {
        <div class="grupo">
            <button type="button" on:click=trocar_tema>{move || if escuro.get() { "Use light theme" } else { "Use dark theme" }}</button>
            <button type="button" disabled=move || nivel.get() == 0 on:click=move |_| mudar(nivel.get_untracked().saturating_sub(1))>
                "Smaller text"
            </button>
            <button type="button" disabled=move || nivel.get() + 1 == NIVEIS.len()
                on:click=move |_| mudar((nivel.get_untracked() + 1).min(NIVEIS.len() - 1))>"Larger text"</button>
        </div>
    }
}

/// Endereço .ics da agenda externa. Lido só quando o menu abre.
#[component]
fn AgendaExterna() -> impl IntoView {
    let c = Central::usar();
    let campo = NodeRef::<html::Input>::new();
    #[derive(Deserialize)]
    struct Ics {
        url: Option<String>,
    }
    leptos::task::spawn_local(async move {
        match pedidos::ler::<Ics>("/api/settings/ics").await {
            Ok(i) => {
                if let Some(x) = campo.get_untracked() {
                    x.set_value(&i.url.unwrap_or_default());
                }
            }
            Err(e) => c.erro.set(Some(e)),
        }
    });
    view! {
        <form class="grupo" on:submit=move |ev| {
            ev.prevent_default();
            if let Some(x) = campo.get_untracked() {
                c.agir(Pedido::put("/api/settings/ics", json!({ "url": x.value().trim() })), move |_| {
                    c.avisar("External calendar saved.", vec![]);
                });
            }
        }>
            <label for="ics">"Calendar .ics address:"</label>
            <input id="ics" type="url" autocomplete="off" node_ref=campo/>
            <button type="submit">"Save"</button>
        </form>
    }
}

#[component]
pub fn Moldura(atual: &'static str, children: Children) -> impl IntoView {
    let c = Central::usar();
    let pendentes = carregar::<Pendentes>(|| "/api/decidir?resumo=1".into());
    let no_menu = MENU.iter().any(|(id, _, _)| *id == atual);
    let aberto = RwSignal::new(false);
    let botao = NodeRef::<html::Button>::new();
    let esc = window_event_listener(ev::keydown, move |ev| {
        if ev.key() == "Escape" && aberto.get_untracked() {
            aberto.set(false);
            if let Some(b) = botao.get_untracked() {
                let _ = b.focus();
            }
        }
    });
    on_cleanup(move || esc.remove());
    let link = move |id: &'static str, href: &'static str| {
        view! { <a href=href aria-current=(id == atual).then_some("page")>{
            move || match (id, pendentes.valor.get()) {
                ("agora", _) => "Now".to_string(),
                ("semana", _) => "Week".to_string(),
                (_, Some(p)) if p.total > 0 => format!("Decide ({})", p.total),
                _ => "Decide".to_string(),
            }
        }</a> }
    };
    view! {
        <header class="topo">
            <span class="marca">"Tarefas"</span>
            <nav aria-label="Screens">
                {link("agora", "/agora")}
                {link("semana", "/semana")}
                {link("decidir", "/decidir")}
            </nav>
            <div class="caixa-menu">
                <button type="button" class="aba" class:ativa=no_menu aria-expanded=move || aberto.get().to_string()
                    aria-controls="menu" node_ref=botao on:click=move |_| aberto.update(|a| *a = !*a)>
                    <svg viewBox="0 0 20 20" width="20" height="20" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true">
                        <path d="M3 5h14M3 10h14M3 15h14"/>
                    </svg>
                    "Menu"
                </button>
                <Show when=move || aberto.get()>
                    <div class="fora" on:click=move |_| aberto.set(false)></div>
                    <div class="menu" id="menu">
                        <nav aria-label="Other screens">
                            {MENU.iter().map(|(id, href, nome)| view! {
                                <a href=*href aria-current=(*id == atual).then_some("page")>{*nome}</a>
                            }).collect_view()}
                            <a href="/agenda-antiga">"Old agenda"</a>
                        </nav>
                        <Aparencia/>
                        <details><summary>"External calendar"</summary><AgendaExterna/></details>
                    </div>
                </Show>
            </div>
            <Anotar/>
            <button type="button" class="nova" on:click=move |_| c.nova.set(true)>"New task"</button>
        </header>
        <Avisos/>
        {children()}
        <Ficha/>
        <Nova/>
    }
}

/// Aplica o tamanho de letra salvo, mesmo com o menu fechado.
pub fn letra_salva() {
    aplicar_letra(guardado(CHAVE_ZOOM).and_then(|v| v.parse().ok()).filter(|n| *n < NIVEIS.len()).unwrap_or(1));
}
