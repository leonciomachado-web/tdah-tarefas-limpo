//! Histórico e busca: o que já foi feito e as tarefas de qualquer estado que têm a palavra.

use std::time::Duration;

use leptos::html::Input;
use leptos::leptos_dom::helpers::TimeoutHandle;
use wasm_bindgen::{JsCast, JsValue};

use crate::comum::prelude::*;
use crate::comum::tipos::estado;

const PAGINA: usize = 50;
const ESPERA: Duration = Duration::from_millis(250);

#[derive(Clone, PartialEq, Deserialize)]
struct Resposta {
    tasks: Vec<Tarefa>,
}

/// O valor cru (ainda codificado) do `q=` no endereço.
fn termo_cru(endereco: &str) -> Option<&str> {
    endereco.trim_start_matches('?').split('&').find_map(|p| p.strip_prefix("q="))
}

/// `23/12`; de outro ano, `23/12/2025`.
fn dia_curto(dia: &str, hoje: &str) -> String {
    match (dia.get(..4), hoje.get(..4)) {
        (Some(a), Some(b)) if a != b => format!("{}, {a}", texto::dia(dia)),
        _ => texto::dia(dia),
    }
}

fn dia_da_conclusao(t: &Tarefa) -> Option<String> {
    t.completed_at.as_deref().and_then(texto::ms_iso).map(texto::dia_sp)
}

/// O estado por escrito: `Feita em 23/12`, `A fazer`.
fn frase_estado(t: &Tarefa, hoje: &str) -> String {
    match dia_da_conclusao(t).filter(|_| t.status == "done") {
        Some(d) => format!("Done on {}", dia_curto(&d, hoje)),
        None => estado(&t.status).into(),
    }
}

/// Prazo de tarefa feita não "vence": só se informa qual era.
fn frase_prazo(t: &Tarefa, hoje: &str) -> Option<String> {
    let prazo = t.deadline.as_deref().filter(|d| !d.is_empty())?;
    Some(if t.status == "done" {
        format!("Was due {}", dia_curto(prazo, hoje))
    } else {
        texto::prazo(Some(prazo), t.deadline_time.as_deref(), hoje)
    })
}

/// Junta as vizinhas concluídas no mesmo dia. A lista já vem da mais recente para a mais antiga.
fn por_dia(lista: Vec<Tarefa>, hoje: &str) -> Vec<(String, Vec<Tarefa>)> {
    let mut grupos: Vec<(String, Vec<Tarefa>)> = Vec::new();
    for t in lista {
        let rotulo = match dia_da_conclusao(&t) {
            None => "No completion date".into(),
            // De outro ano, o dia da semana não basta: vai a data inteira.
            Some(d) if d.get(..4) != hoje.get(..4) => dia_curto(&d, hoje),
            Some(d) => texto::dia_falado(&d, hoje),
        };
        match grupos.last_mut() {
            Some((r, v)) if *r == rotulo => v.push(t),
            _ => grupos.push((rotulo, vec![t])),
        }
    }
    grupos
}

fn termo_inicial() -> String {
    let endereco = window().location().search().unwrap_or_default();
    let Some(cru) = termo_cru(&endereco) else { return String::new() };
    js_sys::decode_uri_component(&cru.replace('+', " ")).map_or_else(|_| String::new(), |s| String::from(s).trim().into())
}

/// `history.replaceState`: o termo fica no endereço sem encher o "voltar".
fn guardar_no_endereco(termo: &str) {
    let url = if termo.is_empty() {
        "/historico".to_string()
    } else {
        format!("/historico?q={}", String::from(js_sys::encode_uri_component(termo)))
    };
    let Ok(historia) = js_sys::Reflect::get(window().as_ref(), &"history".into()) else { return };
    let Ok(trocar) = js_sys::Reflect::get(&historia, &"replaceState".into()) else { return };
    if let Ok(f) = trocar.dyn_into::<js_sys::Function>() {
        let _ = f.call3(&historia, &JsValue::NULL, &"".into(), &url.into());
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let termo = RwSignal::new(termo_inicial());
    let limite = RwSignal::new(PAGINA);
    let dados = carregar::<Resposta>(move || match termo.get() {
        t if t.is_empty() => "/api/tasks?view=concluidas".into(),
        t => format!("/api/tasks?view=busca&q={}", String::from(js_sys::encode_uri_component(&t))),
    });
    let espera = StoredValue::new(None::<TimeoutHandle>);
    let digitou = move |valor: String| {
        if let Some(h) = espera.get_value() {
            h.clear();
        }
        let depois = move || {
            let novo = valor.trim().to_string();
            if novo != termo.get_untracked() {
                guardar_no_endereco(&novo);
                limite.set(PAGINA);
                termo.set(novo);
            }
        };
        espera.set_value(set_timeout_with_handle(depois, ESPERA).ok());
    };
    let campo = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if campo.get().is_some() {
            request_animation_frame(move || {
                if let Some(i) = campo.get_untracked() {
                    let _ = i.focus();
                }
            });
        }
    });
    let tem_mais = Memo::new(move |_| {
        dados.valor.with(|d| d.as_ref().is_some_and(|d| d.tasks.len() > limite.get()))
    });
    let lista = move || {
        let Some(mut tarefas) = dados.valor.get().map(|d| d.tasks) else {
            return c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> }).into_any();
        };
        let hoje = texto::dia_sp(js_sys::Date::now() as i64);
        let busca = termo.with_untracked(|t| !t.is_empty());
        if tarefas.is_empty() {
            let frase = if busca {
                "No task with that word, open or done."
            } else {
                "Nothing completed yet."
            };
            return view! { <p class="painel">{frase}</p> }.into_any();
        }
        tarefas.truncate(limite.get());
        let itens = |v: Vec<Tarefa>, hoje: &str| v.into_iter().map(|t| item(c, t, hoje)).collect_view();
        if busca {
            view! { <h2>"Search result"</h2><ul class="his-lista">{itens(tarefas, &hoje)}</ul> }.into_any()
        } else {
            por_dia(tarefas, &hoje)
                .into_iter()
                .map(|(dia, v)| view! { <section><h2>{dia}</h2><ul class="his-lista">{itens(v, &hoje)}</ul></section> })
                .collect_view()
                .into_any()
        }
    };
    view! {
        <h1 class="tela">"History"</h1>
        <main class="his">
            <label for="his-busca">"Look for a word in the title or summary, in every task"</label>
            <input id="his-busca" type="search" autocomplete="off" node_ref=campo
                prop:value=termo.get_untracked()
                on:input=move |ev| digitou(event_target_value(&ev))/>
            {lista}
            <Show when=move || tem_mais.get()>
                <div class="acoes">
                    <button type="button" on:click=move |_| limite.update(|l| *l += PAGINA)>"Show more"</button>
                </div>
            </Show>
        </main>
    }
}

