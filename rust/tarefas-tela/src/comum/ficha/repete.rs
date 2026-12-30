//! "Repete", igual na ficha e na tarefa nova: a regra (`frequency`, `everyX`, `startDate` e
//! `repeatDays`, como o servidor guarda) e os botões que a montam.

use leptos::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::comum::texto;

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Regra {
    /// `daily`, `weekly`, `monthly` ou `yearly`; vazio = não repete.
    pub frequency: Option<String>,
    pub every_x: Option<i64>,
    pub start_date: Option<String>,
    /// JSON com os dias, por exemplo `["ter","qui"]`.
    pub repeat_days: Option<String>,
}

/// Os dias na ordem em que aparecem (segunda primeiro), com o nome no `repeatDays`.
const DIAS: [(&str, &str, &str); 7] = [
    ("seg", "Mon", "Monday"),
    ("ter", "Tue", "Tuesday"),
    ("qua", "Wed", "Wednesday"),
    ("qui", "Thu", "Thursday"),
    ("sex", "Fri", "Friday"),
    ("sab", "Sat", "Saturday"),
    ("dom", "Sun", "Sunday"),
];

/// `a`, `a e b`, `a, b e c`.
fn lista(v: &[String]) -> String {
    match v.split_last() {
        Some((ultimo, antes)) if !antes.is_empty() => format!("{} and {ultimo}", antes.join(", ")),
        Some((ultimo, _)) => ultimo.clone(),
        None => String::new(),
    }
}

/// O primeiro dia `n` do mês de `de` em diante; mês sem esse dia é pulado.
fn proximo_no_mes(n: u32, de: &str) -> Option<String> {
    let ano: i32 = de.get(..4)?.parse().ok()?;
    let mes: u32 = de.get(5..7)?.parse().ok()?;
    (0..14)
        .filter_map(|i| {
            let m = mes - 1 + i;
            chrono::NaiveDate::from_ymd_opt(ano + (m / 12) as i32, m % 12 + 1, n)
        })
        .map(|d| d.format("%Y-%m-%d").to_string())
        .find(|d| d.as_str() >= de)
}

impl Regra {
    pub fn repete(&self) -> bool {
        self.frequency.is_some()
    }

    fn tipo(&self) -> &str {
        self.frequency.as_deref().unwrap_or_default()
    }

    fn cada(&self) -> i64 {
        self.every_x.filter(|n| *n > 0).unwrap_or(1)
    }

    fn dias(&self) -> Vec<String> {
        self.repeat_days.as_deref().and_then(|d| serde_json::from_str(d).ok()).unwrap_or_default()
    }

    fn dia_do_mes(&self) -> Option<u32> {
        self.start_date.as_deref()?.get(8..10)?.parse().ok()
    }

    /// Os quatro campos, como o `PATCH` e o `POST` de tarefa recebem.
    pub fn campos(&self) -> Value {
        json!({ "frequency": self.frequency, "everyX": self.every_x, "startDate": self.start_date, "repeatDays": self.repeat_days })
    }

    /// Troca o tipo (`""` = não repete). "A cada" volta a 1: "a cada 3 dias" não vira "3 semanas".
    pub fn com_tipo(&self, tipo: &str, hoje: &str) -> Regra {
        if tipo.is_empty() {
            return Regra::default();
        }
        if tipo == self.tipo() {
            return self.clone();
        }
        let inicio = self.start_date.clone().filter(|d| !d.is_empty()).unwrap_or_else(|| hoje.into());
        let de_hoje = texto::dia_da_semana(hoje).map(|n| json!([DIAS[n].0]).to_string());
        Regra {
            frequency: Some(tipo.into()),
            every_x: Some(1),
            start_date: Some(inicio),
            repeat_days: de_hoje.filter(|_| tipo == "weekly"),
        }
    }

