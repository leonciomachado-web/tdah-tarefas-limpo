//! A janela "Nova tarefa": tarefa, trabalho com etapas ou objetivo. Título e resumo são
//! obrigatórios; sem prazo, fica para daqui a 7 dias como data própria. Sucede `NovoPainel.tsx` e
//! `lib/novo.ts`.

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use super::area;
use super::central::Central;
use super::escolher::EscolherTarefa;
use super::ficha::repete::{Regra, Repete};
use super::foco::quem;
use super::moldura::{Avisos, guardado, guardar};
use super::pedidos::{self, Pedido};
use super::tipos::Citada;
use super::{rapida, texto};

const CHAVE_AREA: &str = "novo-area";
const PRAZO_PADRAO: i64 = 7;

#[derive(Clone, Copy, PartialEq)]
enum Tipo {
    Tarefa,
    Etapas,
    Objetivo,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Form {
    pub titulo: String,
    pub resumo: String,
    pub area: String,
    pub dia: String,
    pub hora: String,
    pub prazo: String,
    pub minutos: String,
    pub pasta: String,
    pub meta: String,
    pub mae: Option<Citada>,
    pub depende: Option<Citada>,
    pub etapas: String,
    pub em_sequencia: bool,
    /// `eu`, `claude`, `terceiro` ou vazio.
    pub quem: String,
    /// `real`, `meta` ou vazio.
    pub tipo_prazo: String,
    pub passo: String,
    pub regra: Regra,
}

fn corpo(campos: &[(&str, Value)]) -> Value {
    let cheio = |v: &Value| !v.is_null() && v.as_str() != Some("");
    Value::Object(campos.iter().filter(|(_, v)| cheio(v)).map(|(k, v)| (k.to_string(), v.clone())).collect::<Map<_, _>>())
}

impl Form {
    /// Junta o que foi digitado no título (`#área !30/12 @amanhã ~30m`): vale mais que o campo.
    pub fn com_rapida(&self, hoje: &str) -> Form {
        let r = rapida::ler(&self.titulo, hoje);
        Form {
            titulo: r.titulo,
            area: r.area.map_or_else(|| self.area.clone(), String::from),
            dia: r.dia.unwrap_or_else(|| self.dia.clone()),
            prazo: r.prazo.unwrap_or_else(|| self.prazo.clone()),
            minutos: r.minutos.map_or_else(|| self.minutos.clone(), |m| m.to_string()),
            ..self.clone()
        }
    }

    /// O que vai de fato: o que só vale para tarefa simples, a repetição e o prazo que ficou vazio.
    fn completo(&self, tipo: Tipo, hoje: &str) -> Form {
        let mut f = self.clone();
        if tipo != Tipo::Tarefa {
            (f.quem, f.tipo_prazo, f.passo, f.regra) = Default::default();
        }
        if f.regra.repete() {
            // Quem se repete não tem dia planejado: o dia digitado vira o começo. No mensal, o
            // começo é o dia do mês escolhido.
            let dia = std::mem::take(&mut f.dia);
            if !dia.is_empty() && f.regra.frequency.as_deref() != Some("monthly") {
                f.regra.start_date = Some(dia);
            }
            return f;
        }
        if tipo != Tipo::Objetivo && f.prazo.is_empty() {
            let mut prazo = texto::somar_dias(hoje, PRAZO_PADRAO).max(f.dia.clone());
            if let Some(mae) = f.mae.as_ref().and_then(|m| m.deadline.clone()).filter(|p| !p.is_empty()) {
                prazo = prazo.min(mae);
            }
            f.prazo = prazo;
            f.tipo_prazo = "meta".into();
        }
        f
    }

    /// O corpo do `PATCH /api/foco/{id}`; `None` = nada a guardar.
    fn corpo_foco(&self) -> Option<Value> {
        let v = corpo(&[
            ("quemFaz", json!(self.quem)),
            ("prazoTipo", json!(self.tipo_prazo)),
            ("proximoPasso", json!(self.passo.trim())),
        ]);
        v.as_object().is_some_and(|m| !m.is_empty()).then_some(v)
    }

    pub fn lista_de_etapas(&self) -> Vec<String> {
        self.etapas.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
    }

