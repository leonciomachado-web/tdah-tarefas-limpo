//! A tela Decidir: uma pergunta por vez (propostas da IA, respostas paradas, tarefas adiadas demais
//! e tarefas sem resumo). A fila vem de `GET /api/decidir`.
//!
//! O texto das propostas vem de fora: entra na página só como texto.

use std::time::Duration;

use leptos::html::H1;
use leptos::task::spawn_local;

use crate::comum::prelude::*;

#[derive(Clone, PartialEq, Deserialize, Default)]
#[serde(default)]
struct Citado {
    id: String,
    title: String,
}

#[derive(Clone, PartialEq, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Item {
    tipo: String,
    chave: String,
    /// Id da proposta (só em `sugestao`).
    id: String,
    kind: String,
    value: String,
    rationale: String,
    tarefa: Option<Citado>,
    nome_valor: Option<String>,
    atual: Option<String>,
    antigo: Option<String>,
    proposta: Option<Value>,
    passos: Option<Vec<String>>,
    dias: i64,
    vezes: i64,
    planned_for: Option<String>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Fila {
    hoje: String,
    itens: Vec<Item>,
}

/// O campo da tarefa que a proposta muda.
fn campo(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "plannedFor" => "plannedFor",
        "deadline" => "deadline",
        "priority" => "priority",
        "parent" => "parentId",
        "dependsOn" => "dependsOnId",
        "linkGoal" => "goalId",
        _ => return None,
    })
}

fn e_data(kind: &str) -> bool {
    matches!(kind, "plannedFor" | "deadline")
}

fn prioridade(v: &str) -> Option<&'static str> {
    Some(match v {
        "alta" => "High",
        "media" => "Medium",
        "baixa" => "Low",
        _ => return None,
    })
}

/// O valor proposto no campo editável; vazio se veio num formato que o campo não aceita.
fn valor_inicial(kind: &str, value: &str) -> String {
    let serve = match kind {
        "plannedFor" | "deadline" => texto::dia_da_semana(value).is_some(),
        "priority" => prioridade(value).is_some(),
        _ => true,
    };
    if serve { value.to_string() } else { String::new() }
}

/// Dá para aceitar? Se não, só resta descartar, e a frase diz por quê.
fn impedimento(i: &Item) -> Option<&'static str> {
    match i.kind.as_str() {
        "order" => Some("Order changes can't be accepted yet. You can only discard it."),
        "newTask" | "newGoal" => {
            i.proposta.is_none().then_some("This proposal is broken and can't be read. You can only discard it.")
        }
        "breakdown" if i.passos.as_ref().is_none_or(Vec::is_empty) || i.tarefa.is_none() => {
            Some("The steps are broken. You can only discard it.")
        }
        "breakdown" => None,
        k if campo(k).is_none() => Some("This type of proposal is unknown. You can only discard it."),
        _ if i.tarefa.is_none() => Some("The task of this proposal no longer exists. You can only discard it."),
        "parent" | "dependsOn" | "linkGoal" if i.nome_valor.is_none() => {
            Some("The proposal points to something that no longer exists. You can only discard it.")
        }
        _ => None,
    }
}

fn origem(i: &Item) -> String {
    match i.tipo.as_str() {
        "esperando" => format!("Task waiting for a reply for {}", texto::contar(i.dias as usize, "day", "days")),
        "adiada" => format!("Task postponed {}", texto::contar(i.vezes as usize, "time", "times")),
        "semResumo" => "Task without a summary".into(),
        _ => "AI proposal".into(),
    }
}

fn no_meio(dia: String) -> String {
    if matches!(dia.as_str(), "Today" | "Tomorrow" | "Yesterday") { dia.to_lowercase() } else { dia }
}