    /// Liga ou desliga um dia da semana. O último não sai: semanal sem dia nunca volta.
    pub fn alternar_dia(&self, dia: &str) -> Regra {
        let mut dias = self.dias();
        let tinha = dias.iter().any(|d| d == dia);
        if tinha && dias.len() == 1 {
            return self.clone();
        }
        let v: Vec<&str> = DIAS.iter().map(|d| d.0).filter(|d| dias.iter().any(|x| x == d) != (*d == dia)).collect();
        dias = v.into_iter().map(String::from).collect();
        Regra { repeat_days: Some(json!(dias).to_string()), ..self.clone() }
    }

    pub fn com_cada(&self, n: i64) -> Regra {
        Regra { every_x: Some(n.clamp(1, 99)), ..self.clone() }
    }

    /// Muda o dia do mês: o começo passa a ser a próxima data com esse dia.
    pub fn no_dia(&self, n: u32, hoje: &str) -> Regra {
        match proximo_no_mes(n, hoje) {
            Some(d) if (1..=31).contains(&n) => Regra { start_date: Some(d), ..self.clone() },
            _ => self.clone(),
        }
    }

    /// O que vai acontecer, numa frase.
    pub fn frase(&self) -> String {
        let n = self.cada();
        match self.tipo() {
            "" => "Doesn't repeat.".into(),
            "daily" if n == 1 => "Comes back every day.".into(),
            "daily" => format!("Comes back every {n} days."),
            "weekly" => {
                let marcados = self.dias();
                let nomes: Vec<String> =
                    DIAS.iter().filter(|d| marcados.iter().any(|x| x == d.0)).map(|d| d.2.to_string()).collect();
                if nomes.is_empty() {
                    return "Choose at least one day.".into();
                }
                // Sábado e domingo são masculinos: "todo sábado", "toda terça".
                let fim = |d: &str| matches!(d, "Saturday" | "Sunday");
                let artigo = if fim(&nomes[0]) { "every" } else { "every" };
                if n > 1 {
                    let no = if fim(&nomes[0]) { "on" } else { "on" };
                    format!("Comes back every {n} weeks, {no} {}.", lista(&nomes))
                } else {
                    format!("Comes back {artigo} {}.", lista(&nomes))
                }
            }
            "monthly" => {
                let dia = self.dia_do_mes().unwrap_or(1);
                let quando = if n == 1 { "every month".into() } else { format!("every {n} months,") };
                let falta = if dia > 28 { " In months without that day, it doesn't show up." } else { "" };
                format!("Comes back {quando} on day {dia}.{falta}")
            }
            "yearly" => {
                let quando = self.start_date.as_deref().map(texto::dia).unwrap_or_default();
                if n == 1 { format!("Comes back every year on {quando}.") } else { format!("Comes back every {n} years on {quando}.") }
            }
            _ => "Repeats in a way this screen can't show.".into(),
        }
    }
}