    /// `None` = pode salvar.
    fn falta(&self, tipo: Tipo) -> Option<&'static str> {
        if self.titulo.trim().is_empty() {
            return Some("Write what needs to be done.");
        }
        if tipo == Tipo::Objetivo {
            return None;
        }
        if self.resumo.trim().is_empty() {
            return Some("Write the summary: one or two sentences on what this is about. Just an idea? Use Note, at the top.");
        }
        if !self.prazo.is_empty() && self.dia > self.prazo {
            return Some("The planned day is after the due date.");
        }
        if self.mae.as_ref().and_then(|m| m.deadline.as_ref()).is_some_and(|p| !p.is_empty() && self.prazo > *p) {
            return Some("The due date is after the parent task's due date.");
        }
        if tipo == Tipo::Etapas && self.lista_de_etapas().is_empty() {
            return Some("Write at least one step.");
        }
        None
    }

    fn corpo_tarefa(&self) -> Value {
        let mut v = corpo(&[
            ("title", json!(self.titulo.trim())),
            ("description", json!(self.resumo.trim())),
            ("workspace", json!(self.area)),
            ("plannedFor", json!(self.dia)),
            ("plannedTime", json!(self.hora)),
            ("deadline", json!(self.prazo)),
            ("estimateMin", json!(self.minutos.trim().parse::<i64>().ok().filter(|m| *m > 0))),
            ("sourcePath", json!(texto::caminho_colado(&self.pasta))),
            ("goalId", json!(self.meta)),
            ("parentId", json!(self.mae.as_ref().map(|m| &m.id))),
            ("dependsOnId", json!(self.depende.as_ref().map(|m| &m.id))),
        ]);
        if self.regra.repete() {
            let campos = self.regra.campos();
            for (k, x) in campos.as_object().into_iter().flatten().filter(|(_, x)| !x.is_null()) {
                v[k.as_str()] = x.clone();
            }
        }
        v
    }

    fn corpo_etapa(&self, titulo: &str, raiz: &str, anterior: Option<&str>) -> Value {
        corpo(&[
            ("title", json!(titulo)),
            ("description", json!(format!("Step of: {}. {}", self.titulo.trim(), self.resumo.trim()))),
            ("workspace", json!(self.area)),
            ("deadline", json!(self.prazo)),
            ("sourcePath", json!(texto::caminho_colado(&self.pasta))),
            ("goalId", json!(self.meta)),
            ("parentId", json!(raiz)),
            // A cadeia liga etapa com etapa; a maior fica fora, senão a primeira nasce parada.
            ("dependsOnId", json!(anterior.filter(|_| self.em_sequencia))),
        ])
    }
}

/// Cria a tarefa maior e as etapas. `feitas` guarda os ids já criados: repetir depois de uma falha
/// continua de onde parou, sem duplicar.
async fn criar_com_etapas(f: Form, feitas: StoredValue<Vec<String>>) -> Result<(), String> {
    let criar = async |corpo: Value| {
        let r = Pedido::post("/api/tasks", corpo).enviar().await?;
        r["task"]["id"].as_str().map(String::from).ok_or_else(|| "The app did not return the created task.".to_string())
    };
    if feitas.with_value(Vec::is_empty) {
        let raiz = criar(f.corpo_tarefa()).await?;
        feitas.update_value(|v| v.push(raiz));
    }
    let ja = feitas.with_value(Vec::len) - 1;
    for titulo in f.lista_de_etapas().iter().skip(ja) {
        let ids = feitas.get_value();
        let anterior = (ids.len() > 1).then(|| ids[ids.len() - 1].as_str());
        let id = criar(f.corpo_etapa(titulo, &ids[0], anterior)).await?;
        feitas.update_value(|v| v.push(id));
    }
    Ok(())
}

const SEM_FOCO: &str = "but who does it, the type of date and the first step could not be saved";

/// Depois de criadas. Falha aqui não desfaz nem repete a criação: só é contada.
async fn gravar_foco(ids: &[String], corpo: Option<Value>) -> Option<String> {
    let corpo = corpo?;
    let mut falha = None;
    for id in ids {
        if let Err(e) = Pedido::foco(id, corpo.clone()).enviar().await {
            falha = Some(e);
        }
    }
    falha
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    id: String,
    title: String,
    status: String,
    #[serde(default)]
    sub_goals: Vec<Meta>,
}

