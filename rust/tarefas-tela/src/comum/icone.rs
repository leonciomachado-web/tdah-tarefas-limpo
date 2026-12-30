use leptos::prelude::*;

// Os mesmos desenhos de `IconePasta.tsx` e `IconeTerminal.tsx`.
pub const ICONE_PASTA: &str =
    "M1.5 3.5a1 1 0 0 1 1-1h3.2l1.2 1.5H13.5a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1h-11a1 1 0 0 1-1-1v-8.5Z";
pub const ICONE_CLAUDE: &str = "M2 3.5h12a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H2a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1ZM4 6.3 6.2 8 4 9.7M8.2 10.3h3.6";

pub fn icone(desenho: &'static str) -> impl IntoView {
    view! {
        <svg width="22" height="22" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"
            stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d=desenho></path></svg>
    }
}