fn item(c: Central, t: Tarefa, hoje: &str) -> impl IntoView + use<> {
    let (assunto, acao) = texto::dividir(&t.title);
    let estado = frase_estado(&t, hoje);
    let prazo = frase_prazo(&t, hoje);
    let tempo = t.estimate_min.filter(|m| *m > 0).map(texto::duracao);
    let pasta = t.source_path.clone().filter(|p| !p.is_empty());
    let id = StoredValue::new(t.id);
    view! {
        <li class="his-item">
            <button type="button" class="his-abrir" on:click=move |_| c.abrir_ficha(id.get_value())>{acao}</button>
            <p class="his-detalhes">
                {assunto.map(|a| view! { <span>{a}</span> })}
                {area::etiqueta(&t.workspace)}
                <strong>{estado}</strong>
                {prazo.map(|p| view! { <span>{p}</span> })}
                {tempo.map(|d| view! { <span>{d}</span> })}
            </p>
            <div class="acoes">
                <button type="button" on:click=move |_| c.agir(Pedido::abrir_claude(&id.get_value()), |_| ())>
                    {icone(ICONE_CLAUDE)} "Continue in Claude"
                </button>
                {pasta.map(|p| view! {
                    <button type="button" title=p
                        on:click=move |_| c.agir(Pedido::abrir_pasta(&id.get_value()), |_| ())>
                        {icone(ICONE_PASTA)} "Open the folder"
                    </button>
                })}
            </div>
        </li>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-28";

    fn t(id: &str, status: &str, feita: Option<&str>) -> Tarefa {
        Tarefa { id: id.into(), status: status.into(), completed_at: feita.map(String::from), ..Default::default() }
    }

    #[test]
    fn termo_no_endereco() {
        assert_eq!(termo_cru("?q=pedido%20PF"), Some("pedido%20PF"));
        assert_eq!(termo_cru("?a=1&q=x"), Some("x"));
        assert_eq!(termo_cru(""), None);
        assert_eq!(termo_cru("?qq=1"), None);
    }

    #[test]
    fn estado_e_prazo_por_escrito() {
        let feita = t("a", "done", Some("2026-12-24T02:00:00.000Z"));
        assert_eq!(frase_estado(&feita, HOJE), "Done on Dec 23", "dia de São Paulo");
        assert_eq!(frase_estado(&t("a", "done", None), HOJE), "Done");
        assert_eq!(frase_estado(&t("a", "done", Some("2025-12-30T15:00:00Z")), HOJE), "Done on Dec 30, 2025");
        assert_eq!(frase_estado(&t("a", "todo", None), HOJE), "To do");
        let com = |status: &str| Tarefa { deadline: Some("2026-12-20".into()), ..t("a", status, None) };
        assert_eq!(frase_prazo(&com("done"), HOJE).as_deref(), Some("Was due Dec 20"));
        assert_eq!(frase_prazo(&com("todo"), HOJE).as_deref(), Some("Due Dec 20 (overdue)"));
        assert_eq!(frase_prazo(&t("a", "todo", None), HOJE), None);
    }

    #[test]
    fn concluidas_por_dia() {
        let lista = vec![
            t("a", "done", Some("2026-12-28T12:00:00Z")),
            t("b", "done", Some("2026-12-28T02:00:00Z")),
            t("c", "done", Some("2026-12-27T12:00:00Z")),
            t("d", "done", Some("2025-12-30T12:00:00Z")),
            t("e", "done", None),
        ];
        let grupos: Vec<(String, Vec<String>)> =
            por_dia(lista, HOJE).into_iter().map(|(d, v)| (d, v.into_iter().map(|t| t.id).collect())).collect();
        let g = |d: &str, ids: &[&str]| (d.to_string(), ids.iter().map(|i| i.to_string()).collect::<Vec<_>>());
        assert_eq!(
            grupos,
            [g("Today", &["a"]), g("Yesterday", &["b", "c"]), g("Dec 30, 2025", &["d"]), g("No completion date", &["e"])]
        );
    }
}