fn pergunta(i: &Item, hoje: &str) -> String {
    let t = i.tarefa.as_ref().map_or("a task that no longer exists", |t| t.title.as_str());
    let alvo = i.nome_valor.as_deref().unwrap_or("something that no longer exists");
    match i.tipo.as_str() {
        "esperando" => return format!("Ask today for the reply on \"{t}\"?"),
        "adiada" => return format!("Is \"{t}\" still worth doing?"),
        "semResumo" => return format!("What is \"{t}\" about?"),
        _ => {}
    }
    let dia = || match valor_inicial(&i.kind, &i.value) {
        v if v.is_empty() => "another date".into(),
        v => no_meio(texto::dia_falado(&v, hoje)),
    };
    match i.kind.as_str() {
        "newTask" if i.proposta.is_some() => "Create this task?".into(),
        "newGoal" if i.proposta.is_some() => "Create this goal?".into(),
        "newTask" | "newGoal" => "Discard the broken proposal?".into(),
        "plannedFor" => format!("Move \"{t}\" to {}?", dia()),
        "deadline" => format!("Change the due date of \"{t}\" to {}?", dia()),
        "priority" => format!("Change the priority of \"{t}\" to {}?", prioridade(&i.value).unwrap_or("another one")),
        "parent" => format!("Put \"{t}\" inside \"{alvo}\"?"),
        "dependsOn" => format!("Start \"{t}\" only after \"{alvo}\"?"),
        "linkGoal" => format!("Link \"{t}\" to the goal \"{alvo}\"?"),
        "breakdown" => {
            let n = i.passos.as_ref().map_or(0, Vec::len);
            format!("Split \"{t}\" into {}?", texto::contar(n, "step", "steps"))
        }
        "order" => format!("Change the order of \"{t}\"?"),
        _ => format!("Change \"{t}\"?"),
    }
}

fn hoje_esta(i: &Item, hoje: &str) -> Option<String> {
    campo(&i.kind)?;
    i.tarefa.as_ref()?;
    let atual = i.atual.as_deref().filter(|v| !v.is_empty());
    let dito = match (i.kind.as_str(), atual) {
        ("plannedFor", None) => "no planned day".into(),
        ("deadline", None) => "no due date".into(),
        ("priority", None) => "no priority".into(),
        (_, None) => "nothing linked".into(),
        (k, Some(v)) if e_data(k) => no_meio(texto::dia_falado(v, hoje)),
        ("priority", Some(v)) => prioridade(v).unwrap_or(v).into(),
        (_, Some(v)) => format!("\"{v}\""),
    };
    Some(format!("Now: {dito}."))
}

fn porque(i: &Item) -> String {
    match i.tipo.as_str() {
        "esperando" => "It is waiting for a reply, with no new day set to check.".into(),
        "adiada" => "Its day was pushed forward several times in the last two months.".into(),
        "semResumo" => "One or two sentences on what this is about and where it stands. Claude will read it too.".into(),
        _ => i.rationale.clone(),
    }
}

fn contagem(n: usize) -> String {
    if n == 1 { "Last decision".into() } else { format!("{n} decisions, one at a time") }
}

/// Os campos de uma tarefa proposta que podem ser mudados antes de criar.
#[derive(Clone, PartialEq, Default, Debug)]
struct Nova {
    titulo: String,
    resumo: String,
    area: String,
    dia: String,
    prazo: String,
}

impl Nova {
    fn de(p: &Value) -> Nova {
        let t = |k: &str| p[k].as_str().unwrap_or_default().to_string();
        Nova { titulo: t("title"), resumo: t("description"), area: t("workspace"), dia: t("plannedFor"), prazo: t("deadline") }
    }

