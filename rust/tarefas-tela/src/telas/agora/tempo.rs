//! O tempo à vista: um disco que esvazia, a hora em que termina, o compromisso que vem e os avisos.
//!
//! Os 15 minutos somados e os avisos já dados ficam neste computador (`tarefas:tempo`), por contador.

use leptos::wasm_bindgen::{JsCast, JsValue};
use serde::Serialize;
use wasm_bindgen::prelude::wasm_bindgen;

use super::{Estado, Item, nome};
use crate::comum::moldura::{guardado, guardar};
use crate::comum::prelude::*;

pub const SEM_DURACAO: i64 = 25;
const CHAVE: &str = "tarefas:tempo";
const MINUTO: i64 = 60_000;
const METADE: u8 = 1;
const FIM: u8 = 2;

#[derive(Clone, PartialEq, Debug, Default, Deserialize, Serialize)]
pub struct Guardado {
    contador: String,
    extra: i64,
    /// Avisos já dados: [`METADE`] e [`FIM`].
    avisos: u8,
}

impl Guardado {
    pub fn ler() -> Self {
        guardado(CHAVE).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    /// O que vale para este contador; o de outro não conta.
    fn de(&self, contador: &str) -> Self {
        if self.contador == contador { self.clone() } else { Guardado { contador: contador.into(), ..Default::default() } }
    }
}

fn contador(tarefa: &str, desde: i64) -> String {
    format!("{tarefa}:{desde}")
}

fn previsto(estimate_min: Option<i64>) -> i64 {
    estimate_min.filter(|m| *m > 0).unwrap_or(SEM_DURACAO)
}

/// Quanto do previsto ainda resta, de 1 a 0. Relógio que volta não passa de 1.
fn fracao(desde: i64, total_min: i64, agora: i64) -> f64 {
    let total = (total_min * MINUTO).max(1) as f64;
    ((desde + total_min * MINUTO - agora) as f64 / total).clamp(0.0, 1.0)
}

/// Minutos inteiros além do previsto; `None` antes do fim.
fn passou(desde: i64, total_min: i64, agora: i64) -> Option<i64> {
    let alem = agora - desde - total_min * MINUTO;
    (alem >= 0).then_some(alem / MINUTO)
}

/// O novo acréscimo: mais 15 sobre o fim previsto ou, se ele já passou, sobre agora.
fn mais_quinze(base: i64, extra: i64, desde: i64, agora: i64) -> i64 {
    let corridos = ((agora - desde).max(0) + MINUTO - 1) / MINUTO;
    (base + extra).max(corridos) + 15 - base
}

fn termina(fim: i64, agora: i64) -> String {
    let hora = texto::hora(&texto::hora_sp(fim));
    let quando = if texto::dia_sp(fim) == texto::dia_sp(agora) { "" } else { "tomorrow " };
    format!("Ends {quando}at {hora}")
}

/// O aviso que já venceu e ainda não foi dado. Sem o nome da tarefa: ele aparece fora do app.
fn aviso_devido(desde: i64, total_min: i64, agora: i64, ja: u8) -> Option<(u8, &'static str)> {
    let corrido = agora - desde;
    if corrido >= total_min * MINUTO {
        (ja & FIM == 0).then_some((METADE | FIM, "The planned time is over."))
    } else {
        (ja & METADE == 0 && corrido * 2 >= total_min * MINUTO).then_some((METADE, "Half of the planned time."))
    }
}

/// Setor do que resta, num desenho de 100 por 100: o que já passou some no sentido do relógio.
fn setor(fracao: f64) -> String {
    let a = (1.0 - fracao) * std::f64::consts::TAU;
    let (x, y) = (50.0 + 46.0 * a.sin(), 50.0 - 46.0 * a.cos());
    let grande = u8::from(fracao > 0.5);
    format!("M50 50L{x:.2} {y:.2}A46 46 0 {grande} 1 50 4Z")
}

/// Minutos até a hora `HH:MM`, contados da hora `HH:MM` de agora.
fn faltam(hora: &str, agora: &str) -> Option<i64> {
    let min = |s: &str| {
        let (h, m) = s.split_once(':')?;
        Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
    };
    Some(min(hora)? - min(agora)?)
}

#[wasm_bindgen]
extern "C" {
    type Notification;
    #[wasm_bindgen(static_method_of = Notification, getter)]
    fn permission() -> String;
    #[wasm_bindgen(static_method_of = Notification, js_name = requestPermission)]
    fn request_permission() -> js_sys::Promise;
    #[wasm_bindgen(constructor, catch)]
    fn new(titulo: &str) -> Result<Notification, JsValue>;
}

/// `default`, `granted` ou `denied`; vazio se o navegador não tem avisos.
fn permissao() -> String {
    let tem = js_sys::Reflect::has(window().unchecked_ref(), &"Notification".into()).unwrap_or(false);
    if tem { Notification::permission() } else { String::new() }
}

/// Aviso do navegador na metade e no fim, só com a permissão já dada.
pub fn avisar(e: Estado, tarefa: &str, desde: i64, estimate_min: Option<i64>) {
    let g = e.tempo.with_untracked(|g| g.de(&contador(tarefa, desde)));
    let total = previsto(estimate_min) + g.extra;
    let Some((marca, frase)) = aviso_devido(desde, total, e.relogio.get_untracked(), g.avisos) else { return };
    if permissao() == "granted" && Notification::new(frase).is_ok() {
        anotar(e, Guardado { avisos: g.avisos | marca, ..g });
    }
}

fn anotar(e: Estado, g: Guardado) {
    guardar(CHAVE, &serde_json::to_string(&g).unwrap_or_default());
    e.tempo.set(g);
}

/// "Faltam 35 min para Reunião", a partir de uma hora antes.
pub fn compromisso(e: Estado) -> impl IntoView {
    let frase = Memo::new(move |_| {
        let agora = texto::hora_sp(e.relogio.get());
        let (titulo, hora) = e.proximo.get()?;
        let m = faltam(&hora, &agora).filter(|m| (1..=60).contains(m))?;
        let falta = if m == 1 { "Remaining:" } else { "Remaining:" };
        Some((format!("{falta} {m} min to {titulo}"), m < 10))
    });
    move || frase.get().map(|(f, perto)| view! { <p class="tp-compromisso" class:tp-perto=perto>{f}"."</p> })
}

/// O disco e a hora do fim, com o contador correndo. `perguntando`: os 5 minutos do "Travei" vêm antes.
pub fn disco(e: Estado, t: Item, desde: i64, hoje: String, perguntando: Memo<bool>) -> impl IntoView {
    let chave = StoredValue::new(contador(&t.id, desde));
    let base = previsto(t.estimate_min);
    let sem_duracao = base != t.estimate_min.unwrap_or(0);
    let extra = Memo::new(move |_| e.tempo.with(|g| chave.with_value(|c| g.de(c).extra)));
    // Sinais separados: o texto só é refeito quando muda, não a cada volta do relógio.
    let resta = Memo::new(move |_| fracao(desde, base + extra.get(), e.relogio.get()));
    let alem = Memo::new(move |_| passou(desde, base + extra.get(), e.relogio.get()));
    let fim = Memo::new(move |_| termina(desde + (base + extra.get()) * MINUTO, e.relogio.get()));
    let pode_avisar = Memo::new(move |_| {
        e.relogio.track();
        permissao() == "default"
    });
    let feita = StoredValue::new((t.clone(), hoje));
    let id = StoredValue::new(t.id);
    let mais = move |_| {
        let g = e.tempo.with_untracked(|g| chave.with_value(|c| g.de(c)));
        let extra = mais_quinze(base, g.extra, desde, e.relogio.get_untracked());
        anotar(e, Guardado { extra, avisos: g.avisos & METADE, ..g });
    };
    view! {
        <div class="tp-bloco">
            <svg class="tp-disco" viewBox="0 0 100 100" aria-hidden="true">
                <circle class="tp-aro" cx="50" cy="50" r="46"></circle>
                {move || {
                    let f = resta.get();
                    if f >= 0.999 {
                        Some(view! { <circle class="tp-resta" cx="50" cy="50" r="46"></circle> }.into_any())
                    } else {
                        (f > 0.0).then(|| view! { <path class="tp-resta" d=setor(f)></path> }.into_any())
                    }
                }}
            </svg>
            <div>
                <p class="tp-fim">{move || match alem.get() {
                    None => fim.get(),
                    Some(0) => "Planned time reached".to_string(),
                    Some(m) => format!("{} over the plan", texto::duracao(m)),
                }}</p>
                <p class="tp-previsto">{move || {
                    let x = extra.get();
                    if sem_duracao && x == 0 {
                        format!("No duration set, so I used {SEM_DURACAO} min")
                    } else {
                        format!("{} planned. Started at {}", texto::duracao(base + x), texto::hora(&texto::hora_sp(desde)))
                    }
                }}</p>
                {move || pode_avisar.get().then(|| view! {
                    <button type="button" class="tp-avisar" on:click=move |_| { let _ = Notification::request_permission(); }>
                        "Notify me on screen"
                    </button>
                })}
            </div>
        </div>
        {move || (alem.get().is_some() && !perguntando.get() && e.parando.with(Option::is_none)).then(|| view! {
            <div class="tp-saidas" role="group" aria-label="The planned time is over">
                <button type="button" on:click=mais>"15 more minutes"</button>
                <button type="button" on:click=move |_| e.parando.set(Some(id.get_value()))>"Stop and write a note"</button>
                <button type="button" on:click=move |_| {
                    let (t, hoje) = feita.get_value();
                    e.feito(t, hoje, true);
                }>"I already finished"</button>
            </div>
        })}
    }
}

/// O contador parou com o fim da conversa, ou está correndo em outra tarefa.
pub fn situacao(e: Estado, t: &Item, parou: Option<i64>, outra: Option<Item>) -> impl IntoView + use<> {
    let id = StoredValue::new(t.id.clone());
    let parou = parou.map(|em| view! {
        <div class="tp-nota">
            <p>"The timer stopped when the Claude conversation ended, at " {texto::hora(&texto::hora_sp(em))} "."</p>
            <button type="button" on:click=move |_| {
                e.agir(Pedido::post("/api/agora/comecar", json!({ "taskId": id.get_value() })), |_| ())
            }>"Keep counting"</button>
        </div>
    });
    let outra = outra.map(|o| {
        let dela = StoredValue::new(o.id.clone());
        view! {
            <div class="tp-nota">
                <p>"The timer is on: " {nome(&o)} "."</p>
                <button type="button" on:click=move |_| e.parando.set(Some(dela.get_value()))>"Stop and write a note"</button>
                <button type="button" on:click=move |_| e.puxar(dela.get_value())>"Back to it"</button>
            </div>
        }
    });
    view! { {parou} {outra} }
}

#[cfg(test)]
mod testes {
    use super::*;

