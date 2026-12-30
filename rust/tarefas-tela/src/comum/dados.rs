//! Leitura de dados do servidor, sempre do mesmo jeito: ao abrir, depois de cada gravação, ao voltar
//! para a janela e, se pedido, de tempos em tempos (só com a janela visível).

use std::time::Duration;

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::de::DeserializeOwned;

use super::central::Central;
use super::pedidos;

pub struct Dados<T: Send + Sync + 'static> {
    /// `None` até a primeira resposta.
    pub valor: RwSignal<Option<T>>,
}

impl<T: Send + Sync + 'static> Clone for Dados<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: Send + Sync + 'static> Copy for Dados<T> {}

/// Mostra o conteúdo quando houver dados e "Carregando..." antes disso (o erro já aparece no topo).
/// O conteúdo é refeito a cada mudança dos dados; use `Memo` para o que tem foco ou campo.
impl<T: Clone + PartialEq + Send + Sync + 'static> Dados<T> {
    pub fn mostrar<V: IntoView + 'static>(self, f: impl Fn(T) -> V + Send + Sync + 'static) -> impl IntoView {
        let c = Central::usar();
        move || match self.valor.get() {
            Some(v) => f(v).into_any(),
            None if c.erro.with(Option::is_none) => view! { <p class="espera">"Loading..."</p> }.into_any(),
            None => ().into_any(),
        }
    }
}

/// `caminho` pode ler sinais: mudou, carrega de novo.
pub fn carregar<T>(caminho: impl Fn() -> String + Send + Sync + 'static) -> Dados<T>
where
    T: DeserializeOwned + PartialEq + Send + Sync + 'static,
{
    montar(caminho, None)
}

pub fn carregar_a_cada<T>(cada: Duration, caminho: impl Fn() -> String + Send + Sync + 'static) -> Dados<T>
where
    T: DeserializeOwned + PartialEq + Send + Sync + 'static,
{
    montar(caminho, Some(cada))
}

fn montar<T>(caminho: impl Fn() -> String + Send + Sync + 'static, cada: Option<Duration>) -> Dados<T>
where
    T: DeserializeOwned + PartialEq + Send + Sync + 'static,
{
    let c = Central::usar();
    let valor = RwSignal::new(None::<T>);
    let caminho = Memo::new(move |_| caminho());
    // Número do último pedido: resposta de pedido antigo é descartada.
    let ultimo = StoredValue::new(0u32);
    let ler = move || {
        ultimo.update_value(|n| *n += 1);
        let n = ultimo.get_value();
        let caminho = caminho.get_untracked();
        spawn_local(async move {
            let r = pedidos::ler::<T>(&caminho).await;
            if ultimo.try_get_value() != Some(n) {
                return;
            }
            match r {
                // Igual ao que já está na tela: não refaz nada.
                Ok(v) if valor.with_untracked(|a| a.as_ref() == Some(&v)) => {}
                Ok(v) => valor.set(Some(v)),
                Err(e) => c.erro.set(Some(e)),
            }
        });
    };
    Effect::new(move |_| {
        caminho.track();
        c.versao.track();
        ler();
    });
    let foco = window_event_listener(ev::focus, move |_| ler());
    on_cleanup(move || foco.remove());
    if let Some(cada) = cada {
        let visivel = || document().visibility_state() == web_sys::VisibilityState::Visible;
        if let Ok(h) = set_interval_with_handle(move || if visivel() { ler() }, cada) {
            on_cleanup(move || h.clear());
        }
    }
    Dados { valor }
}
