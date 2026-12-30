//! Começar e fechar o dia, um passo por vez. Os dados vêm de `GET /api/dia`.
//!
//! As respostas ficam na janela (`sessionStorage`): quem sai no meio e volta não perde o que disse.

use leptos::html::H1;
use serde::Serialize;

use crate::comum::prelude::*;

/// Quantas tarefas se escolhem para o dia (o servidor confere).
const MAXIMO: usize = 3;
/// Quantos itens aparecem antes do "Ver mais".
const A_VISTA: usize = 5;

const MODOS: [(&str, &str, &str); 3] = [
    ("normal", "Normal", "Up to 3 tasks."),
    ("leve", "Low energy", "Up to 2, preferably short."),
    ("dificil", "Hard day", "Just 1."),
];

/// Valor que o servidor recebe e o que a tela mostra.
const GATILHOS: [(&str, &str); 6] = [
    ("", "Now"),
    ("I finish my coffee", "When I finish my coffee"),
    ("I sit at my desk", "When I sit at my desk"),
    ("09:30", "At 9:30"),
    ("lunch is over", "After lunch"),
    ("outro", "Another moment"),
];

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Curta {
    id: String,
    title: String,
    workspace: String,
    deadline: Option<String>,
    deadline_time: Option<String>,
    estimate_min: Option<i64>,
    foco: Foco,
    motivo: Option<String>,
    feita: bool,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Compromisso {
    title: String,
    hora: Option<String>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Sugeridas {
    normal: Vec<Curta>,
    leve: Vec<Curta>,
    dificil: Vec<Curta>,
}

impl Sugeridas {
    fn do_modo(&self, modo: &str) -> &[Curta] {
        match modo {
            "leve" => &self.leve,
            "dificil" => &self.dificil,
            _ => &self.normal,
        }
    }
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Mudanca {
    id: String,
    title: String,
    para: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DiaGravado {
    modo: String,
    escolhidas: Vec<String>,
    primeiro_passo: Option<String>,
    primeira_hora: Option<String>,
    comecou_em: Option<String>,
    fechou_em: Option<String>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Api {
    hoje: String,
    agora: String,
    dia: Option<DiaGravado>,
    amanha: String,
    dias_fora: i64,
    resta_min: Option<i64>,
    compromissos: Vec<Compromisso>,
    prazos_de_hoje: Vec<Curta>,
    sugeridas: Sugeridas,
    outras: Vec<Curta>,
    escolhidas: Vec<Curta>,
    para_aliviar: Vec<Mudanca>,
    para_amanha: Vec<Curta>,
    feitas_minhas: Vec<Curta>,
    feitas_do_claude: Vec<Curta>,
    minutos_hoje: i64,
    sobraram: Vec<Curta>,
}

impl Api {
    /// Toda tarefa aberta que a tela pode oferecer, sem repetir.
    fn candidatas(&self) -> Vec<Curta> {
        let s = &self.sugeridas;
        let mut v: Vec<Curta> = Vec::new();
        for t in s.normal.iter().chain(&s.leve).chain(&s.dificil).chain(&self.outras).chain(&self.escolhidas) {
            if !t.feita && !v.iter().any(|x| x.id == t.id) {
                v.push(t.clone());
            }
        }
        v
    }

    fn achar(&self, id: &str) -> Option<Curta> {
        self.candidatas().into_iter().chain(self.para_amanha.iter().cloned()).find(|t| t.id == id)
    }

    /// O que vale em "começar": o que a pessoa mexeu; o que foi deixado ontem; ou a sugestão do modo.
    fn escolha(&self, r: &Rascunho) -> Vec<Curta> {
        let ids: Vec<String> = match (&r.escolhidas, &self.dia) {
            (Some(v), _) => v.clone(),
            (None, Some(d)) if !d.escolhidas.is_empty() => d.escolhidas.clone(),
            _ => self.sugeridas.do_modo(&r.modo).iter().map(|t| t.id.clone()).collect(),
        };
        let todas = self.candidatas();
        ids.iter().filter_map(|id| todas.iter().find(|t| t.id == *id).cloned()).take(MAXIMO).collect()
    }

    /// A tarefa de amanhã: a marcada, ou a primeira oferecida; `Some(vec![])` = não decidir.
    fn de_amanha(&self, r: &Rascunho) -> Option<Curta> {
        match &r.escolhidas {
            Some(v) => v.first().and_then(|id| self.achar(id)),
            None => self.para_amanha.first().cloned(),
        }
    }

    /// O motivo da sugestão, se a tarefa foi sugerida para este modo.
    fn motivo(&self, modo: &str, id: &str) -> Option<String> {
        let s = &self.sugeridas;
        s.do_modo(modo).iter().chain(&s.normal).find(|t| t.id == id).and_then(|t| t.motivo.clone())
    }

    /// O que dá para levar para outro dia, sem o que foi escolhido.
    fn resto(&self, r: &Rascunho) -> Vec<Mudanca> {
        let ficam = self.escolha(r);
        self.para_aliviar.iter().filter(|m| !ficam.iter().any(|t| t.id == m.id)).cloned().collect()
    }

    fn oferece_espalhar(&self, r: &Rascunho) -> bool {
        r.modo == "dificil" || self.dias_fora >= 2
    }
}

#[derive(Clone, PartialEq, Default, Serialize, Deserialize, Debug)]
#[serde(default)]
struct Rascunho {
    /// O dia a que as respostas se referem: de outro dia, não valem.
    hoje: String,
    passo: usize,
    modo: String,
    escolhidas: Option<Vec<String>>,
    gatilho: String,
    /// O texto de "Outro momento".
    proprio: String,
    /// `None` = o próximo passo que a tarefa já tem.
    acao: Option<String>,
    espalhar: bool,
    mudando: bool,
    /// Sobras puladas nesta janela.
    pulos: Vec<String>,
}

impl Rascunho {
    fn novo(hoje: &str) -> Self {
        Rascunho { hoje: hoje.into(), modo: "normal".into(), ..Default::default() }
    }

    /// Para "Mudar": parte do que está gravado.
    fn do_gravado(hoje: &str, d: &DiaGravado) -> Self {
        let (gatilho, proprio) = ler_gatilho(d.primeira_hora.as_deref(), d.primeiro_passo.as_deref());
        Rascunho {
            modo: d.modo.clone(),
            escolhidas: Some(d.escolhidas.clone()),
            gatilho,
            proprio,
            mudando: true,
            ..Rascunho::novo(hoje)
        }
    }

    /// O que vai no campo "quando".
    fn quando(&self) -> String {
        match self.gatilho.as_str() {
            "outro" => self.proprio.trim().into(),
            g => g.into(),
        }
    }

    fn acao_de(&self, primeira: Option<&Curta>) -> String {
        self.acao.clone().unwrap_or_else(|| primeira.and_then(|t| t.foco.proximo_passo.clone()).unwrap_or_default())
    }
}

/// O gatilho gravado, de volta para (opção, texto próprio).
fn ler_gatilho(hora: Option<&str>, passo: Option<&str>) -> (String, String) {
    let frase = passo.map(|p| p.split_once(": ").map_or(p, |(a, _)| a));
    let dito = match (hora, frase) {
        (Some(h), _) => h.to_string(),
        (None, Some(f)) if f.starts_with("When ") => f["When ".len()..].to_string(),
        (None, Some(f)) if f == "After lunch" => "lunch is over".into(),
        _ => String::new(),
    };
    if GATILHOS.iter().any(|(v, _)| *v == dito && dito != "outro") {
        (dito, String::new())
    } else {
        ("outro".into(), dito)
    }
}

/// Os pedidos que o servidor mandou para desfazer.
fn desfazer_de(resposta: &Value) -> Vec<Pedido> {
    resposta["desfazer"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let caminho = p["caminho"].as_str()?;
            Some(match p["metodo"].as_str()? {
                "PATCH" => Pedido::patch(caminho, p["corpo"].clone()),
                _ => Pedido::post(caminho, p["corpo"].clone()),
            })
        })
        .collect()
}

fn corpo_comecar(api: &Api, r: &Rascunho, comecar: bool) -> Value {
    let escolha = api.escolha(r);
    let ids: Vec<&str> = escolha.iter().map(|t| t.id.as_str()).collect();
    let mudancas: Vec<Value> = if r.espalhar && api.oferece_espalhar(r) {
        api.resto(r).iter().map(|m| json!({ "id": m.id, "plannedFor": m.para })).collect()
    } else {
        Vec::new()
    };
    json!({ "modo": r.modo, "escolhidas": ids, "quando": r.quando(), "passo": r.acao_de(escolha.first()).trim(),
        "mudancas": mudancas, "comecar": comecar })
}

fn guardado(chave: &str) -> Option<Rascunho> {
    let texto = window().session_storage().ok().flatten()?.get_item(chave).ok().flatten()?;
    serde_json::from_str(&texto).ok()
}

fn guardar(chave: &str, r: &Rascunho) {
    if let (Ok(Some(g)), Ok(texto)) = (window().session_storage(), serde_json::to_string(r)) {
        let _ = g.set_item(chave, &texto);
    }
}

#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    api: RwSignal<Option<Api>>,
    r: RwSignal<Rascunho>,
    titulo: NodeRef<H1>,
    /// Lista de troca aberta: `Some(None)` = juntar outra; `Some(Some(id))` = trocar essa.
    trocar: RwSignal<Option<Option<String>>>,
    ver_mais: RwSignal<bool>,
}

impl Estado {
    fn criar(chave: &'static str) -> Self {
        let api = carregar::<Api>(|| "/api/dia".into()).valor;
        let e = Estado {
            c: Central::usar(),
            api,
            r: RwSignal::new(guardado(chave).unwrap_or_default()),
            titulo: NodeRef::new(),
            trocar: RwSignal::new(None),
            ver_mais: RwSignal::new(false),
        };
        Effect::new(move |_| {
            let Some(hoje) = api.with(|a| a.as_ref().map(|a| a.hoje.clone())) else { return };
            if e.r.with_untracked(|r| r.hoje != hoje) {
                e.r.set(Rascunho::novo(&hoje));
            }
        });
        Effect::new(move |_| e.r.with(|r| guardar(chave, r)));
        e
    }

    fn ler<T: Default>(self, f: impl FnOnce(&Api, &Rascunho) -> T) -> T {
        self.api.with(|a| a.as_ref().map_or_else(T::default, |a| self.r.with(|r| f(a, r))))
    }

    fn ir(self, passo: usize) {
        self.trocar.set(None);
        self.ver_mais.set(false);
        self.r.update(|r| r.passo = passo);
    }

    /// Grava e mostra o aviso com Desfazer.
    fn gravar(self, caminho: &'static str, corpo: Value, aviso: &'static str, depois: impl FnOnce() + 'static) {
        self.c.agir(Pedido::post(caminho, corpo), move |v| {
            self.c.avisar(aviso, desfazer_de(&v));
            depois();
        });
    }

    fn focar_titulo(self) {
        request_animation_frame(move || {
            if let Some(h) = self.titulo.get_untracked() {
                let _ = h.focus();
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fase {
    Carregando,
    Passos,
    Comecado,
    Fechado,
}

/// A moldura comum: carregando, dia fechado, dia já começado ou os passos.
fn tela(e: Estado, fase: Memo<Fase>, passos: impl Fn() -> AnyView + Send + Sync + 'static) -> impl IntoView {
    Effect::new(move |_| {
        fase.track();
        e.focar_titulo();
    });
    view! {
        <main class="dia-tela">
            {move || match fase.get() {
                Fase::Carregando => e.c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> }).into_any(),
                Fase::Fechado => fechado(e).into_any(),
                Fase::Comecado => comecado(e).into_any(),
                Fase::Passos => passos(),
            }}
        </main>
    }
}

fn cabecalho(e: Estado, passo: usize, pergunta: impl Fn() -> String + Send + 'static) -> impl IntoView {
    view! {
        <div class="dia-topo">
            {(passo > 0).then(|| view! { <button type="button" class="dia-leve" on:click=move |_| e.ir(passo - 1)>"Back"</button> })}
            <span class="dia-conta">{format!("step {} of 3", passo + 1)}</span>
        </div>
        <h1 tabindex="-1" node_ref=e.titulo>{pergunta}</h1>
    }
}

fn pular_tudo() -> impl IntoView {
    view! { <p class="dia-pular"><a href="/agora">"Skip and go to Now"</a></p> }
}

fn principal(e: Estado, rotulo: &'static str) -> impl IntoView {
    view! { <button type="submit" class="dia-principal" aria-busy=move || e.c.ocupado.get().to_string()>{rotulo}</button> }
}

/// Os passos ficam num formulário: Enter avança, também com o foco no título, onde cada passo começa.
fn formulario(avancar: impl Fn() + 'static, miolo: impl IntoView + 'static) -> AnyView {
    let avancar = std::rc::Rc::new(avancar);
    let no_titulo = avancar.clone();
    view! {
        <form class="dia-cartao" on:submit=move |ev| {
            ev.prevent_default();
            avancar();
        } on:keydown=move |ev| {
            if ev.key() == "Enter" && !ev.repeat() && event_target::<leptos::web_sys::Element>(&ev).tag_name() == "H1" {
                ev.prevent_default();
                no_titulo();
            }
        }>{miolo}</form>
        {pular_tudo()}
    }
    .into_any()
}

fn linha_da_tarefa(t: &Curta) -> impl IntoView + use<> {
    view! {
        <span class="dia-nome">{t.title.clone()}</span>
        " "
        {area::etiqueta(&t.workspace)}
    }
}

/// Uma opção de rádio com o alvo do tamanho da linha inteira.
fn opcao(nome: &'static str, marcada: impl Fn() -> bool + Send + Sync + 'static, ao_marcar: impl Fn() + 'static, rotulo: impl IntoView + 'static) -> impl IntoView {
    view! {
        <label class="dia-opcao">
            <input type="radio" name=nome prop:checked=marcada on:change=move |_| ao_marcar()/>
            <span>{rotulo}</span>
        </label>
    }
}

/// "Quando [gatilho], eu [passo]".
fn frase(e: Estado, primeira: impl Fn() -> Option<Curta> + Send + Sync + Copy + 'static) -> impl IntoView {
    view! {
        <fieldset class="dia-grupo">
            <legend>"When"</legend>
            <div class="dia-gatilhos">
                {GATILHOS.iter().map(|(v, nome)| opcao("gatilho",
                    move || e.r.with(|r| r.gatilho == *v),
                    move || e.r.update(|r| r.gatilho = v.to_string()), *nome)).collect_view()}
            </div>
            <Show when=move || e.r.with(|r| r.gatilho == "outro")>
                <label class="dia-campo">"Which moment"
                    <input type="text" maxlength="80" autocomplete="off" prop:value=move || e.r.with(|r| r.proprio.clone())
                        on:input=move |ev| e.r.update(|r| r.proprio = event_target_value(&ev))/>
                </label>
            </Show>
        </fieldset>
        <label class="dia-campo">"I will (the first step, a small one)"
            <input type="text" maxlength="280" autocomplete="off" placeholder="open the file"
                prop:value=move || e.r.with(|r| r.acao_de(primeira().as_ref()))
                on:input=move |ev| e.r.update(|r| r.acao = Some(event_target_value(&ev)))/>
        </label>
    }
}

fn fechado(e: Estado) -> impl IntoView {
    let abrir = move |_| e.gravar("/api/dia/fechar", json!({ "fechar": false, "reabrir": true }), "The day is open again.", || ());
    view! {
        <section class="dia-cartao">
            <h1 tabindex="-1" node_ref=e.titulo>"All set. The day is closed."</h1>
            <div class="dia-botoes">
                <a class="dia-principal" href="/agora">"Go to Now"</a>
                <button type="button" on:click=abrir>"Open again"</button>
            </div>
        </section>
    }
}

fn comecado(e: Estado) -> impl IntoView {
    let mudar = move |_| {
        e.api.with_untracked(|a| {
            if let Some((hoje, d)) = a.as_ref().and_then(|a| Some((&a.hoje, a.dia.as_ref()?))) {
                e.r.set(Rascunho::do_gravado(hoje, d));
            }
        });
    };
    view! {
        <section class="dia-cartao">
            <h1 tabindex="-1" node_ref=e.titulo>"The day has started."</h1>
            {move || {
                let (escolhidas, passo, hora) = e.ler(|a, _| {
                    let d = a.dia.clone().unwrap_or_default();
                    (a.escolhidas.clone(), d.primeiro_passo, d.primeira_hora)
                });
                let lista = if escolhidas.is_empty() {
                    view! { <p>"No task chosen."</p> }.into_any()
                } else {
                    view! {
                        <ol class="dia-lista">
                            {escolhidas.iter().map(|t| view! {
                                <li>{linha_da_tarefa(t)}{t.feita.then(|| view! { <span class="dia-feita">"Done"</span> })}</li>
                            }).collect_view()}
                        </ol>
                    }.into_any()
                };
                let comeco = match (hora, passo) {
                    (Some(h), Some(p)) => Some(format!("At {}: {p}", texto::hora(&h))),
                    (Some(h), None) => Some(format!("At {}.", texto::hora(&h))),
                    (None, p) => p,
                };
                view! { {lista}{comeco.map(|c| view! { <p class="dia-frase">{c}</p> })} }
            }}
            <div class="dia-botoes">
                <a class="dia-principal" href="/agora">"Go to Now"</a>
                <button type="button" on:click=mudar>"Change"</button>
            </div>
        </section>
    }
}

#[component]
pub fn Comecar() -> impl IntoView {
    let e = Estado::criar("tarefas:comecar");
    let fase = Memo::new(move |_| {
        e.api.with(|a| match a.as_ref().map(|a| a.dia.as_ref()) {
            None => Fase::Carregando,
            Some(Some(d)) if d.fechou_em.is_some() => Fase::Fechado,
            Some(Some(d)) if d.comecou_em.is_some() && !e.r.with(|r| r.mudando) => Fase::Comecado,
            Some(_) => Fase::Passos,
        })
    });
    let passo = Memo::new(move |_| e.r.with(|r| r.passo));
    Effect::new(move |_| {
        passo.track();
        e.focar_titulo();
    });
    tela(e, fase, move || match passo.get() {
        0 => como_esta(e),
        1 => o_que_importa(e),
        _ => por_onde(e),
    })
}

fn como_esta(e: Estado) -> AnyView {
    formulario(move || e.ir(1), view! {
        {move || e.ler(|a, _| a.dias_fora >= 2).then(|| view! {
            <p class="dia-volta">"Good to see you. Let's start with just today."</p>
        })}
        {cabecalho(e, 0, || "How are you today?".into())}
        <div class="dia-opcoes">
            {MODOS.iter().map(|(v, nome, nota)| opcao("modo",
                move || e.r.with(|r| r.modo == *v),
                move || e.r.update(|r| r.modo = v.to_string()),
                view! { <strong>{*nome}</strong><small>{*nota}</small> })).collect_view()}
        </div>
        <div class="dia-botoes">{principal(e, "Continue")}</div>
    })
}

fn o_que_importa(e: Estado) -> AnyView {
    let pergunta = move || {
        if e.ler(|a, _| a.agora.as_str() >= "15:00") { "What still fits today?" } else { "What matters today?" }.to_string()
    };
    formulario(move || e.ir(2), view! {
        {cabecalho(e, 1, pergunta)}
        {move || e.ler(|a, _| a.resta_min.filter(|_| a.agora.as_str() >= "15:00")).map(|m| view! {
            <p class="dia-nota">{if m == 0 { "Working hours are over.".to_string() } else { format!("{} of working hours left.", texto::duracao(m)) }}</p>
        })}
        {move || ja_marcado(e)}
        {move || escolhidas(e)}
        {move || lista_de_troca(e)}
        {move || espalhar(e)}
        <div class="dia-botoes">{principal(e, "Continue")}</div>
    })
}

/// Compromissos e prazos de verdade: não são escolha, já estão no dia.
fn ja_marcado(e: Estado) -> impl IntoView {
    let (compromissos, prazos, hoje) = e.ler(|a, _| (a.compromissos.clone(), a.prazos_de_hoje.clone(), a.hoje.clone()));
    (!compromissos.is_empty() || !prazos.is_empty()).then(|| view! {
        <ul class="dia-marcado" aria-label="Already scheduled">
            {compromissos.into_iter().map(|c| view! {
                <li><strong>{c.hora.map_or("Today".to_string(), |h| texto::hora(&h))}</strong>" "{c.title}</li>
            }).collect_view()}
            {prazos.into_iter().map(|t| {
                let tipo = if t.foco.fatal { "Hard deadline." } else { "Real due date." };
                let quando = texto::prazo(t.deadline.as_deref(), t.deadline_time.as_deref(), &hoje);
                view! { <li><strong>{tipo}" "{quando}"."</strong>" "{t.title}</li> }
            }).collect_view()}
        </ul>
    })
}

fn escolhidas(e: Estado) -> impl IntoView {
    let lista = e.ler(|a, r| {
        a.escolha(r).into_iter().map(|t| (a.motivo(&r.modo, &t.id), t)).collect::<Vec<_>>()
    });
    let cabe_mais = lista.len() < MAXIMO;
    let vazia = lista.is_empty();
    view! {
        {vazia.then(|| view! { <p>"Nothing chosen. You can go on like this or add one."</p> })}
        <ul class="dia-escolhidas">
            {lista.into_iter().map(|(motivo, t)| {
                let (trocada, tirada, nome) = (t.id.clone(), t.id.clone(), t.title.clone());
                let tirar = move |_| {
                    let ids: Vec<String> = e.ler(|a, r| a.escolha(r).into_iter().map(|t| t.id).filter(|id| *id != tirada).collect());
                    e.trocar.set(None);
                    e.r.update(|r| r.escolhidas = Some(ids));
                };
                view! {
                    <li>
                        <div>
                            {linha_da_tarefa(&t)}
                            <p class="dia-nota">{motivo}{t.estimate_min.map(|m| format!(" · {}", texto::duracao(m)))}</p>
                        </div>
                        <div class="dia-par">
                            <button type="button" aria-label=format!("Swap: {nome}")
                                on:click=move |_| { e.ver_mais.set(false); e.trocar.set(Some(Some(trocada.clone()))) }>"Swap"</button>
                            <button type="button" aria-label=format!("Remove: {}", t.title) on:click=tirar>"Remove"</button>
                        </div>
                    </li>
                }
            }).collect_view()}
        </ul>
        {cabe_mais.then(|| view! {
            <button type="button" class="dia-leve" on:click=move |_| { e.ver_mais.set(false); e.trocar.set(Some(None)) }>"Add another"</button>
        })}
    }
}

fn lista_de_troca(e: Estado) -> Option<impl IntoView + use<>> {
    let alvo = e.trocar.get()?;
    let outras = e.ler(|a, r| {
        let ja = a.escolha(r);
        a.candidatas().into_iter().filter(|t| !ja.iter().any(|x| x.id == t.id)).collect::<Vec<_>>()
    });
    let mostrar = if e.ver_mais.get() { outras.len() } else { A_VISTA };
    let (vazia, ha_mais) = (outras.is_empty(), outras.len() > mostrar);
    let titulo = if alvo.is_some() { "Swap for which one?" } else { "Add which one?" };
    Some(view! {
        <section class="dia-troca" aria-label=titulo>
            <h2>{titulo}</h2>
            {vazia.then(|| view! { <p>"There is nothing else to choose."</p> })}
            <ul>
                {outras.into_iter().take(mostrar).map(|t| {
                    let (novo, velho) = (t.id.clone(), alvo.clone());
                    let escolher = move |_| {
                        let mut ids: Vec<String> = e.ler(|a, r| a.escolha(r).into_iter().map(|t| t.id).collect());
                        match velho.as_ref().and_then(|v| ids.iter().position(|id| id == v)) {
                            Some(i) => ids[i] = novo.clone(),
                            None => ids.push(novo.clone()),
                        }
                        e.trocar.set(None);
                        e.r.update(|r| r.escolhidas = Some(ids));
                    };
                    view! { <li><button type="button" on:click=escolher>{linha_da_tarefa(&t)}</button></li> }
                }).collect_view()}
            </ul>
            <div class="dia-par">
                {ha_mais.then(|| view! { <button type="button" on:click=move |_| e.ver_mais.set(true)>"See more"</button> })}
                <button type="button" on:click=move |_| e.trocar.set(None)>"Leave as is"</button>
            </div>
        </section>
    })
}

fn espalhar(e: Estado) -> Option<impl IntoView + use<>> {
    let (resto, voltando, hoje) = e.ler(|a, r| {
        (if a.oferece_espalhar(r) { a.resto(r) } else { Vec::new() }, a.dias_fora >= 2, a.hoje.clone())
    });
    if resto.is_empty() {
        return None;
    }
    let rotulo = if voltando { "Spread what is left over the next days" } else { "Move the rest to other days" };
    Some(view! {
        <section class="dia-resto">
            <button type="button" aria-pressed=move || e.r.with(|r| r.espalhar).to_string()
                on:click=move |_| e.r.update(|r| r.espalhar = !r.espalhar)>{rotulo}</button>
            <p class="dia-nota">{move || if e.r.with(|r| r.espalhar) {
                "Marked. It changes when you finish the steps, and you can undo it."
            } else {
                "Nothing changes unless you mark it."
            }}</p>
            <ul tabindex="0" aria-label="What would change day">
                {resto.into_iter().map(|m| view! {
                    <li><span>{m.title}</span><strong>{texto::dia_falado(&m.para, &hoje)}</strong></li>
                }).collect_view()}
            </ul>
        </section>
    })
}

fn por_onde(e: Estado) -> AnyView {
    let primeira = move || e.ler(|a, r| a.escolha(r).into_iter().next());
    let enviar = move |comecar: bool| {
        let corpo = e.ler(|a, r| corpo_comecar(a, r, comecar));
        let aviso = if comecar { "Day started. The timer is running." } else { "Day saved." };
        e.gravar("/api/dia/comecar", corpo, aviso, move || {
            e.r.update(|r| *r = Rascunho::novo(&r.hoje));
            // Com o tempo correndo, o próximo lugar é a tarefa: sem mais um clique.
            if comecar {
                let _ = window().location().set_href("/agora");
            }
        });
    };
    let ha = Memo::new(move |_| primeira().is_some());
    formulario(move || enviar(ha.get_untracked()), view! {
        {cabecalho(e, 2, || "Where do you begin?".into())}
        {move || match primeira() {
            Some(t) => view! { <p class="dia-alvo">{linha_da_tarefa(&t)}</p> }.into_any(),
            None => view! { <p>"You didn't choose a task. That's fine."</p> }.into_any(),
        }}
        {frase(e, primeira)}
        <div class="dia-botoes">
            {move || if ha.get() {
                view! {
                    {principal(e, "Start now")}
                    <button type="button" on:click=move |_| enviar(false)>"Save without starting"</button>
                }.into_any()
            } else {
                principal(e, "Save the day").into_any()
            }}
        </div>
    })
}

#[component]
pub fn Fechar() -> impl IntoView {
    let e = Estado::criar("tarefas:fechar");
    let fase = Memo::new(move |_| {
        e.api.with(|a| match a.as_ref() {
            None => Fase::Carregando,
            Some(a) if a.dia.as_ref().is_some_and(|d| d.fechou_em.is_some()) => Fase::Fechado,
            Some(_) => Fase::Passos,
        })
    });
    let passo = Memo::new(move |_| e.r.with(|r| r.passo));
    // A sobra da frente: decidida ou pulada, o foco volta para o título.
    let sobra = Memo::new(move |_| e.ler(|a, r| a.sobraram.iter().find(|t| !r.pulos.contains(&t.id)).cloned()));
    Effect::new(move |_| {
        passo.track();
        sobra.track();
        e.focar_titulo();
    });
    tela(e, fase, move || match passo.get() {
        0 => o_que_fez(e),
        1 => o_que_ficou(e, sobra),
        _ => amanha(e),
    })
}

fn feitas(titulo: &'static str, lista: Vec<Curta>) -> Option<impl IntoView> {
    let resto: Vec<Curta> = lista.iter().skip(A_VISTA).cloned().collect();
    let itens = |v: Vec<Curta>| v.iter().map(|t| view! { <li>{linha_da_tarefa(t)}</li> }).collect_view();
    (!lista.is_empty()).then(|| view! {
        <section class="dia-feitas">
            <h2>{titulo}</h2>
            <ul>{itens(lista.into_iter().take(A_VISTA).collect())}</ul>
            {(!resto.is_empty()).then(|| view! { <details><summary>"See more"</summary><ul>{itens(resto)}</ul></details> })}
        </section>
    })
}

fn o_que_fez(e: Estado) -> AnyView {
    formulario(move || e.ir(1), view! {
        {cabecalho(e, 0, || "What you did today".into())}
        {move || {
            let (minhas, claude, minutos) = e.ler(|a, _| (a.feitas_minhas.clone(), a.feitas_do_claude.clone(), a.minutos_hoje));
            view! {
                {(minhas.is_empty() && claude.is_empty()).then(|| view! { <p>"Nothing marked as done today. You can close the day like this."</p> })}
                {feitas("You", minhas)}
                {feitas("Claude", claude)}
                {(minutos > 0).then(|| view! { <p class="dia-nota">"Time tracked today: "{texto::duracao(minutos)}"."</p> })}
            }
        }}
        <div class="dia-botoes">{principal(e, "Continue")}</div>
    })
}

fn o_que_ficou(e: Estado, sobra: Memo<Option<Curta>>) -> AnyView {
    let pergunta = move || {
        if sobra.with(Option::is_some) { "What to do with this one?" } else { "Nothing left to decide." }.to_string()
    };
    formulario(move || e.ir(2), view! {
        {cabecalho(e, 1, pergunta)}
        {move || sobra.get().map(|t| uma_sobra(e, t))}
        <div class="dia-botoes">
            {move || if sobra.with(Option::is_some) {
                view! { <button type="submit" class="dia-leve">"Go on without deciding the rest"</button> }.into_any()
            } else {
                principal(e, "Continue").into_any()
            }}
        </div>
    })
}

fn uma_sobra(e: Estado, t: Curta) -> impl IntoView {
    let (hoje, proximo) = e.api.with_untracked(|a| a.as_ref().map_or_else(Default::default, |a| (a.hoje.clone(), a.amanha.clone())));
    let outro = RwSignal::new(None::<String>);
    let id = StoredValue::new(t.id.clone());
    let destino = move |para: String, aviso: &'static str| {
        let corpo = json!({ "fechar": false, "destinos": [{ "id": id.get_value(), "para": para }] });
        e.gravar("/api/dia/fechar", corpo, aviso, || ());
    };
    let minimo = texto::somar_dias(&hoje, 1);
    let prazo = t.deadline.as_deref().map(|d| texto::prazo(Some(d), t.deadline_time.as_deref(), &hoje));
    let amanha = texto::dia_falado(&proximo, &hoje);
    view! {
        <p class="dia-alvo">{linha_da_tarefa(&t)}</p>
        {prazo.map(|p| view! { <p class="dia-nota">{p}</p> })}
        <div class="dia-botoes">
            <button type="button" class="dia-principal" on:click=move |_| destino(proximo.clone(), "Moved to another day.")>{amanha}</button>
            <button type="button" aria-expanded=move || outro.with(Option::is_some).to_string()
                on:click=move |_| outro.update(|o| *o = o.is_none().then(String::new))>"Another day"</button>
            <button type="button" on:click=move |_| destino("esperar".into(), "Waiting. It comes back in 3 working days.")>"Waiting for someone"</button>
            <button type="button" on:click=move |_| destino("desistir".into(), "Off the list.")>"I won't do it"</button>
        </div>
        <Show when=move || outro.with(Option::is_some)>
            <div class="dia-data">
                <label class="dia-campo">"Which day"
                    <input type="date" min=minimo.clone() prop:value=move || outro.get().unwrap_or_default()
                        on:input=move |ev| outro.set(Some(event_target_value(&ev)))
                        // Enter aqui muda o dia; sem isso o formulário passaria de passo.
                        on:keydown=move |ev| if ev.key() == "Enter" {
                            ev.prevent_default();
                            if let Some(d) = outro.get_untracked().filter(|d| !d.is_empty()) {
                                destino(d, "Moved to another day.");
                            }
                        }/>
                </label>
                <button type="button" disabled=move || outro.with(|o| o.as_deref().is_none_or(str::is_empty))
                    on:click=move |_| destino(outro.get_untracked().unwrap_or_default(), "Moved to another day.")>"Move to that day"</button>
            </div>
        </Show>
        <button type="button" class="dia-leve" on:click=move |_| {
            e.r.update(|r| r.pulos.push(id.get_value()));
        }>"Skip this one"</button>
    }
}

fn amanha(e: Estado) -> AnyView {
    let escolhida = move || e.ler(|a, r| a.de_amanha(r));
    let pergunta = move || {
        e.ler(|a, _| match texto::dia_falado(&a.amanha, &a.hoje).as_str() {
            "Tomorrow" => "Where do you begin tomorrow?".to_string(),
            dia => format!("Where do you begin? ({dia})"),
        })
    };
    let fechar = move || {
        let corpo = e.ler(|a, r| {
            let amanha = a.de_amanha(r).map(|t| {
                json!({ "taskId": t.id, "quando": r.quando(), "passo": r.acao_de(Some(&t)).trim() })
            });
            json!({ "amanha": amanha })
        });
        e.gravar("/api/dia/fechar", corpo, "Day closed.", move || e.r.update(|r| *r = Rascunho::novo(&r.hoje)));
    };
    formulario(fechar, view! {
        {cabecalho(e, 2, pergunta)}
        <div class="dia-opcoes">
            {move || {
                let todas = e.ver_mais.get();
                let (lista, ha_mais) = e.ler(|a, r| {
                    let mut lista = a.para_amanha.clone();
                    if todas {
                        for t in a.candidatas() {
                            if !lista.iter().any(|x| x.id == t.id) {
                                lista.push(t);
                            }
                        }
                    } else {
                        lista.truncate(MAXIMO);
                        // A marcada continua à vista depois de "Ver outras".
                        if let Some(t) = a.de_amanha(r).filter(|t| !lista.iter().any(|x| x.id == t.id)) {
                            lista.push(t);
                        }
                    }
                    let ha_mais = !todas && a.candidatas().len() > lista.len();
                    (lista, ha_mais)
                });
                view! {
                    {lista.into_iter().map(|t| {
                        let (marcada, novo) = (t.id.clone(), t.id.clone());
                        opcao("amanha",
                            move || e.ler(|a, r| a.de_amanha(r).is_some_and(|x| x.id == marcada)),
                            move || e.r.update(|r| {
                                r.escolhidas = Some(vec![novo.clone()]);
                                r.acao = None;
                            }),
                            linha_da_tarefa(&t))
                    }).collect_view()}
                    {opcao("amanha",
                        move || e.ler(|a, r| a.de_amanha(r).is_none()),
                        move || e.r.update(|r| r.escolhidas = Some(Vec::new())),
                        "Decide tomorrow")}
                    {ha_mais.then(|| view! { <button type="button" class="dia-leve" on:click=move |_| e.ver_mais.set(true)>"See others"</button> })}
                }
            }}
        </div>
        <Show when=move || escolhida().is_some()>{frase(e, escolhida)}</Show>
        <div class="dia-botoes">{principal(e, "Close the day")}</div>
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn t(id: &str) -> Curta {
        Curta { id: id.into(), ..Default::default() }
    }

    fn api() -> Api {
        Api {
            hoje: "2026-12-28".into(),
            sugeridas: Sugeridas { normal: vec![t("a"), t("b"), t("c")], leve: vec![t("b"), t("a")], dificil: vec![t("a")] },
            outras: vec![t("d")],
            para_aliviar: vec![Mudanca { id: "a".into(), ..Default::default() }, Mudanca { id: "d".into(), para: "2026-12-29".into(), ..Default::default() }],
            ..Default::default()
        }
    }

    fn ids(v: Vec<Curta>) -> Vec<String> {
        v.into_iter().map(|t| t.id).collect()
    }

    #[test]
    fn escolha_segue_o_modo_ate_a_pessoa_mexer() {
        let mut a = api();
        let mut r = Rascunho::novo("2026-12-28");
        assert_eq!(ids(a.escolha(&r)), ["a", "b", "c"]);
        r.modo = "leve".into();
        assert_eq!(ids(a.escolha(&r)), ["b", "a"]);
        a.dia = Some(DiaGravado { escolhidas: vec!["d".into()], ..Default::default() });
        assert_eq!(ids(a.escolha(&r)), ["d"], "o que ficou marcado ontem vale mais que a sugestão");
        r.escolhidas = Some(vec!["c".into(), "sumiu".into()]);
        assert_eq!(ids(a.escolha(&r)), ["c"], "tarefa concluída por fora sai");
        r.escolhidas = Some(Vec::new());
        assert!(a.escolha(&r).is_empty());
    }

    #[test]
    fn so_espalha_quando_marcado_e_nunca_o_escolhido() {
        let a = api();
        let mut r = Rascunho { espalhar: true, ..Rascunho::novo("2026-12-28") };
        assert_eq!(corpo_comecar(&a, &r, true)["mudancas"], json!([]), "dia normal não oferece");
        r.modo = "dificil".into();
        let corpo = corpo_comecar(&a, &r, false);
        assert_eq!((&corpo["escolhidas"], &corpo["comecar"]), (&json!(["a"]), &json!(false)));
        assert_eq!(corpo["mudancas"], json!([{"id": "d", "plannedFor": "2026-12-29"}]));
        r.espalhar = false;
        assert_eq!(corpo_comecar(&a, &r, false)["mudancas"], json!([]));
    }

    #[test]
    fn gatilho_vai_e_volta() {
        let l = |h: Option<&str>, p: Option<&str>| ler_gatilho(h, p);
        let par = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(l(None, Some("When I finish my coffee: abrir: o modelo")), par("I finish my coffee", ""));
        assert_eq!(l(None, Some("After lunch")), par("lunch is over", ""));
        assert_eq!(l(Some("09:30"), Some("ligar")), par("09:30", ""));
        assert_eq!(l(Some("14:00"), None), par("outro", "14:00"));
        assert_eq!(l(None, Some("When a reunião acabar ☕: ligar")), par("outro", "a reunião acabar ☕"));
        assert_eq!(l(None, Some("só o passo")), par("", ""));
        let r = Rascunho { gatilho: "outro".into(), proprio: "  chegar  ".into(), ..Default::default() };
        assert_eq!(r.quando(), "chegar");
    }

    #[test]
    fn desfazer_e_passo_sugerido() {
        let v = json!({"desfazer": [{"metodo": "PATCH", "caminho": "/api/tasks/a", "corpo": {"plannedFor": null}},
            {"metodo": "POST", "caminho": "/api/dia/comecar", "corpo": {}}]});
        let p = desfazer_de(&v);
        assert_eq!((p.len(), p[0].metodo, p[1].metodo), (2, "PATCH", "POST"));
        let com = Curta { foco: Foco { proximo_passo: Some("abrir".into()), ..Default::default() }, ..t("a") };
        let mut r = Rascunho::default();
        assert_eq!(r.acao_de(Some(&com)), "abrir");
        r.acao = Some(String::new());
        assert_eq!(r.acao_de(Some(&com)), "", "apagar o campo vale");
    }

    #[test]
    fn amanha_por_padrao_e_a_primeira() {
        let a = Api { para_amanha: vec![t("x"), t("y")], ..api() };
        let mut r = Rascunho::default();
        assert_eq!(a.de_amanha(&r).map(|t| t.id), Some("x".into()));
        r.escolhidas = Some(Vec::new());
        assert!(a.de_amanha(&r).is_none());
    }
}