fn achatar(v: Vec<Meta>) -> Vec<(String, String)> {
    v.into_iter()
        .flat_map(|m| {
            let eu = (m.status == "ativo").then_some((m.id, m.title));
            eu.into_iter().chain(achatar(m.sub_goals)).collect::<Vec<_>>()
        })
        .collect()
}

#[component]
pub fn Nova() -> impl IntoView {
    let c = Central::usar();
    let janela = NodeRef::<html::Dialog>::new();
    Effect::new(move |_| {
        let abrir = c.nova.get();
        if let Some(j) = janela.get() {
            if abrir && !j.open() {
                let _ = j.show_modal();
            } else if !abrir && j.open() {
                j.close();
            }
        }
    });
    view! {
        <dialog class="janela" node_ref=janela aria-label="New task" on:close=move |_| c.nova.set(false)>
            {move || c.nova.get().then(|| view! { <Formulario/> })}
        </dialog>
    }
}

#[component]
fn Formulario() -> impl IntoView {
    let c = Central::usar();
    let hoje = StoredValue::new(texto::dia_sp(js_sys::Date::now() as i64));
    let area_salva = guardado(CHAVE_AREA).filter(|a| area::AREAS.iter().any(|(id, _)| id == a)).unwrap_or_else(|| "pessoal".into());
    let form = RwSignal::new(Form { area: area_salva, em_sequencia: true, ..Default::default() });
    let tipo = RwSignal::new(Tipo::Tarefa);
    let falta = RwSignal::new(None::<&'static str>);
    let feitas = StoredValue::new(Vec::<String>::new());
    let metas = RwSignal::new(Vec::<(String, String)>::new());
    spawn_local(async move {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Metas {
            Lista(Vec<Meta>),
            Objeto { goals: Vec<Meta> },
        }
        // Sem metas o campo some; não vale um erro no meio do formulário.
        if let Ok(m) = pedidos::ler::<Metas>("/api/goals").await {
            metas.set(achatar(match m {
                Metas::Lista(v) | Metas::Objeto { goals: v } => v,
            }));
        }
    });
    // O que vale, já com a escrita rápida do título.
    let vale = Memo::new(move |_| {
        let t = tipo.get();
        form.with(|f| hoje.with_value(|h| f.com_rapida(h).completo(t, h)))
    });
    let entendi = move || {
        let r = form.with(|f| hoje.with_value(|h| rapida::ler(&f.titulo, h)));
        let mut v = Vec::new();
        v.extend(r.area.map(|a| format!("area {}", area::nome(a))));
        v.extend(r.dia.map(|d| format!("day {}", hoje.with_value(|h| texto::dia_falado(&d, h)))));
        v.extend(r.prazo.map(|d| format!("due {}", hoje.with_value(|h| texto::dia_falado(&d, h)))));
        v.extend(r.minutos.map(|m| format!("duration {}", texto::duracao(m))));
        (!v.is_empty()).then(|| view! { <small>"Understood: " {v.join(", ")} "."</small> })
    };
    let salvar = move |ev: ev::SubmitEvent| {
        ev.prevent_default();
        let f = vale.get_untracked();
        let t = tipo.get_untracked();
        falta.set(f.falta(t));
        if falta.get_untracked().is_some() || c.ocupado.get_untracked() {
            return;
        }
        guardar(CHAVE_AREA, &f.area);
        let nome = f.titulo.clone();
        match t {
            Tipo::Tarefa => {
                c.ocupado.set(true);
                spawn_local(async move {
                    match Pedido::post("/api/tasks", f.corpo_tarefa()).enviar().await {
                        Err(e) => c.erro.set(Some(e)),
                        Ok(r) => {
                            c.erro.set(None);
                            c.nova.set(false);
                            let ids: Vec<String> = r["task"]["id"].as_str().map(String::from).into_iter().collect();
                            match gravar_foco(&ids, f.corpo_foco()).await {
                                None => c.avisar(format!("Task created: {nome}."), vec![]),
                                Some(e) => c.erro.set(Some(format!("The task was created, {SEM_FOCO}. {e} Set them in the details, without creating it again."))),
                            }
                        }
                    }
                    c.recarregar();
                    c.ocupado.set(false);
                });
            }
            Tipo::Objetivo => {
                let corpo = corpo(&[("title", json!(nome)), ("description", json!(f.resumo.trim())), ("parentGoalId", json!(f.meta))]);
                c.agir(Pedido::post("/api/goals", corpo), move |_| {
                    c.nova.set(false);
                    c.avisar(format!("Goal created: {nome}."), vec![]);
                });
            }
            Tipo::Etapas => {
                c.ocupado.set(true);
                spawn_local(async move {
                    let foco = f.corpo_foco();
                    match criar_com_etapas(f, feitas).await {
                        Ok(()) => {
                            let falha = gravar_foco(&feitas.get_value(), foco).await;
                            c.erro.set(falha.map(|e| format!("The steps were created, {SEM_FOCO}. {e} Set them in the details, without creating them again.")));
                            c.nova.set(false);
                            c.avisar(format!("Created with its steps: {nome}."), vec![]);
                        }
                        Err(e) => c.erro.set(Some(format!("{e} Click Create again: what was already created is not repeated."))),
                    }
                    c.recarregar();
                    c.ocupado.set(false);
                });
            }
        }
    };
    let campo = move |rotulo: &'static str, tipo: &'static str, ver: fn(&Form) -> &String, por: fn(&mut Form, String)| view! {
        <label>{rotulo}<input type=tipo autocomplete="off" prop:value=move || form.with(|f| ver(f).clone())
            on:input=move |ev| form.update(|f| por(f, event_target_value(&ev)))/></label>
    };
    let atalho = move |rotulo: &'static str, dias: fn(&str) -> String, por: fn(&mut Form, String)| view! {
        <button type="button" on:click=move |_| { let d = hoje.with_value(|h| dias(h)); form.update(|f| por(f, d)); }>{rotulo}</button>
    };
    let sexta: fn(&str) -> String = |h| {
        let faltam = texto::dia_da_semana(h).map_or(0, |n| (4 + 7 - n) % 7);
        texto::somar_dias(h, faltam as i64)
    };
    let por_dia: fn(&mut Form, String) = |f, v| f.dia = v;
    let por_prazo: fn(&mut Form, String) = |f, v| f.prazo = v;
    let nao_objetivo = move || tipo.get() != Tipo::Objetivo;
    view! {
        <form class="ficha" on:submit=salvar>
            <div class="cabeca">
                <h2>"New task"</h2>
                <button type="button" class="fechar" on:click=move |_| c.nova.set(false)>"Close"</button>
            </div>
            <Avisos/>
            <div class="acoes" role="group" aria-label="What to create">
                {[(Tipo::Tarefa, "Task"), (Tipo::Etapas, "Work with steps"), (Tipo::Objetivo, "Goal")].map(|(t, nome)| view! {
                    <button type="button" aria-pressed=move || (tipo.get() == t).to_string() on:click=move |_| tipo.set(t)>{nome}</button>
                }).collect_view()}
            </div>
            <label>"What needs to be done?"
                <input type="text" autocomplete="off" autofocus placeholder="Call the accountant #personal !friday @tomorrow ~30m"
                    prop:value=move || form.with(|f| f.titulo.clone())
                    on:input=move |ev| form.update(|f| f.titulo = event_target_value(&ev))/>
                {entendi}
            </label>
            <label>"Summary: what this is about and where it stands"
                <textarea rows="3" prop:value=move || form.with(|f| f.resumo.clone())
                    on:input=move |ev| form.update(|f| f.resumo = event_target_value(&ev))></textarea>
            </label>
            <Show when=nao_objetivo>
                <div class="campos">
                    <div>
                        {campo("Planned day (optional)", "date", |f| &f.dia, por_dia)}
                        <div class="acoes miudas">
                            {atalho("Today", |h| h.into(), por_dia)}
                            {atalho("Tomorrow", |h| texto::somar_dias(h, 1), por_dia)}
                            {atalho("No day", |_| String::new(), por_dia)}
                        </div>
                    </div>
                    <div>
                        {campo("Due", "date", |f| &f.prazo, por_prazo)}
                        <div class="acoes miudas">
                            {atalho("Today", |h| h.into(), por_prazo)}
                            {atalho("Tomorrow", |h| texto::somar_dias(h, 1), por_prazo)}
                            {atalho("Friday", sexta, por_prazo)}
                        </div>
                        <Show when=move || vale.with(|f| !f.regra.repete()) && form.with(|f| hoje.with_value(|h| f.com_rapida(h).prazo.is_empty()))>
                            <small>"No due date? It is set 7 days from now, as your own date."</small>
                        </Show>
                    </div>
                    <label>"Area"
                        <select prop:value=move || form.with(|f| f.area.clone())
                            on:change=move |ev| form.update(|f| f.area = event_target_value(&ev))>{area::opcoes()}</select>
                    </label>
                </div>
                <Show when=move || tipo.get() == Tipo::Etapas>
                    <label>"Steps, one per line"
                        <textarea rows="4" prop:value=move || form.with(|f| f.etapas.clone())
                            on:input=move |ev| form.update(|f| f.etapas = event_target_value(&ev))></textarea>
                    </label>
                    <label class="marcar"><input type="checkbox" prop:checked=move || form.with(|f| f.em_sequencia)
                        on:change=move |ev| form.update(|f| f.em_sequencia = event_target_checked(&ev))/>
                        " A step only starts when the previous one ends"</label>
                </Show>
                <details>
                    <summary>"More options"</summary>
                    <div class="campos">
                        {campo("Time", "time", |f| &f.hora, |f, v| f.hora = v)}
                        {campo("Duration in minutes", "number", |f| &f.minutos, |f, v| f.minutos = v)}
                    </div>
                    <Show when=move || tipo.get() == Tipo::Tarefa>
                        <label>"First step"
                            <input type="text" autocomplete="off" maxlength="280" prop:value=move || form.with(|f| f.passo.clone())
                                on:input=move |ev| form.update(|f| f.passo = event_target_value(&ev))/>
                        </label>
                        <div class="ficha-grupo" role="group" aria-label="Who does it">
                            <span class="ficha-rotulo">"Who does it"</span>
                            <div class="acoes">
                                {["eu", "claude", "terceiro"].map(|q| view! {
                                    <button type="button" aria-pressed=move || form.with(|f| f.quem == q).to_string()
                                        on:click=move |_| form.update(|f| f.quem = if f.quem == q { String::new() } else { q.into() })>{quem(q)}</button>
                                }).collect_view()}
                            </div>
                        </div>
                        <div class="ficha-grupo" role="group" aria-label="Type of date">
                            <span class="ficha-rotulo">"Type of date"</span>
                            <div class="acoes">
                                {[("real", "Set by others", "someone expects it by then"), ("meta", "My own date", "I can change it")].map(|(v, nome, explica)| view! {
                                    <button type="button" class="ficha-duas" aria-pressed=move || form.with(|f| f.tipo_prazo == v).to_string()
                                        on:click=move |_| form.update(|f| f.tipo_prazo = if f.tipo_prazo == v { String::new() } else { v.into() })>
                                        <strong>{nome}</strong><span>{explica}</span>
                                    </button>
                                }).collect_view()}
                            </div>
                        </div>
                        <Repete regra=Signal::derive(move || form.with(|f| f.regra.clone())) hoje=Signal::derive(move || hoje.get_value())
                            mudar=Callback::new(move |r| form.update(|f| f.regra = r))/>
                    </Show>
                    {campo("Folder", "text", |f| &f.pasta, |f, v| f.pasta = v)}
                    <Show when=move || tipo.get() == Tipo::Tarefa>
                        <EscolherTarefa rotulo="Part of" escolhida=Signal::derive(move || form.with(|f| f.mae.clone()))
                            ao_escolher=Callback::new(move |t| form.update(|f| f.mae = t))/>
                        <EscolherTarefa rotulo="Only starts after" escolhida=Signal::derive(move || form.with(|f| f.depende.clone()))
                            ao_escolher=Callback::new(move |t| form.update(|f| f.depende = t))/>
                    </Show>
                </details>
            </Show>
            <Show when=move || !metas.with(Vec::is_empty)>
                <label>{move || if nao_objetivo() { "Linked goal" } else { "Inside which goal" }}
                    <select on:change=move |ev| form.update(|f| f.meta = event_target_value(&ev))>
                        <option value="">"None"</option>
                        {move || metas.get().into_iter().map(|(id, nome)| view! { <option value=id>{nome}</option> }).collect_view()}
                    </select>
                </label>
            </Show>
            {move || falta.get().map(|m| view! { <p class="falta" role="alert">{m}</p> })}
            <div class="acoes">
                <button type="submit" class="forte">"Create"</button>
            </div>
        </form>
    }
}