/// Os botões. Só chama `mudar` quando a regra muda de fato.
#[component]
pub fn Repete(
    #[prop(into)] regra: Signal<Regra>,
    #[prop(into)] hoje: Signal<String>,
    #[prop(into)] mudar: Callback<Regra>,
) -> impl IntoView {
    let trocar = move |f: &dyn Fn(&Regra, &str) -> Regra| {
        let atual = regra.get_untracked();
        let nova = f(&atual, &hoje.get_untracked());
        if nova != atual {
            mudar.run(nova);
        }
    };
    let numero = |ev: &leptos::ev::Event| event_target_value(ev).trim().parse::<i64>().ok().filter(|n| *n > 0);
    let tipo = Memo::new(move |_| regra.with(|r| r.tipo().to_string()));
    let a_cada = move || match tipo.get().as_str() {
        "daily" => "Every how many days",
        "weekly" => "Every how many weeks",
        "monthly" => "Every how many months",
        _ => "Every how many years",
    };
    view! {
        <div class="ficha-grupo" role="group" aria-label="Repeats">
            <span class="ficha-rotulo">"Repeats"</span>
            <div class="acoes">
                {[("", "Doesn't repeat"), ("daily", "Every day"), ("weekly", "Days of the week"), ("monthly", "Every month")].map(|(id, nome)| view! {
                    <button type="button" aria-pressed=move || (tipo.get() == id).to_string()
                        on:click=move |_| trocar(&|r, h| r.com_tipo(id, h))>{nome}</button>
                }).collect_view()}
            </div>
            <Show when=move || tipo.get() == "weekly">
                <div class="acoes ficha-dias" role="group" aria-label="On which days">
                    {DIAS.map(|(id, curto, _)| view! {
                        <button type="button" aria-pressed=move || regra.with(|r| r.dias().iter().any(|d| d == id)).to_string()
                            on:click=move |_| trocar(&|r, _| r.alternar_dia(id))>{curto}</button>
                    }).collect_view()}
                </div>
            </Show>
            <Show when=move || !tipo.get().is_empty()>
                <div class="ficha-numeros">
                    <Show when=move || tipo.get() == "monthly">
                        <label>"On day"
                            <input type="number" min="1" max="31" prop:value=move || regra.with(|r| r.dia_do_mes().map_or(String::new(), |d| d.to_string()))
                                on:change=move |ev| if let Some(n) = numero(&ev) { trocar(&|r, h| r.no_dia(n.min(31) as u32, h)) }/>
                        </label>
                    </Show>
                    <label>{a_cada}
                        <input type="number" min="1" max="99" prop:value=move || regra.with(|r| r.cada().to_string())
                            on:change=move |ev| if let Some(n) = numero(&ev) { trocar(&|r, _| r.com_cada(n)) }/>
                    </label>
                </div>
                <p role="status">{move || regra.with(Regra::frase)}</p>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const SEG: &str = "2026-12-28"; // segunda

    #[test]
    fn frases_dos_tipos() {
        let r = |t: &str| Regra::default().com_tipo(t, SEG);
        assert_eq!(r("daily").frase(), "Comes back every day.");
        assert_eq!(r("daily").com_cada(3).frase(), "Comes back every 3 days.");
        let w = r("weekly");
        assert_eq!(w.frase(), "Comes back every Monday.", "nasce com o dia de hoje");
        let w = w.alternar_dia("qui").alternar_dia("ter").alternar_dia("seg");
        assert_eq!(w.repeat_days.as_deref(), Some(r#"["ter","qui"]"#));
        assert_eq!(w.frase(), "Comes back every Tuesday and Thursday.");
        assert_eq!(w.com_cada(2).frase(), "Comes back every 2 weeks, on Tuesday and Thursday.");
        let so = r("weekly").alternar_dia("sab").alternar_dia("seg");
        assert_eq!(so.frase(), "Comes back every Saturday.");
        assert_eq!(so.alternar_dia("sab"), so, "o último dia não sai");
        assert_eq!(r("monthly").frase(), "Comes back every month on day 28.");
        assert_eq!(r("monthly").no_dia(5, SEG).start_date.as_deref(), Some("2027-01-05"));
        assert_eq!(r("monthly").no_dia(31, "2027-02-01").start_date.as_deref(), Some("2027-03-31"), "fevereiro não tem");
        assert!(r("monthly").no_dia(31, SEG).frase().ends_with("doesn't show up."));
        assert_eq!(r("monthly").no_dia(0, SEG), r("monthly"));
    }

    #[test]
    fn liga_desliga_e_troca() {
        let d = Regra::default().com_tipo("daily", SEG).com_cada(3);
        assert_eq!(d.campos(), json!({"frequency": "daily", "everyX": 3, "startDate": SEG, "repeatDays": null}));
        let w = d.com_tipo("weekly", "2027-01-05");
        assert_eq!((w.every_x, w.start_date.as_deref(), w.repeat_days.as_deref()), (Some(1), Some(SEG), Some(r#"["ter"]"#)));
        assert_eq!(w.com_tipo("weekly", SEG), w);
        assert_eq!(w.com_tipo("", SEG).campos(), json!({"frequency": null, "everyX": null, "startDate": null, "repeatDays": null}));
    }
}