    const M: i64 = MINUTO;

    #[test]
    fn fracao_e_tempo_passado() {
        assert_eq!(fracao(0, 20, 0), 1.0);
        assert_eq!(fracao(0, 20, 5 * M), 0.75);
        assert_eq!(fracao(0, 20, 30 * M), 0.0);
        assert_eq!(fracao(10 * M, 20, 0), 1.0, "relógio que volta");
        assert_eq!(passou(0, 20, 20 * M - 1), None);
        assert_eq!(passou(0, 20, 20 * M), Some(0));
        assert_eq!(passou(0, 20, 32 * M + 59_000), Some(12));
        assert_eq!(passou(10 * M, 20, 0), None);
        assert_eq!((previsto(None), previsto(Some(0)), previsto(Some(40))), (25, 25, 40));
    }

    #[test]
    fn mais_quinze_vale_a_partir_de_agora_quando_passou() {
        assert_eq!(mais_quinze(25, 0, 0, 10 * M), 15, "ainda dentro: soma ao fim");
        assert_eq!(passou(0, 25 + mais_quinze(25, 0, 0, 65 * M), 65 * M), None);
        assert_eq!(25 + mais_quinze(25, 0, 0, 65 * M), 80);
        assert_eq!(mais_quinze(25, 15, 0, 0), 30, "clicado de novo");
        assert_eq!(mais_quinze(25, 0, 10 * M, 0), 15, "relógio que volta");
    }