    fn falta(&self) -> Option<&'static str> {
        if self.titulo.trim().is_empty() {
            Some("Write the title before creating.")
        } else if self.resumo.trim().is_empty() {
            Some("Write the summary before creating: one or two sentences on what this is about.")
        } else {
            None
        }
    }

    /// O que gravar na tarefa depois de criada; `None` = veio como estava.
    fn mudancas(&self, antes: &Nova) -> Option<Value> {
        let data = |v: &str| if v.is_empty() { Value::Null } else { json!(v) };
        let pares = [
            ("title", &self.titulo, &antes.titulo, json!(self.titulo.trim())),
            ("description", &self.resumo, &antes.resumo, json!(self.resumo.trim())),
            ("workspace", &self.area, &antes.area, json!(self.area)),
            ("plannedFor", &self.dia, &antes.dia, data(&self.dia)),
            ("deadline", &self.prazo, &antes.prazo, data(&self.prazo)),
        ];
        let m: serde_json::Map<String, Value> =
            pares.into_iter().filter(|(_, a, b, _)| a != b).map(|(k, _, _, v)| (k.to_string(), v)).collect();
        (!m.is_empty()).then_some(Value::Object(m))
    }
}

#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    /// "Decidir depois": só na memória desta janela.
    pulos: RwSignal<Vec<String>>,
    /// "Continuar esperando": sai da fila desta janela.
    escondidas: RwSignal<Vec<String>>,
    titulo: NodeRef<H1>,
    /// Uma decisão trocou o cartão: o foco vai para a pergunta nova.
    quer_foco: StoredValue<bool>,
}

fn sugestao(id: &str, corpo: Value) -> Pedido {
    Pedido::patch(format!("/api/suggestions/{id}"), corpo)
}

impl Estado {
    fn gravar(self, pedidos: Vec<Pedido>, aviso: &'static str, volta: Vec<Pedido>) {
        self.c.agir_varios(pedidos, move |_| {
            self.quer_foco.set_value(true);
            self.c.avisar(aviso, volta);
        });
    }

    fn descartar(self, id: &str) {
        self.gravar(vec![sugestao(id, json!({ "reject": true }))], "Proposal discarded.", vec![]);
    }

    /// Decisão que não grava nada no servidor, com a mesma trava do clique duplo.
    fn local(self, f: impl FnOnce()) {
        if self.c.ocupado.get_untracked() {
            return;
        }
        self.c.ocupado.set(true);
        self.quer_foco.set_value(true);
        self.c.aviso.set(None);
        f();
        set_timeout(move || self.c.ocupado.set(false), Duration::from_millis(500));
    }

    fn manter(self, id: &str) {
        let pedido = Pedido::post("/api/decidir", json!({ "manter": id }));
        self.gravar(vec![pedido], "Kept. I'll only ask again if it is postponed 3 more times.", vec![]);
    }

    /// Aceita a tarefa proposta e, se o usuário mudou algo, grava as mudanças na tarefa criada.
    fn criar_tarefa(self, id: String, mudancas: Option<Value>) {
        let c = self.c;
        if c.ocupado.get_untracked() {
            return;
        }
        c.ocupado.set(true);
        spawn_local(async move {
            match sugestao(&id, json!({ "accept": true })).enviar().await {
                Err(e) => c.erro.set(Some(e)),
                Ok(r) => {
                    let falha = match (mudancas, r["resultado"]["id"].as_str()) {
                        (None, _) => None,
                        (Some(m), Some(tarefa)) => Pedido::tarefa(tarefa, m).enviar().await.err(),
                        (Some(_), None) => Some("The app did not return the created task.".to_string()),
                    };
                    self.quer_foco.set_value(true);
                    c.erro.set(falha.map(|e| format!("The task was created, but your changes were not saved. {e}")));
                    c.avisar("Task created.", vec![]);
                }
            }
            c.recarregar();
            set_timeout(move || c.ocupado.set(false), Duration::from_millis(500));
        });
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar::<Fila>(|| "/api/decidir".into()).valor;
    let e = Estado {
        c,
        pulos: RwSignal::new(Vec::new()),
        escondidas: RwSignal::new(Vec::new()),
        titulo: NodeRef::new(),
        quer_foco: StoredValue::new(false),
    };
    let lista = Memo::new(move |_| {
        dados.with(|d| {
            let Some(d) = d else { return Vec::new() };
            let visiveis: Vec<&Item> = d
                .itens
                .iter()
                .filter(|i| !e.escondidas.with(|x| x.contains(&i.chave)))
                .collect();
            let chaves: Vec<&str> = visiveis.iter().map(|i| i.chave.as_str()).collect();
            let ordem = e.pulos.with(|p| texto::ordenar(&chaves, p, None));
            ordem.into_iter().map(|n| visiveis[n].clone()).collect::<Vec<Item>>()
        })
    });
    let hoje = Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| d.hoje.clone()).unwrap_or_default()));
    let carregou = Memo::new(move |_| dados.with(Option::is_some));
    let quantas = Memo::new(move |_| lista.with(Vec::len));
    // Só muda quando a pergunta da frente muda: recarregar em silêncio não apaga o que foi digitado.
    let atual = Memo::new(move |_| lista.with(|l| l.first().cloned()));
    Effect::new(move |_| {
        atual.track();
        if e.quer_foco.get_value() {
            e.quer_foco.set_value(false);
            request_animation_frame(move || {
                if let Some(h) = e.titulo.get_untracked() {
                    let _ = h.focus();
                }
            });
        }
    });

    view! {
        <Show
            when=move || carregou.get()
            fallback=move || c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> })
        >
            <main class="dec">
                {move || match atual.get() {
                    Some(i) => view! {
                        <p class="dec-conta">{move || contagem(quantas.get())}</p>
                        {cartao(e, i, hoje.get(), quantas)}
                    }.into_any(),
                    None => view! {
                        <section class="dec-cartao dec-vazio">
                            <h1 tabindex="-1" node_ref=e.titulo>"Nothing to decide."</h1>
                            <p>"New proposals show up here, one at a time."</p>
                            <a class="dec-link" href="/agora">"Go to Now"</a>
                        </section>
                    }.into_any(),
                }}
            </main>
        </Show>
    }
}