use leptos::ev;

#[cfg(test)]
mod testes {
    use super::*;

    fn form() -> Form {
        Form { titulo: "t".into(), resumo: "r".into(), area: "pessoal".into(), prazo: "2026-12-30".into(), ..Default::default() }
    }

    #[test]
    fn o_que_falta() {
        assert_eq!(form().falta(Tipo::Tarefa), None);
        assert!(Form { resumo: " ".into(), ..form() }.falta(Tipo::Tarefa).unwrap().contains("summary"));
        assert_eq!(Form { prazo: String::new(), ..form() }.falta(Tipo::Tarefa), None, "o prazo não trava");
        assert!(Form { dia: "2026-12-31".into(), ..form() }.falta(Tipo::Tarefa).is_some());
        let mae = Some(Citada { deadline: Some("2026-12-29".into()), ..Default::default() });
        assert!(Form { mae, ..form() }.falta(Tipo::Tarefa).unwrap().contains("parent task"));
        assert!(form().falta(Tipo::Etapas).unwrap().contains("step"));
        assert_eq!(Form { titulo: "o".into(), ..Default::default() }.falta(Tipo::Objetivo), None);
    }

    #[test]
    fn sem_prazo_vale_sete_dias_como_data_minha() {
        const HOJE: &str = "2026-12-28";
        let vazio = Form { prazo: String::new(), ..form() };
        let f = vazio.completo(Tipo::Tarefa, HOJE);
        assert_eq!((f.prazo.as_str(), f.tipo_prazo.as_str()), ("2027-01-04", "meta"));
        assert_eq!(f.corpo_foco(), Some(json!({"prazoTipo": "meta"})));
        assert_eq!(Form { dia: "2027-01-20".into(), ..vazio.clone() }.completo(Tipo::Tarefa, HOJE).prazo, "2027-01-20");
        let mae = Some(Citada { deadline: Some("2026-12-29".into()), ..Default::default() });
        assert_eq!(Form { mae, ..vazio.clone() }.completo(Tipo::Tarefa, HOJE).prazo, "2026-12-29");
        let f = Form { quem: "claude".into(), passo: " abrir ".into(), tipo_prazo: "real".into(), ..form() };
        assert_eq!(f.completo(Tipo::Tarefa, HOJE).corpo_foco(), Some(json!({"quemFaz": "claude", "prazoTipo": "real", "proximoPasso": "abrir"})));
        assert_eq!(f.completo(Tipo::Etapas, HOJE).corpo_foco(), None, "campos escondidos não vão");
        assert_eq!(vazio.completo(Tipo::Objetivo, HOJE).prazo, "");
    }

