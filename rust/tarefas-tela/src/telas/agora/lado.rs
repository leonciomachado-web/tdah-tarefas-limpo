//! O lado: um convite por vez, os filtros desta janela, o resto do dia e o que o Claude pode fazer.

use super::{Agora, Estado, Item, linha};
use crate::comum::prelude::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Filtro {
    /// "Tenho N min".
    pub limite: Option<i64>,
    pub pouca_energia: bool,
}

/// O que o filtro precisa saber de cada item da fila.
pub struct Peso {
    pub minutos: Option<i64>,
    /// Prazo de fora ou fatal no dia: nunca some.
    pub urgente: bool,
    /// Correndo ou escolhida com um toque: fica na frente.
    pub fixa: bool,
}

/// As posições que ficam, na nova ordem, e se alguma coube no tempo (sem caber nenhuma, nada é escondido).
pub fn filtrar(itens: &[Peso], f: Filtro) -> (Vec<usize>, bool) {
    let cabe = |p: &Peso, teto: i64| p.minutos.is_some_and(|m| m <= teto);
    let coube = f.limite.is_none_or(|teto| itens.iter().any(|p| cabe(p, teto)));
    let grupo = |p: &Peso| match f.limite.filter(|_| coube) {
        _ if p.fixa => Some(0),
        None => Some(1),
        Some(teto) if cabe(p, teto) => Some(1),
        _ if p.urgente => Some(2),
        _ => p.minutos.is_none().then_some(3),
    };
    let mut v: Vec<(u8, i64, usize)> = itens
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let curta = if f.pouca_energia && !p.fixa { p.minutos.unwrap_or(i64::MAX) } else { 0 };
            grupo(p).map(|g| (g, curta, i))
        })
        .collect();
    v.sort_unstable();
    (v.into_iter().map(|(_, _, i)| i).collect(), coube)
}

pub fn pesos(fila: &[Item], hoje: &str, correndo: Option<&str>, puxada: Option<&str>) -> Vec<Peso> {
    fila.iter()
        .map(|t| Peso {
            minutos: t.estimate_min.filter(|m| *m > 0),
            urgente: t.urgente(hoje),
            fixa: correndo == Some(t.id.as_str()) || puxada == Some(t.id.as_str()),
        })
        .collect()
}

/// A única linha do alto: a primeira que valer.
fn convite(dias_fora: i64, comecou: bool, fechou: bool, capturas: usize, hora: &str) -> Option<(&'static str, String)> {
    if !comecou && (dias_fora >= 2 || (!fechou && hora < "15:00")) {
        Some(("/comecar", "Start the day".into()))
    } else if hora >= "17:30" && comecou && !fechou {
        Some(("/fechar", "Close the day".into()))
    } else {
        (capturas > 0).then(|| ("/caixa", texto::contar(capturas, "note in the inbox", "notes in the inbox")))
    }
}

pub fn topo(e: Estado, dados: RwSignal<Option<Agora>>) -> impl IntoView {
    let linha = Memo::new(move |_| {
        let hora = texto::hora_sp(e.relogio.get());
        dados.with(|d| d.as_ref().and_then(|d| convite(d.dias_fora, d.dia.comecou, d.dia.fechou, d.capturas, &hora)))
    });
    move || {
        linha.get().filter(|_| !e.dispensado.get()).map(|(para, texto)| view! {
            <p class="ag-convite">
                <a href=para>{texto}</a>
                <button type="button" on:click=move |_| e.dispensado.set(true)>"Not now"</button>
            </p>
        })
    }
}

pub fn filtros(e: Estado, lista: Memo<Vec<Item>>, coube: Memo<bool>) -> impl IntoView {
    let chip = move |nome: &'static str, marcado: Signal<bool>, trocar: Callback<()>| view! {
        <button type="button" aria-pressed=move || marcado.get().to_string() on:click=move |_| trocar.run(())>{nome}</button>
    };
    let tempo = move |nome: &'static str, m: i64| {
        chip(
            nome,
            Signal::derive(move || e.filtro.get().limite == Some(m)),
            Callback::new(move |()| {
                e.puxada.set(None);
                e.filtro.update(|f| f.limite = (f.limite != Some(m)).then_some(m));
            }),
        )
    };
    let energia = chip(
        "Low energy",
        Signal::derive(move || e.filtro.get().pouca_energia),
        Callback::new(move |()| {
            e.puxada.set(None);
            e.filtro.update(|f| f.pouca_energia = !f.pouca_energia);
        }),
    );
    view! {
        <div class="ag-chips" role="group" aria-label="What fits now">
            {tempo("I have 15 min", 15)} {tempo("30 min", 30)} {tempo("1 hour", 60)} {energia}
        </div>
        {move || e.filtro.get().limite.filter(|_| !coube.get()).map(|m| {
            let curta = lista.with(|l| {
                l.iter().filter_map(|t| t.estimate_min.filter(|x| *x > 0).map(|x| (x, t.id.clone()))).min_by_key(|x| x.0)
            });
            view! {
                <p class="ag-nada">"No task on the list fits in " {texto::duracao(m)} "."</p>
                {curta.map(|(min, id)| view! {
                    <button type="button" class="ag-curta" on:click=move |_| e.puxar(id.clone())>
                        "See the shortest, " {texto::duracao(min)}
                    </button>
                })}
            }
        })}
    }
}

