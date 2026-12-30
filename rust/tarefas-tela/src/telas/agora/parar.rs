//! "Parar": guarda, se a pessoa quiser, onde parou e por onde volta.

use leptos::html::Input;

use super::{Estado, Item, nome};
use crate::comum::prelude::*;

/// O formulário no lugar dos botões do cartão.
pub fn formulario(e: Estado, t: Item) -> impl IntoView {
    let parei = NodeRef::<Input>::new();
    let volto = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if let Some(c) = parei.get() {
            let _ = c.focus();
        }
    });
    let antes = (t.foco.onde_parei.clone().unwrap_or_default(), t.foco.proximo_passo.clone().unwrap_or_default());
    let item = StoredValue::new(t);
    let valor = |c: NodeRef<Input>| c.get_untracked().map(|c| c.value()).unwrap_or_default();
    view! {
        <form class="ag-parar" aria-label="Stop the timer" on:submit=move |ev| {
            ev.prevent_default();
            let notas = json!({ "ondeParei": valor(parei), "proximoPasso": valor(volto) });
            parar(e, item.get_value(), Some(notas));
        }>
            <label for="ag-parei">"Stopped at"</label>
            <input id="ag-parei" type="text" autocomplete="off" maxlength="1000" value=antes.0 node_ref=parei/>
            <label for="ag-volto">"I'll pick up at"</label>
            <input id="ag-volto" type="text" autocomplete="off" maxlength="280" value=antes.1 node_ref=volto/>
            <button type="submit">"Save and stop"</button>
            <button type="button" on:click=move |_| parar(e, item.get_value(), None)>"Just stop"</button>
            <button type="button" on:click=move |_| e.parando.set(None)>"Keep it running"</button>
        </form>
    }
}

fn parar(e: Estado, t: Item, notas: Option<Value>) {
    let escreveu = notas.as_ref().is_some_and(|n| {
        n.as_object().is_some_and(|n| n.values().any(|v| v.as_str().is_some_and(|v| !v.trim().is_empty())))
    });
    let mut corpo = notas.unwrap_or_else(|| json!({}));
    corpo["taskId"] = json!(t.id);
    e.c.agir(Pedido::post("/api/agora/parar", corpo), move |r| {
        e.quer_foco.set_value(true);
        e.parando.set(None);
        e.esquecer_passo(&t.id);
        let volta = desfazer(&t.id, &r);
        let guardou = if escreveu { " What you wrote was saved." } else { "" };
        e.avisar(format!("Timer stopped on: {}.{guardou}", nome(&t)), &t.id, volta);
    });
}

/// Religa o contador (se algum parou) e devolve o texto de antes (se algum foi gravado).
fn desfazer(id: &str, resposta: &Value) -> Vec<Pedido> {
    let mut v = Vec::new();
    if resposta["parou"] == true {
        v.push(Pedido::post("/api/agora/comecar", json!({ "taskId": id })));
    }
    if resposta["antes"].is_object() {
        v.push(Pedido::foco(id, resposta["antes"].clone()));
    }
    v
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn desfazer_religa_e_devolve_o_texto() {
        let v = desfazer("a", &json!({ "parou": true, "antes": { "ondeParei": null } }));
        assert_eq!(v[0].caminho, "/api/agora/comecar");
        assert_eq!((v[1].caminho.as_str(), &v[1].corpo), ("/api/foco/a", &json!({ "ondeParei": null })));
        assert!(desfazer("a", &json!({ "parou": false })).is_empty(), "clique repetido não tem o que desfazer");
    }
}