fn cartao(e: Estado, i: Item, hoje: String, quantas: Memo<usize>) -> impl IntoView {
    let miolo = match i.tipo.as_str() {
        "esperando" => esperando(e, &i, hoje.clone()),
        "adiada" => adiada(e, &i),
        "semResumo" => sem_resumo(e, &i),
        _ => proposta(e, &i),
    };
    let chave = i.chave.clone();
    let depois = move |_| {
        if quantas.get_untracked() == 1 {
            e.c.avisar("This is the only decision in the queue.", vec![]);
        } else {
            e.local(|| e.pulos.update(|p| texto::pular(p, &chave)));
        }
    };
    view! {
        <section class="dec-cartao" aria-label="Current decision">
            <p class="dec-origem">{origem(&i)}</p>
            <h1 tabindex="-1" node_ref=e.titulo>{pergunta(&i, &hoje)}</h1>
            <p class="dec-porque">{porque(&i)}</p>
            {hoje_esta(&i, &hoje).map(|t| view! { <p class="dec-nota">{t}</p> })}
            {miolo}
            <div class="dec-botoes">
                <button type="button" class="dec-depois" on:click=depois>"Decide later"</button>
            </div>
        </section>
    }
}

fn botao(e: Estado, classe: &'static str, rotulo: &'static str, ao_clicar: impl Fn() + 'static) -> impl IntoView {
    view! {
        <button type="button" class=classe aria-busy=move || e.c.ocupado.get().to_string()
            on:click=move |_| ao_clicar()>{rotulo}</button>
    }
}

fn ver_tarefa(e: Estado, id: String) -> impl IntoView {
    botao(e, "", "See the task", move || e.c.abrir_ficha(id.clone()))
}

/// Campo de texto ligado a um sinal.
fn entrada<T: Send + Sync + 'static>(
    rotulo: &'static str,
    tipo: &'static str,
    s: RwSignal<T>,
    ver: fn(&T) -> &String,
    por: fn(&mut T, String),
) -> impl IntoView {
    view! {
        <label>{rotulo}<input type=tipo autocomplete="off" prop:value=move || s.with(|v| ver(v).clone())
            on:input=move |ev| s.update(|v| por(v, event_target_value(&ev)))/></label>
    }
}