/// Lista recolhida que continua como a pessoa deixou quando a tela recarrega.
fn recolhida(titulo: String, aberta: RwSignal<bool>, itens: impl IntoView) -> impl IntoView {
    view! {
        <details open=aberta.get_untracked()>
            <summary on:click=move |_| aberta.update(|a| *a = !*a)>{titulo}</summary>
            <ul>{itens}</ul>
        </details>
    }
}

/// O que vem depois do cartão. Com o dia começado, as escolhidas primeiro e o resto recolhido.
pub fn resto(e: Estado, lista: Vec<Item>, hoje: &str, comecou: bool, voltando: bool) -> AnyView {
    let marcar = e.filtro.get().limite.is_some();
    let itens = |v: Vec<Item>| v.into_iter().map(|t| linha(e, t, hoje, marcar)).collect_view();
    let depois: Vec<Item> = lista.into_iter().skip(1).collect();
    if comecou && depois.iter().any(|t| t.escolhida.is_some()) {
        let (mut escolhidas, outras): (Vec<Item>, Vec<Item>) = depois.into_iter().partition(|t| t.escolhida.is_some());
        escolhidas.sort_by_key(|t| t.escolhida);
        let n = outras.len();
        return view! {
            <section><h2>"Chosen for today"</h2><ul>{itens(escolhidas)}</ul></section>
            {(n > 0).then(|| recolhida(format!("Rest of the day ({n})"), e.abrir_resto, itens(outras)))}
        }
        .into_any();
    }
    let (atrasadas, do_dia): (Vec<Item>, Vec<Item>) = depois.into_iter().partition(|t| t.grupo == "atrasada");
    let n = atrasadas.len();
    // Na volta de dias fora, sem contar o que ficou.
    let titulo = if voltando { "From previous days".to_string() } else { format!("Overdue ({n})") };
    view! {
        <section>
            <h2>"Later today"</h2>
            {if do_dia.is_empty() {
                view! { <p>"Nothing else for today."</p> }.into_any()
            } else {
                view! { <ul>{itens(do_dia)}</ul> }.into_any()
            }}
        </section>
        {(n > 0).then(|| recolhida(titulo, e.abrir_atrasadas, itens(atrasadas)))}
    }
    .into_any()
}

pub fn do_claude(e: Estado, itens: Vec<Item>) -> Option<impl IntoView> {
    let n = itens.len();
    let linhas = itens
        .into_iter()
        .map(|t| {
            let acao = texto::dividir(&t.title).1;
            let id = StoredValue::new(t.id.clone());
            view! {
                <li class="ag-dele">
                    <strong>{acao}</strong>
                    <div>
                        {(t.pasta != "sumiu").then(|| view! {
                            <button type="button" on:click=move |_| e.c.agir(Pedido::abrir_claude(&id.get_value()), |_| ())>
                                "Continue in Claude"
                            </button>
                        })}
                        <button type="button" on:click=move |_| e.quem_faz(t.clone(), "eu")>"I'll do it"</button>
                    </div>
                </li>
            }
        })
        .collect_view();
    let explica = view! {
        <li class="miudo">"Claude begins here when you ask it to \"do today's tasks\". To do it now, press \"Continue in Claude\", or \"I'll do it\" to bring the task back to your list."</li>
    };
    (n > 0).then(|| recolhida(format!("Claude can do ({n})"), e.abrir_claude, (explica, linhas)))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(minutos: Option<i64>) -> Peso {
        Peso { minutos, urgente: false, fixa: false }
    }

    #[test]
    fn com_tempo_so_o_que_cabe_e_o_sem_duracao_no_fim() {
        let itens = [p(None), p(Some(60)), p(Some(15)), Peso { urgente: true, ..p(Some(90)) }, p(Some(10))];
        let f = Filtro { limite: Some(15), pouca_energia: false };
        assert_eq!(filtrar(&itens, f), (vec![2, 4, 3, 0], true), "a urgente nunca some");
        let com_fixa = [p(Some(60)), Peso { fixa: true, ..p(Some(90)) }, p(Some(5))];
        assert_eq!(filtrar(&com_fixa, f).0, [1, 2]);
    }

    #[test]
    fn nada_cabe_nada_some() {
        let f = Filtro { limite: Some(15), pouca_energia: false };
        assert_eq!(filtrar(&[p(Some(60)), p(None)], f), (vec![0, 1], false));
        assert_eq!(filtrar(&[], f), (vec![], false));
        assert_eq!(filtrar(&[p(Some(60))], Filtro::default()), (vec![0], true));
    }

    #[test]
    fn pouca_energia_as_curtas_primeiro() {
        let f = Filtro { limite: None, pouca_energia: true };
        assert_eq!(filtrar(&[p(None), p(Some(60)), p(Some(10)), p(Some(10))], f).0, [2, 3, 1, 0]);
    }

    #[test]
    fn um_convite_por_vez() {
        let c = |dias, comecou, fechou, n, hora| convite(dias, comecou, fechou, n, hora).map(|x| x.0);
        assert_eq!(c(0, false, false, 3, "09:00"), Some("/comecar"));
        assert_eq!(c(0, false, false, 3, "15:00"), Some("/caixa"));
        assert_eq!(c(3, false, false, 0, "20:00"), Some("/comecar"), "voltando depois de dias");
        assert_eq!(c(0, true, false, 0, "17:29"), None);
        assert_eq!(c(0, true, false, 0, "17:30"), Some("/fechar"));
        assert_eq!(c(0, true, true, 0, "18:00"), None);
        assert_eq!(c(0, false, true, 0, "09:00"), None, "fechado sem começar");
        assert_eq!(convite(0, true, false, 1, "10:00").unwrap().1, "1 note in the inbox");
    }
}
