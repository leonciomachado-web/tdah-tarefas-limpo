//! O que cada botão faz, em frases visíveis (nada só ao passar o mouse).

use leptos::prelude::*;

/// Nome do botão, como está na tela, e o que ele faz.
pub type Botao = (&'static str, &'static str);

pub const COMECAR: Botao = ("Start", "Starts the timer for this task. If another one was running, it stops.");
pub const FEITO: Botao = ("Done", "Completes the task. If it repeats, only today's is completed.");
pub const PARAR: Botao = ("Stop", "Stops the timer and asks where you stopped. The task stays open.");
pub const TRAVEI: Botao = ("I'm stuck", "Asks what is in the way and suggests a first step of 5 minutes.");
pub const AGORA_NAO: Botao =
    ("Not now, show another", "Moves this one to the end of the list and shows the next. The day and the due date don't change.");
pub const AMANHA: Botao = ("Leave for tomorrow", "Moves the planned day to tomorrow. The due date doesn't change.");
pub const FICHA: Botao = ("See the details", "Opens every field of the task, to view or change.");
pub const CONTINUAR: Botao = (
    "Continue in Claude",
    "Opens a Claude conversation on this computer, now, with the title, the summary and where you stopped. If this task's conversation is already open, it brings that window to the front. Either way the timer starts: no need to press \"Start\" first.",
);
pub const PASSAR: Botao = (
    "Leave for Claude to do later",
    "Takes the task out of your list and puts it in \"Claude can do\". Nothing starts now: when you ask Claude to \"do today's tasks\", it begins with that list, after what is due that day. To do it now, use \"Continue in Claude\". The task stays in your list while its timer is running, or if its hard deadline is today or has passed.",
);
pub const PASTA: Botao = ("Open the folder", "Opens the task's folder in this computer's File Explorer.");
pub const VINCULAR: Botao = ("Link a folder", "Saves the address of the task's folder. Optional.");

/// Recolhido: só ocupa uma linha até a pessoa querer ler.
pub fn botoes(quais: Vec<Botao>) -> impl IntoView {
    let linhas = quais.into_iter().map(|(nome, faz)| view! { <dt>{nome}</dt><dd>{faz}</dd> }).collect_view();
    view! {
        <details class="ajuda">
            <summary>"What each button does"</summary>
            <dl>{linhas}</dl>
        </details>
    }
}