    #[test]
    fn fim_no_dia_seguinte() {
        let ms = |s: &str| texto::ms_iso(s).unwrap();
        let agora = ms("2026-12-28T18:00:00.000Z");
        assert_eq!(termina(ms("2026-12-28T18:40:00.000Z"), agora), "Ends at 15:40");
        assert_eq!(termina(ms("2026-12-29T03:10:00.000Z"), agora), "Ends tomorrow at 0:10");
    }

    #[test]
    fn um_aviso_de_cada_e_so_na_hora() {
        assert_eq!(aviso_devido(0, 20, 9 * M, 0), None);
        assert_eq!(aviso_devido(0, 20, 10 * M, 0).map(|x| x.0), Some(METADE));
        assert_eq!(aviso_devido(0, 20, 11 * M, METADE), None);
        assert_eq!(aviso_devido(0, 20, 20 * M, METADE).map(|x| x.0), Some(METADE | FIM));
        assert_eq!(aviso_devido(0, 20, 60 * M, METADE | FIM), None);
        assert_eq!(aviso_devido(0, 20, 60 * M, 0).map(|x| x.1), Some("The planned time is over."), "sem a metade atrasada");
    }

    #[test]
    fn guardado_de_outro_contador_nao_vale() {
        let g = Guardado { contador: contador("a", 1), extra: 15, avisos: FIM };
        assert_eq!(g.de("a:1").extra, 15);
        assert_eq!(g.de("a:2"), Guardado { contador: "a:2".into(), extra: 0, avisos: 0 });
    }

    #[test]
    fn desenho_e_compromisso() {
        assert_eq!(setor(0.5), "M50 50L50.00 96.00A46 46 0 0 1 50 4Z");
        assert_eq!(setor(0.75), "M50 50L96.00 50.00A46 46 0 1 1 50 4Z");
        assert_eq!(faltam("15:00", "14:25"), Some(35));
        assert_eq!(faltam("09:00", "14:25"), Some(-325));
        assert_eq!(faltam("cedo", "14:25"), None);
    }
}