fn aviso_falta(falta: RwSignal<Option<&'static str>>) -> impl IntoView {
    move || falta.get().map(|m| view! { <p class="falta dec-falta" role="alert">{m}</p> })
}

fn proposta(e: Estado, i: &Item) -> AnyView {
    let sid = StoredValue::new(i.id.clone());
    let descartar = move || botao(e, "", "Discard", move || e.descartar(&sid.get_value()));
    let ver = i.tarefa.as_ref().map(|t| ver_tarefa(e, t.id.clone()));
    if let Some(motivo) = impedimento(i) {
        return view! {
            <p class="falta dec-falta">{motivo}</p>
            <div class="dec-botoes">{descartar()}{ver}</div>
        }.into_any();
    }
    match i.kind.as_str() {
        "newTask" => tarefa_proposta(e, i, descartar().into_any()),
        "newGoal" => {
            let p = i.proposta.clone().unwrap_or_default();
            let titulo = p["title"].as_str().unwrap_or_default().to_string();
            let dentro = i.nome_valor.clone();
            let descricao = p["description"].as_str().map(String::from);
            view! {
                <p><strong>{titulo}</strong></p>
                {descricao.map(|d| view! { <p class="dec-porque">{d}</p> })}
                {dentro.map(|d| view! { <p class="dec-nota">"Goes inside the goal \"" {d} "\"."</p> })}
                <div class="dec-botoes">
                    {botao(e, "dec-principal", "Create goal", move || {
                        e.gravar(vec![sugestao(&sid.get_value(), json!({ "accept": true }))], "Goal created.", vec![])
                    })}
                    {descartar()}
                </div>
            }.into_any()
        }
        "breakdown" => {
            let passos = i.passos.clone().unwrap_or_default();
            view! {
                <ol class="dec-passos">{passos.into_iter().map(|p| view! { <li>{p}</li> }).collect_view()}</ol>
                <div class="dec-botoes">
                    {botao(e, "dec-principal", "Accept", move || {
                        e.gravar(vec![sugestao(&sid.get_value(), json!({ "accept": true }))], "Steps created.", vec![])
                    })}
                    {descartar()}
                    {ver}
                </div>
            }.into_any()
        }
        kind => {
            let tarefa = StoredValue::new(i.tarefa.as_ref().map(|t| t.id.clone()).unwrap_or_default());
            let nome_do_campo = campo(kind).unwrap_or_default();
            let proposto = StoredValue::new(i.value.clone());
            let antigo = StoredValue::new(i.antigo.clone());
            let valor = RwSignal::new(valor_inicial(kind, &i.value));
            let falta = RwSignal::new(None::<&'static str>);
            let editor = if e_data(kind) {
                Some(view! { <div class="dec-campos">{entrada("Change the date if you like", "date", valor, |v| v, |v, n| *v = n)}</div> }.into_any())
            } else if kind == "priority" {
                Some(view! {
                    <div class="dec-campos"><label>"Change the priority if you like"
                        <select prop:value=move || valor.get() on:change=move |ev| valor.set(event_target_value(&ev))>
                            <option value="">"Choose"</option>
                            <option value="alta">"High"</option>
                            <option value="media">"Medium"</option>
                            <option value="baixa">"Low"</option>
                        </select>
                    </label></div>
                }.into_any())
            } else {
                None
            };
            let aceitar = move || {
                let novo = valor.get_untracked();
                if novo.is_empty() {
                    falta.set(Some("Choose a value or use Discard."));
                    return;
                }
                let volta = vec![Pedido::tarefa(&tarefa.get_value(), json!({ nome_do_campo: antigo.get_value() }))];
                if novo == proposto.get_value() {
                    e.gravar(
                        vec![sugestao(&sid.get_value(), json!({ "accept": true }))],
                        "Accepted. If you undo, the task goes back to what it was and the proposal stays decided.",
                        volta,
                    );
                } else {
                    e.gravar(
                        vec![
                            Pedido::tarefa(&tarefa.get_value(), json!({ nome_do_campo: novo })),
                            sugestao(&sid.get_value(), json!({ "reject": true })),
                        ],
                        "Saved with your change. If you undo, the task goes back to what it was and the proposal does not come back.",
                        volta,
                    );
                }
            };
            view! {
                {editor}
                {aviso_falta(falta)}
                <div class="dec-botoes">
                    {botao(e, "dec-principal", "Accept", aceitar)}
                    {descartar()}
                    {ver}
                </div>
            }.into_any()
        }
    }
}

fn tarefa_proposta(e: Estado, i: &Item, descartar: AnyView) -> AnyView {
    let antes = StoredValue::new(Nova::de(i.proposta.as_ref().unwrap_or(&Value::Null)));
    let f = RwSignal::new(antes.get_value());
    let falta = RwSignal::new(None::<&'static str>);
    let id = i.id.clone();
    let criar = move || {
        let n = f.get_untracked();
        falta.set(n.falta());
        if falta.get_untracked().is_none() {
            e.criar_tarefa(id.clone(), n.mudancas(&antes.get_value()));
        }
    };
    view! {
        <p class="dec-nota">"This text came from outside (email or conversation): check it before creating."</p>
        <div class="dec-campos">
            {entrada("Title", "text", f, |n| &n.titulo, |n, v| n.titulo = v)}
            <label>"Summary"
                <textarea rows="4" prop:value=move || f.with(|n| n.resumo.clone())
                    on:input=move |ev| f.update(|n| n.resumo = event_target_value(&ev))></textarea>
            </label>
            <label>"Area"
                <select prop:value=move || f.with(|n| n.area.clone())
                    on:change=move |ev| f.update(|n| n.area = event_target_value(&ev))>{area::opcoes()}</select>
            </label>
            {entrada("Planned day", "date", f, |n| &n.dia, |n, v| n.dia = v)}
            {entrada("Due", "date", f, |n| &n.prazo, |n, v| n.prazo = v)}
        </div>
        {aviso_falta(falta)}
        <div class="dec-botoes">
            {botao(e, "dec-principal", "Create task", criar)}
            {descartar}
        </div>
    }.into_any()
}

fn id_da_tarefa(i: &Item) -> String {
    i.tarefa.as_ref().map(|t| t.id.clone()).unwrap_or_default()
}

fn esperando(e: Estado, i: &Item, hoje: String) -> AnyView {
    let id = id_da_tarefa(i);
    let (cobrar, antigo, chave) = (id.clone(), i.planned_for.clone(), i.chave.clone());
    view! {
        <div class="dec-botoes">
            {botao(e, "dec-principal", "Ask today", move || {
                e.gravar(
                    vec![Pedido::tarefa(&cobrar, json!({ "status": "todo", "plannedFor": hoje }))],
                    "Added to today's list.",
                    vec![Pedido::tarefa(&cobrar, json!({ "status": "waiting", "plannedFor": antigo }))],
                )
            })}
            {botao(e, "", "Keep waiting", move || {
                let chave = chave.clone();
                e.local(move || e.escondidas.update(|v| v.push(chave)))
            })}
            {ver_tarefa(e, id)}
        </div>
    }.into_any()
}

fn adiada(e: Estado, i: &Item) -> AnyView {
    let id = id_da_tarefa(i);
    let (tirar, manter, antigo) = (id.clone(), id.clone(), i.planned_for.clone());
    view! {
        <div class="dec-botoes">
            {botao(e, "dec-principal", "Take it off the calendar", move || {
                e.gravar(
                    vec![Pedido::tarefa(&tirar, json!({ "plannedFor": null }))],
                    "Off the calendar.",
                    vec![Pedido::tarefa(&tirar, json!({ "plannedFor": antigo }))],
                )
            })}
            {botao(e, "", "Split into steps", move || e.c.abrir_ficha(id.clone()))}
            {botao(e, "", "Keep", move || e.manter(&manter))}
        </div>
    }.into_any()
}

fn sem_resumo(e: Estado, i: &Item) -> AnyView {
    let id = id_da_tarefa(i);
    let texto = RwSignal::new(String::new());
    let falta = RwSignal::new(None::<&'static str>);
    let gravar = id.clone();
    view! {
        <div class="dec-campos">
            <label>"Summary"
                <textarea rows="4" prop:value=texto on:input=move |ev| texto.set(event_target_value(&ev))></textarea>
            </label>
        </div>
        {aviso_falta(falta)}
        <div class="dec-botoes">
            {botao(e, "dec-principal", "Save summary", move || {
                let novo = texto.with_untracked(|t| t.trim().to_string());
                if novo.is_empty() {
                    falta.set(Some("Write the summary before saving."));
                    return;
                }
                e.gravar(
                    vec![Pedido::tarefa(&gravar, json!({ "description": novo }))],
                    "Summary saved.",
                    vec![Pedido::tarefa(&gravar, json!({ "description": null }))],
                )
            })}
            {ver_tarefa(e, id)}
        </div>
    }.into_any()
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-28";

    fn item(kind: &str, value: &str) -> Item {
        Item {
            tipo: "sugestao".into(),
            kind: kind.into(),
            value: value.into(),
            tarefa: Some(Citado { id: "t1".into(), title: "X".into() }),
            ..Default::default()
        }
    }

    #[test]
    fn perguntas_em_portugues() {
        assert_eq!(pergunta(&item("deadline", "2026-12-30"), HOJE), "Change the due date of \"X\" to Wednesday, Dec 30?");
        assert_eq!(pergunta(&item("priority", "media"), HOJE), "Change the priority of \"X\" to Medium?");
        let dentro = Item { nome_valor: Some("Y".into()), ..item("parent", "id") };
        assert_eq!(pergunta(&dentro, HOJE), "Put \"X\" inside \"Y\"?");
        let espera = Item { tipo: "esperando".into(), dias: 9, ..item("", "") };
        assert_eq!(origem(&espera), "Task waiting for a reply for 9 days");
        assert_eq!(origem(&Item { tipo: "adiada".into(), vezes: 3, ..item("", "") }), "Task postponed 3 times");
    }

    #[test]
    fn valor_de_hoje() {
        assert_eq!(hoje_esta(&item("deadline", "x"), HOJE).unwrap(), "Now: no due date.");
        let com = Item { atual: Some("2026-12-29".into()), ..item("plannedFor", "x") };
        assert_eq!(hoje_esta(&com, HOJE).unwrap(), "Now: tomorrow.");
        assert_eq!(hoje_esta(&item("breakdown", "[]"), HOJE), None);
    }

    #[test]
    fn so_descartar_quando_nao_da_para_aceitar() {
        assert!(impedimento(&item("order", "1")).is_some());
        assert!(impedimento(&item("newTask", "lixo")).is_some());
        assert!(impedimento(&item("dependsOn", "sumiu")).is_some());
        assert!(impedimento(&item("breakdown", "lixo")).is_some());
        assert_eq!(impedimento(&item("deadline", "2026-12-30")), None);
        assert_eq!(valor_inicial("deadline", "amanhã"), "");
        assert_eq!(valor_inicial("priority", "urgente"), "");
        assert_eq!(valor_inicial("priority", "alta"), "alta");
    }

    #[test]
    fn contagem_da_fila() {
        assert_eq!([contagem(1), contagem(3)], ["Last decision", "3 decisions, one at a time"]);
    }

    #[test]
    fn tarefa_proposta_grava_so_o_que_mudou() {
        let antes = Nova::de(&json!({"title": "t", "workspace": "pessoal", "deadline": "2026-12-30"}));
        assert!(antes.falta().unwrap().contains("summary"));
        assert_eq!(antes.mudancas(&antes), None);
        let depois = Nova { resumo: " r ".into(), prazo: String::new(), ..antes.clone() };
        assert_eq!(depois.falta(), None);
        assert_eq!(depois.mudancas(&antes), Some(json!({"description": "r", "deadline": null})));
    }
}
