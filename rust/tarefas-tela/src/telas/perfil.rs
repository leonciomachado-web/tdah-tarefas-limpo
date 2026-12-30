//! Como o app trabalha para você: horário, avisos e o que ajuda.
//!
//! Cada campo grava ao sair dele, com Desfazer; os valores entram por sinal, para recarregar sem
//! tirar o foco.

use crate::comum::prelude::*;

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Horario {
    work_start: String,
    work_end: String,
    lunch_min: i64,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Sobre {
    gatilhos: Option<String>,
    regulacao: Option<String>,
    diagnosticos: Option<String>,
}

/// O que cada aviso faz e quando sai.
const AVISOS: [(&str, &str); 4] = [
    ("Hard deadline", "Only for tasks marked as a hard deadline. More frequent as the deadline gets closer."),
    ("Planned time", "With the timer running, from 8:00 to 22:00: at the end of the planned time and 60 min later. At most 6 a day, without the task's name."),
    ("In the morning", "Asks how the day is. Not sent if the day was already started here."),
    ("At night", "A reminder to wrap up the day. Not sent if the day was already closed."),
];

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let horario = carregar::<Horario>(|| "/api/settings/dia".into());
    let sobre = carregar::<Sobre>(|| "/api/perfil-tdah".into());

    let gravar = move |caminho: &'static str, campo: &'static str, novo: Value, antigo: Value| {
        if novo == antigo {
            return;
        }
        let pedido = move |v: Value| Pedido::patch(caminho, json!({ campo: v }));
        c.agir(pedido(novo), move |_| c.avisar("Saved.", vec![pedido(antigo)]));
    };

    let hora = move |rotulo: &'static str, campo: &'static str, ver: fn(&Horario) -> &String| {
        let valor = Memo::new(move |_| horario.valor.with(|h| h.as_ref().map(|h| ver(h).clone()).unwrap_or_default()));
        view! {
            <label>{rotulo}
                <input type="time" prop:value=valor on:change=move |ev| {
                    let novo = event_target_value(&ev);
                    if !novo.is_empty() {
                        gravar("/api/settings/dia", campo, json!(novo), json!(valor.get_untracked()));
                    }
                }/>
            </label>
        }
    };
    let almoco = Memo::new(move |_| horario.valor.with(|h| h.as_ref().map(|h| h.lunch_min)));

    let mudar_almoco = move |ev: leptos::ev::Event| {
        if let Ok(novo) = event_target_value(&ev).trim().parse::<i64>() {
            gravar("/api/settings/dia", "lunchMin", json!(novo), json!(almoco.get_untracked()));
        }
    };

    let texto = move |rotulo: &'static str, campo: &'static str, ver: fn(&Sobre) -> &Option<String>| {
        let valor = Memo::new(move |_| sobre.valor.with(|s| s.as_ref().and_then(|s| ver(s).clone()).unwrap_or_default()));
        view! {
            <label>{rotulo}
                <textarea rows="4" prop:value=valor on:change=move |ev| {
                    let novo = event_target_value(&ev).trim().to_string();
                    gravar("/api/perfil-tdah", campo, json!(novo), json!(valor.get_untracked()));
                }></textarea>
            </label>
        }
    };

    view! {
        <h1 class="tela">"Profile"</h1>
        <main class="perfil">
            <section class="painel">
                <h2>"Your day"</h2>
                <p>"Used to know how much fits in each day."</p>
                <div class="perfil-horario">
                    {hora("Starts at", "workStart", |h| &h.work_start)}
                    {hora("Ends at", "workEnd", |h| &h.work_end)}
                    <label>"Lunch, in minutes"
                        <input type="number" min="0" max="240" prop:value=move || almoco.get().map_or(String::new(), |m| m.to_string())
                            on:change=mudar_almoco/>
                    </label>
                </div>
            </section>
            <section class="painel">
                <h2>"About you"</h2>
                <p>"Only you and Claude see this."</p>
                {texto("What usually gets you stuck", "gatilhos", |s| &s.gatilhos)}
                {texto("What helps you get back", "regulacao", |s| &s.regulacao)}
                {texto("What else Claude should know", "diagnosticos", |s| &s.diagnosticos)}
            </section>
            <section class="painel">
                <h2>"Notifications"</h2>
                <p>"They can't be turned on or off here yet. They depend on the computer's scheduled routines."</p>
                <dl>
                    {AVISOS.map(|(nome, explica)| view! { <dt>{nome}</dt><dd>{explica}</dd> }).collect_view()}
                </dl>
            </section>
        </main>
    }
}