    #[test]
    fn repetida_nao_leva_dia_nem_prazo_inventado() {
        const HOJE: &str = "2026-12-28";
        let regra = Regra::default().com_tipo("daily", HOJE);
        let f = Form { prazo: String::new(), dia: "2026-12-29".into(), regra, ..form() }.completo(Tipo::Tarefa, HOJE);
        assert_eq!(f.corpo_tarefa(), json!({"title": "t", "description": "r", "workspace": "pessoal",
            "frequency": "daily", "everyX": 1, "startDate": "2026-12-29"}));
        assert_eq!((f.falta(Tipo::Tarefa), f.corpo_foco()), (None, None));
    }

    #[test]
    fn corpos() {
        let f = Form { titulo: "Ligar #musica !30/12 ~1h".into(), ..form() }.com_rapida("2026-12-28");
        assert_eq!(f.corpo_tarefa(), json!({"title": "Ligar", "description": "r", "workspace": "musica", "deadline": "2026-12-30", "estimateMin": 60}));
        let f = Form { etapas: " um \n\n dois".into(), em_sequencia: true, ..form() };
        assert_eq!(f.lista_de_etapas(), ["um", "dois"]);
        assert_eq!(f.corpo_etapa("um", "raiz", None).get("dependsOnId"), None);
        assert_eq!(f.corpo_etapa("dois", "raiz", Some("a"))["dependsOnId"], "a");
        assert_eq!(Form { em_sequencia: false, ..f }.corpo_etapa("dois", "raiz", Some("a")).get("dependsOnId"), None);
    }
}
