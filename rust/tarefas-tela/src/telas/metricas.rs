//! Métricas por caso: tempo decorrido, trabalho registrado e os três marcos.

use crate::comum::prelude::*;

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Caso {
    raiz_id: String,
    titulo: String,
    workspace: String,
    processo: Option<String>,
    aberto_at: String,
    iniciado_at: Option<String>,
    entregue_at: Option<String>,
    tempo_decorrido_ms: Option<i64>,
    tempo_trabalho_ativo_ms: i64,
    tem_timer: bool,
    qtd_tarefas: usize,
    etapas_concluidas: usize,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Resposta {
    casos: Vec<Caso>,
}

#[derive(Clone, Copy, PartialEq)]
enum Ordem {
    Decorrido,
    Trabalho,
}

/// Acima de um dia, `3 days and 4h`; abaixo, `25 min` ou `1h30`.
fn duracao_ms(ms: i64) -> String {
    let min = (ms as f64 / 60_000.0).round() as i64;
    match (min / 1440, (min % 1440) / 60) {
        (0, _) => texto::duracao(min),
        (d, h) => {
            let dias = texto::contar(d as usize, "day", "days");
            if h == 0 { dias } else { format!("{dias} and {h}h") }
        }
    }
}

/// Sem protocolo não há tempo fechado, mesmo que venha um número.
fn decorrido(c: &Caso) -> String {
    match (&c.entregue_at, c.tempo_decorrido_ms) {
        (Some(_), Some(ms)) => duracao_ms(ms),
        _ => "in progress".into(),
    }
}

/// Sem contador não é zero: é que ninguém mediu.
fn trabalho(c: &Caso) -> String {
    if c.tem_timer { duracao_ms(c.tempo_trabalho_ativo_ms) } else { "no timer recorded".into() }
}

/// `28/12/2026, 19h11` em São Paulo; sem a data, `ainda não`.
fn marco(iso: Option<&str>) -> String {
    let Some(iso) = iso else { return "not yet".into() };
    texto::ms_iso(iso).map_or_else(
        || iso.into(),
        |ms| {
            let d = texto::dia_sp(ms);
            format!("{}, {}, {}", texto::dia(&d), d.get(..4).unwrap_or_default(), texto::hora(&texto::hora_sp(ms)))
        },
    )
}

/// Do maior para o menor; quem não tem o número vai para o fim.
fn ordenar(casos: &mut [Caso], ordem: Ordem) {
    // `None` é menor que qualquer número: ao inverter, vai para o fim.
    casos.sort_by_key(|c| {
        std::cmp::Reverse(match ordem {
            Ordem::Decorrido => c.tempo_decorrido_ms,
            Ordem::Trabalho => c.tem_timer.then_some(c.tempo_trabalho_ativo_ms),
        })
    });
}

#[derive(Clone, PartialEq, Deserialize)]
struct Grupo {
    area: Option<String>,
    medidas: usize,
    razao: Option<f64>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Medida {
    id: String,
    title: String,
    previsto_min: i64,
    real_min: i64,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Estimativas {
    geral: Grupo,
    areas: Vec<Grupo>,
    tarefas: Vec<Medida>,
}

/// A duração prevista usada de exemplo nas frases.
const EXEMPLO: i64 = 30;

/// Em frase, o que a mediana diz; `None` com poucas medidas.
fn frase(g: &Grupo) -> Option<(String, i64)> {
    let costuma = (g.razao? * EXEMPLO as f64).round() as i64;
    let onde = g.area.as_deref().map_or_else(|| "Overall".into(), |a| format!("In {}", area::nome(a)));
    let texto = format!("{onde}, a task planned for {EXEMPLO} min usually takes {}.", texto::duracao(costuma));
    Some((texto, costuma))
}

/// Duas barras na mesma escala, cada uma com o nome e o número escritos.
fn barras(previsto: i64, real: i64) -> impl IntoView {
    let maior = previsto.max(real).max(1);
    [("Planned", previsto), ("Actual", real)].map(|(nome, min)| view! {
        <div class="met-barra">
            <span>{nome} " " {texto::duracao(min)}</span>
            <div class="barra" aria-hidden="true"><div style=format!("width:{}%", min * 100 / maior)></div></div>
        </div>
    }).collect_view()
}

fn previsto_e_real(e: Estimativas) -> AnyView {
    let poucas = format!("There are still few measurements ({}). Running the timer helps.", e.geral.medidas);
    let ditas: Vec<(String, i64)> = std::iter::once(&e.geral).chain(&e.areas).filter_map(frase).collect();
    if ditas.is_empty() {
        return view! { <p>{poucas}</p> }.into_any();
    }
    let grupos = ditas.into_iter().map(|(texto, real)| view! { <li><p>{texto}</p>{barras(EXEMPLO, real)}</li> }).collect_view();
    let tarefas = e.tarefas.into_iter().map(|t| {
        let c = Central::usar();
        view! {
            <li>
                <button type="button" on:click=move |_| c.abrir_ficha(t.id.clone())>{t.title}</button>
                {barras(t.previsto_min, t.real_min)}
            </li>
        }
    }).collect_view();
    view! {
        <ul class="met-previsto">{grupos}</ul>
        <p class="miudo">"Completed tasks only, with the time the timer measured. A forgotten timer is left out."</p>
        <details>
            <summary>"Tasks measured"</summary>
            <ul class="met-previsto">{tarefas}</ul>
        </details>
    }
    .into_any()
}

#[component]
pub fn Tela() -> impl IntoView {
    let estimativas = carregar::<Estimativas>(|| "/api/estimativas".into());
    let dados = carregar::<Resposta>(|| "/api/metricas".into());
    let ordem = RwSignal::new(Ordem::Decorrido);
    let botao = move |esta: Ordem, rotulo: &'static str| {
        view! {
            <button type="button" aria-pressed=move || (ordem.get() == esta).to_string()
                on:click=move |_| ordem.set(esta)>{rotulo}</button>
        }
    };
    view! {
        <h1 class="tela">"Metrics"</h1>
        <main class="met">
            <section class="painel">
                <h2>"Planned and actual"</h2>
                {estimativas.mostrar(previsto_e_real)}
            </section>
            <div class="acoes" role="group" aria-label="Sort by">
                <span>"Sort by:"</span>
                {botao(Ordem::Decorrido, "Elapsed time")}
                {botao(Ordem::Trabalho, "Recorded work")}
            </div>
            {dados.mostrar(move |r| {
                let mut casos = r.casos;
                if casos.is_empty() {
                    return view! {
                        <p class="painel">"No case yet. A case shows up when a task has at least one step."</p>
                    }.into_any();
                }
                ordenar(&mut casos, ordem.get());
                view! { <ul class="met-lista">{casos.into_iter().map(linha).collect_view()}</ul> }.into_any()
            })}
            <p class="miudo">
                "\"Found\" is the date the task was created here; you may have known about it earlier. "
                "The recorded work is a minimum: it only counts what went through the timer, started with \"Start\" or "
                "\"Continue in Claude\". Reading PDFs, phone calls and writing outside the app are not included."
            </p>
        </main>
    }
}

fn linha(c: Caso) -> impl IntoView {
    let etapas = format!("{} of {} steps", c.etapas_concluidas, c.qtd_tarefas);
    let (tempo, registrado) = (decorrido(&c), trabalho(&c));
    view! {
        <li class="painel">
            <h2>{c.titulo}</h2>
            <p class="met-dados">
                {c.processo.map(|p| view! { <span>{p}</span> })}
                {area::etiqueta(&c.workspace)}
                <span>{etapas}</span>
            </p>
            <p class="met-tempo"><span>"Elapsed time"</span><strong>{tempo}</strong></p>
            <p>"Recorded work: " {registrado}</p>
            <details>
                <summary>"Milestones"</summary>
                <ul>
                    <li>"Found: " {marco(Some(&c.aberto_at))}</li>
                    <li>"Started: " {marco(c.iniciado_at.as_deref())}</li>
                    <li>"Delivered: " {marco(c.entregue_at.as_deref())}</li>
                </ul>
            </details>
            <a class="met-ver" href=format!("/objetivos/{}", c.raiz_id)>"See steps"</a>
        </li>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn duracoes() {
        const H: i64 = 3_600_000;
        assert_eq!(duracao_ms(25 * 60_000), "25 min");
        assert_eq!(duracao_ms(H + H / 2), "1h 30m");
        assert_eq!(duracao_ms(24 * H), "1 day");
        assert_eq!(duracao_ms(76 * H + 59 * 60_000), "3 days and 4h");
        assert_eq!(duracao_ms(89_999), "1 min", "arredonda como antes");
    }

    #[test]
    fn previsto_em_frase() {
        let g = |area: Option<&str>, razao| Grupo { area: area.map(Into::into), medidas: 5, razao };
        assert_eq!(
            frase(&g(Some("financas"), Some(50.0 / 30.0))).unwrap().0,
            "In Finance, a task planned for 30 min usually takes 50 min."
        );
        assert_eq!(frase(&g(None, Some(2.5))).unwrap().1, 75);
        assert!(frase(&g(None, None)).is_none());
    }

    #[test]
    fn nunca_inventa_numero() {
        let c = Caso { tempo_decorrido_ms: Some(1), ..Default::default() };
        assert_eq!(decorrido(&c), "in progress", "sem protocolo");
        assert_eq!(trabalho(&c), "no timer recorded");
        let c = Caso {
            entregue_at: Some("x".into()),
            tempo_decorrido_ms: Some(3_600_000),
            tem_timer: true,
            ..Default::default()
        };
        assert_eq!((decorrido(&c).as_str(), trabalho(&c).as_str()), ("1h", "0 min"));
        assert_eq!(marco(None), "not yet");
        assert_eq!(marco(Some("2026-12-29T01:11:00.000Z")), "Dec 28, 2026, 22:11");
    }

    #[test]
    fn ordem_com_nulos_no_fim() {
        let c = |id: &str, d: Option<i64>, ativo: i64, tem: bool| Caso {
            raiz_id: id.into(),
            entregue_at: d.map(|_| "x".into()),
            tempo_decorrido_ms: d,
            tempo_trabalho_ativo_ms: ativo,
            tem_timer: tem,
            ..Default::default()
        };
        let mut v = [c("a", None, 0, false), c("b", Some(1), 5, true), c("c", Some(9), 0, false), c("d", None, 0, true)];
        let ids = |v: &[Caso]| v.iter().map(|c| c.raiz_id.clone()).collect::<String>();
        ordenar(&mut v, Ordem::Decorrido);
        assert_eq!(ids(&v), "cbad");
        ordenar(&mut v, Ordem::Trabalho);
        assert_eq!(ids(&v), "bdca", "zero medido vem antes de sem contador");
    }
}
