//! Campo para escolher outra tarefa pelo nome (tarefa maior, dependência).

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;

use super::pedidos;
use super::tipos::{Citada, Tarefa};

#[derive(Deserialize)]
struct Achadas {
    tasks: Vec<Tarefa>,
}

const MAXIMO: usize = 8;

/// Letras que mudam o sentido da consulta.
pub fn na_consulta(s: &str) -> String {
    String::from(js_sys::encode_uri_component(s))
}

#[component]
pub fn EscolherTarefa(
    rotulo: &'static str,
    #[prop(into)] escolhida: Signal<Option<Citada>>,
    /// `None` = tirar.
    #[prop(into)] ao_escolher: Callback<Option<Citada>>,
    /// A própria tarefa, que não pode ser escolhida.
    #[prop(optional, into)] menos: Signal<String>,
) -> impl IntoView {
    let achadas = RwSignal::new(Vec::<Citada>::new());
    let texto = RwSignal::new(String::new());
    let ultimo = StoredValue::new(0u32);
    let buscar = move |q: String| {
        texto.set(q.clone());
        ultimo.update_value(|n| *n += 1);
        let n = ultimo.get_value();
        if q.trim().is_empty() {
            achadas.set(vec![]);
            return;
        }
        // Espera parar de digitar.
        set_timeout(
            move || {
                if ultimo.try_get_value() != Some(n) {
                    return;
                }
                spawn_local(async move {
                    let r = pedidos::ler::<Achadas>(&format!("/api/tasks?view=busca&q={}", na_consulta(&q))).await;
                    if ultimo.try_get_value() == Some(n) {
                        let menos = menos.get_untracked();
                        achadas.set(r.map_or(vec![], |a| {
                            a.tasks
                                .into_iter()
                                .filter(|t| t.status != "done" && t.id != menos)
                                .take(MAXIMO)
                                .map(|t| Citada { id: t.id, title: t.title, status: t.status, deadline: t.deadline })
                                .collect()
                        }));
                    }
                });
            },
            Duration::from_millis(250),
        );
    };
    let escolher = move |t: Option<Citada>| {
        texto.set(String::new());
        achadas.set(vec![]);
        ultimo.update_value(|n| *n += 1);
        ao_escolher.run(t);
    };
    view! {
        <div class="escolher">
            <label>{rotulo}
                {move || escolhida.get().map(|t| view! {
                    <span class="escolhida"><strong>{t.title}</strong>
                        <button type="button" on:click=move |_| escolher(None)>"Remove"</button></span>
                })}
                <input type="search" autocomplete="off" placeholder="Type part of the name" prop:value=texto
                    on:input=move |ev| buscar(event_target_value(&ev))/>
            </label>
            <ul>
                {move || achadas.get().into_iter().map(|t| {
                    let nome = t.title.clone();
                    view! { <li><button type="button" on:click=move |_| escolher(Some(t.clone()))>{nome}</button></li> }
                }).collect_view()}
            </ul>
            {move || (!texto.with(String::is_empty) && achadas.with(Vec::is_empty)).then(|| view! { <small>"No open task with that name."</small> })}
        </div>
    }
}
