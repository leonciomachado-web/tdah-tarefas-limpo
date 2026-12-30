//! Uma tela por endereço.

use leptos::prelude::*;

use crate::comum::central::Central;
use crate::comum::moldura::Moldura;

mod agora;
mod caixa;
mod decidir;
mod dia;
mod email;
mod historico;
mod metricas;
mod objetivos;
mod orquestrador;
mod pastas;
mod perfil;
mod semana;
mod sessoes;

pub fn escolher(caminho: &str) -> AnyView {
    Central::criar();
    let partes: Vec<&str> = caminho.trim_matches('/').split('/').collect();
    match partes.as_slice() {
        ["semana"] => na_moldura("semana", "Week", semana::Tela),
        ["decidir"] => na_moldura("decidir", "Decide", decidir::Tela),
        ["historico"] => na_moldura("historico", "History", historico::Tela),
        ["metricas"] => na_moldura("metricas", "Metrics", metricas::Tela),
        ["roadmap" | "objetivos"] => na_moldura("roadmap", "Goals", objetivos::Tela),
        ["objetivos", raiz] => {
            let raiz = raiz.to_string();
            na_moldura("metricas", "Steps of the case", move || view! { <objetivos::Etapas raiz=raiz.clone()/> })
        }
        ["caixa"] => na_moldura("caixa", "Inbox", caixa::Tela),
        ["pastas"] => na_moldura("pastas", "Folders", pastas::Tela),
        ["comecar"] => na_moldura("comecar", "Start the day", dia::Comecar),
        ["fechar"] => na_moldura("fechar", "Close the day", dia::Fechar),
        ["perfil"] => na_moldura("perfil", "Profile", perfil::Tela),
        ["email"] => na_moldura("email", "E-mail", email::Tela),
        ["sessoes"] => na_moldura("sessoes", "Sessions", sessoes::Tela),
        ["orquestrador"] => na_moldura("orquestrador", "Orchestrator", orquestrador::Tela),
        _ => na_moldura("agora", "Now", agora::Tela),
    }
}

fn na_moldura<V: IntoView + 'static>(atual: &'static str, nome: &'static str, tela: impl Fn() -> V + Send + 'static) -> AnyView {
    document().set_title(&format!("{nome} | Tarefas"));
    view! { <Moldura atual=atual>{tela()}</Moldura> }.into_any()
}
