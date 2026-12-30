//! As áreas (`lib/config.ts`). A cor vem do CSS (`.area-<id>`); o nome vai sempre junto.

use leptos::prelude::*;

pub const AREAS: [(&str, &str); 6] = [
    ("financas", "Finance"),
    ("atelier", "Studio"),
    ("musica", "Music"),
    ("produtos", "Products"),
    ("comercial", "Sales"),
    ("pessoal", "Personal"),
];

/// Pasta que não é área do app ("_segundo-cerebro") sai legível: "Segundo cerebro".
pub fn nome(id: &str) -> String {
    if let Some((_, n)) = AREAS.iter().find(|(i, _)| *i == id) {
        return n.to_string();
    }
    let limpo = id.trim_start_matches('_').replace('-', " ");
    let mut letras = limpo.chars();
    letras.next().map_or(id.to_string(), |p| p.to_uppercase().chain(letras).collect())
}

/// Etiqueta com a cor e o nome da área.
pub fn etiqueta(id: &str) -> impl IntoView + use<> {
    view! { <span class=format!("area area-{id}")>{nome(id)}</span> }
}

/// As `<option>` de um `<select>` de área.
pub fn opcoes() -> impl IntoView {
    AREAS.iter().map(|(id, nome)| view! { <option value=*id>{*nome}</option> }).collect_view()
}

#[cfg(test)]
mod testes {
    use super::nome;

    #[test]
    fn nomes() {
        assert_eq!((nome("financas"), nome("_segundo-cerebro"), nome("docs")), ("Finance".into(), "Segundo cerebro".into(), "Docs".into()));
        assert_eq!(nome(""), "");
    }
}
