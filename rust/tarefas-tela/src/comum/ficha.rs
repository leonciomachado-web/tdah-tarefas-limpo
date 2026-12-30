//! A ficha da tarefa, igual em todas as telas. Abre com `Central::abrir_ficha(id)`.
//!
//! Cada campo grava ao sair dele, com Desfazer. O formulário é montado uma vez por tarefa e os
//! valores entram por sinal: gravar não tira o foco.

pub mod repete;

use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{Value, json};

use super::ajuda;
use super::area;
use super::central::Central;
use super::escolher::EscolherTarefa;
use super::foco::{DoHandoff, Foco, quem};
use self::repete::{Regra, Repete};
use super::icone::{ICONE_CLAUDE, ICONE_PASTA, icone};
use super::moldura::Avisos;
use super::pedidos::{self, Pedido};
use super::texto;
use super::tipos::{Citada, Tarefa, estado};

#[derive(Clone, PartialEq, Deserialize)]
struct Dados {
    hoje: String,
    tarefa: Tarefa,
    pasta: String,
    bloqueada: bool,
    mae: Option<Citada>,
    depende: Option<Citada>,
    filhas: Vec<Citada>,
    libera: Vec<Citada>,
    meta: Option<String>,
    foco: Foco,
    handoff: Option<DoHandoff>,
    #[serde(rename = "doClaude")]
    do_claude: Vec<Registro>,
    regra: Regra,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Registro {
    data: String,
    resumo: String,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Evento {
    campo: String,
    valor_antigo: Option<String>,
    valor_novo: Option<String>,
    origem: String,
    created_at: String,
}

#[derive(Deserialize)]
struct Eventos {
    eventos: Vec<Evento>,
}

#[component]
pub fn Ficha() -> impl IntoView {
    let c = Central::usar();
    let janela = NodeRef::<html::Dialog>::new();
    let dados = RwSignal::new(None::<Dados>);
    let ultimo = StoredValue::new(0u32);
    Effect::new(move |_| {
        c.versao.track();
        let Some(id) = c.ficha.get() else {
            dados.set(None);
            if let Some(j) = janela.get_untracked() {
                j.close();
            }
            return;
        };
        ultimo.update_value(|n| *n += 1);
        let n = ultimo.get_value();
        spawn_local(async move {
            let r = pedidos::ler::<Dados>(&format!("/api/ficha/{id}")).await;
            if ultimo.get_value() != n {
                return;
            }
            match r {
                Ok(d) => {
                    if dados.with_untracked(|a| a.as_ref() != Some(&d)) {
                        dados.set(Some(d));
                    }
                    if let Some(j) = janela.get_untracked().filter(|j| !j.open()) {
                        let _ = j.show_modal();
                    }
                }
                Err(e) => {
                    c.erro.set(Some(e));
                    c.ficha.set(None);
                }
            }
        });
    });
    let id = Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| d.tarefa.id.clone())));
    view! {
        <dialog class="janela" node_ref=janela aria-label="Task details" on:close=move |_| c.ficha.set(None)>
            {move || id.get().map(|id| conteudo(c, id, dados))}
        </dialog>
    }
}

fn vazio_nulo(v: &str) -> Value {
    let v = v.trim();
    if v.is_empty() { Value::Null } else { json!(v) }
}

fn conteudo(c: Central, id: String, dados: RwSignal<Option<Dados>>) -> impl IntoView {
    // O valor atual de um campo; vazio enquanto a ficha fecha.
    let id = StoredValue::new(id);
    let ver = move |f: fn(&Dados) -> String| Signal::derive(move || dados.with(|d| d.as_ref().map(f).unwrap_or_default()));
    let tarefa = move |f: fn(&Tarefa) -> Option<String>| {
        Signal::derive(move || dados.with(|d| d.as_ref().and_then(|d| f(&d.tarefa)).unwrap_or_default()))
    };
    let gravar = move |campo: &'static str, rotulo: &'static str, novo: Value, antigo: Value| {
        if novo == antigo {
            return;
        }
        let id = id.get_value();
        c.agir(Pedido::tarefa(&id, json!({ campo: novo })), move |_| {
            c.avisar(format!("Saved: {rotulo}."), vec![Pedido::tarefa(&id, json!({ campo: antigo }))]);
        });
    };
    let campo_texto = move |campo: &'static str, rotulo: &'static str, tipo: &'static str, valor: Signal<String>| view! {
        <label>{rotulo}
            <input type=tipo autocomplete="off" prop:value=valor
                on:change=move |ev| gravar(campo, rotulo, vazio_nulo(&event_target_value(&ev)), vazio_nulo(&valor.get_untracked()))/>
        </label>
    };
    let gravar_foco = move |corpo: Value| {
        let id = id.get_value();
        c.agir(Pedido::foco(&id, corpo), move |r| c.avisar("Saved.", vec![Pedido::foco(&id, r["antes"].clone())]));
    };
    let foco = move |f: fn(&Foco) -> Option<String>| {
        Signal::derive(move || dados.with(|d| d.as_ref().and_then(|d| f(&d.foco)).unwrap_or_default()))
    };
    let proximo = foco(|f| f.proximo_passo.clone());
    let parei = foco(|f| f.onde_parei.clone());
    let quem_faz = foco(|f| f.quem_faz.clone());
    let tipo_prazo = foco(|f| f.prazo_tipo.clone());
    let escrito = move |campo: &'static str, ev: &leptos::ev::Event, antes: String| {
        let novo = event_target_value(ev).trim().to_string();
        if novo != antes {
            gravar_foco(json!({ campo: vazio_nulo(&novo) }));
        }
    };
    let regra = Signal::derive(move || dados.with(|d| d.as_ref().map(|d| d.regra.clone()).unwrap_or_default()));
    let repete = Memo::new(move |_| regra.with(Regra::repete));
    let mudar_regra = Callback::new(move |nova: Regra| {
        let Some((antiga, planejada, hoje)) =
            dados.with_untracked(|d| d.as_ref().map(|d| (d.regra.clone(), d.tarefa.planned_for.clone(), d.hoje.clone())))
        else {
            return;
        };
        let id = id.get_value();
        let (vai, volta) = corpos_da_regra(&antiga, &nova, planejada, &hoje);
        let frase = match (antiga.repete(), nova.repete()) {
            (true, false) => "No longer repeats. It stayed for today.".into(),
            _ => format!("Saved. {}", nova.frase()),
        };
        c.agir(Pedido::tarefa(&id, vai), move |_| c.avisar(frase, vec![Pedido::tarefa(&id, volta)]));
    });
    // Aberto se já houver algo lá dentro; calculado uma vez, para não abrir nem fechar sozinho.
    let ha_opcoes = dados.with_untracked(|d| {
        d.as_ref().is_some_and(|d| {
            d.tarefa.priority.is_some() || d.mae.is_some() || d.depende.is_some() || d.tarefa.deadline_time.is_some()
        })
    });
    let tem_prazo = Memo::new(move |_| dados.with(|d| d.as_ref().is_some_and(|d| d.tarefa.deadline.as_deref().is_some_and(|p| !p.is_empty()))));
    let titulo = tarefa(|t| Some(t.title.clone()));
    let resumo = tarefa(|t| t.description.clone());
    let area_atual = tarefa(|t| Some(t.workspace.clone()));
    let estado_atual = tarefa(|t| Some(t.status.clone()));
    let prioridade = tarefa(|t| t.priority.clone());
    let minutos = tarefa(|t| t.estimate_min.map(|m| m.to_string()));
    let com = move |f: fn(Central, &Dados)| move |_| dados.with_untracked(|d| if let Some(d) = d { f(c, d) });
    let com2 = com;
    let ligar = move |campo: &'static str, rotulo: &'static str, antiga: fn(&Dados) -> Option<Citada>| {
        Callback::new(move |t: Option<Citada>| {
            let antes = dados.with_untracked(|d| d.as_ref().and_then(antiga));
            gravar(campo, rotulo, json!(t.map(|t| t.id)), json!(antes.map(|t| t.id)));
        })
    };
    let eventos = RwSignal::new(None::<Vec<Evento>>);
    let ver_historico = move |_| {
        spawn_local(async move {
            match pedidos::ler::<Eventos>(&format!("/api/tasks/{}/eventos", id.get_value())).await {
                Ok(e) => eventos.set(Some(e.eventos)),
                Err(e) => c.erro.set(Some(e)),
            }
        });
    };
    view! {
        <div class="ficha">
            <div class="cabeca">
                <h2>"Task details"</h2>
                <button type="button" class="fechar" on:click=move |_| c.ficha.set(None)>"Close"</button>
            </div>
            <Avisos/>
            <label>"Title"
                <textarea rows="2" prop:value=titulo on:change=move |ev| {
                    let novo = event_target_value(&ev).trim().to_string();
                    if novo.is_empty() {
                        event_target::<web_sys::HtmlTextAreaElement>(&ev).set_value(&titulo.get_untracked());
                    } else {
                        gravar("title", "title", json!(novo), json!(titulo.get_untracked()));
                    }
                }></textarea>
            </label>
            <section class="ficha-comecar" aria-label="To get started">
                <h3>"To get started"</h3>
                <label>"Next step"
                    <input type="text" autocomplete="off" maxlength="280" prop:value=proximo
                        on:change=move |ev| escrito("proximoPasso", &ev, proximo.get_untracked())/>
                </label>
                {move || dados.with(|d| d.as_ref().and_then(|d| d.handoff.clone())).and_then(do_handoff)}
                <label>"Stopped at"
                    <textarea rows="2" maxlength="1000" prop:value=parei
                        on:change=move |ev| escrito("ondeParei", &ev, parei.get_untracked())></textarea>
                </label>
                {move || dados.with(|d| d.as_ref().and_then(|d| d.foco.onde_parei_em.clone()))
                    .map(|q| view! { <p class="miudo">"Noted on " {texto::quando(&q)} "."</p> })}
            </section>
            <label>
                <span>"Summary" {move || resumo.with(|r| r.trim().is_empty()).then(|| view! { <strong class="falta">" The summary is missing: what this is about and where it stands."</strong> })}</span>
                <textarea rows="5" prop:value=resumo
                    on:change=move |ev| gravar("description", "resumo", vazio_nulo(&event_target_value(&ev)), vazio_nulo(&resumo.get_untracked()))></textarea>
            </label>
            <div class="acoes">
                {move || dados.with(|d| d.as_ref().map(|d| d.tarefa.status == "done")).unwrap_or(false).then(|| view! {
                    <button type="button" class="forte" on:click=com(|c, d| {
                        let id = d.tarefa.id.clone();
                        c.agir(Pedido::tarefa(&id, json!({ "status": "todo" })), move |_| {
                            c.avisar("Task reopened.", vec![Pedido::tarefa(&id, json!({ "complete": true }))]);
                        });
                    })>"Reopen"</button>
                })}
                {move || dados.with(|d| d.as_ref().is_some_and(|d| d.tarefa.status != "done")).then(|| view! {
                    <button type="button" class="forte" on:click=com2(|c, d| {
                        let (vai, volta) = d.tarefa.concluir(&d.hoje);
                        let nome = d.tarefa.title.clone();
                        c.agir(vai, move |_| {
                            c.avisar(format!("Completed: {nome}."), vec![volta]);
                            c.ficha.set(None);
                        });
                    })>"Done"</button>
                })}
                {move || dados.with(|d| d.as_ref().is_some_and(|d| d.tarefa.status != "done" && d.tarefa.pode_adiar(&d.hoje))).then(|| view! {
                    <button type="button" on:click=com2(|c, d| {
                        let (vai, volta) = d.tarefa.adiar();
                        c.agir(vai, move |_| c.avisar("Moved to tomorrow.", vec![volta]));
                    })>"Leave for tomorrow"</button>
                })}
                <button type="button" on:click=com2(|c, d| c.agir(Pedido::abrir_claude(&d.tarefa.id), |_| ()))>
                    {icone(ICONE_CLAUDE)} "Continue in Claude"
                </button>
                {move || dados.with(|d| d.as_ref().is_some_and(|d| d.pasta == "ok")).then(|| view! {
                    <button type="button" on:click=com2(|c, d| c.agir(Pedido::abrir_pasta(&d.tarefa.id), |_| ()))>
                        {icone(ICONE_PASTA)} "Open the folder"
                    </button>
                })}
            </div>
            {ajuda::botoes(vec![ajuda::FEITO, ajuda::AMANHA, ajuda::CONTINUAR, ajuda::PASTA])}
            {move || dados.with(|d| d.as_ref().is_some_and(|d| d.bloqueada)).then(|| view! {
                <p class="falta">"On hold: waiting for another task to be completed."</p>
            })}
            {move || dados.with(|d| d.as_ref().is_some_and(|d| d.tarefa.repete())).then(|| view! {
                <p>"This task repeats. \"Done\" only marks today."</p>
            })}
            <div class="ficha-grupo" role="group" aria-label="Who does it">
                <span class="ficha-rotulo">"Who does it"</span>
                <div class="acoes">
                    {["eu", "claude", "terceiro"].map(|q| view! {
                        <button type="button" aria-pressed=move || (quem_faz.get() == q).to_string()
                            on:click=move |_| gravar_foco(json!({ "quemFaz": (quem_faz.get_untracked() != q).then_some(q) }))>{quem(q)}</button>
                    }).collect_view()}
                </div>
                <p class="miudo">"This separates the lists. Claude does its part when you ask it to \"do today's tasks\". To do it now, use \"Continue in Claude\"."</p>
            </div>
            <div class="ficha-grupo" role="group" aria-label="Type of date">
                <span class="ficha-rotulo">"Type of date"</span>
                <div class="acoes">
                    {[("real", "Set by others", "someone expects it by then"), ("meta", "My own date", "I can change it")].map(|(v, nome, explica)| view! {
                        <button type="button" class="ficha-duas" aria-pressed=move || (tipo_prazo.get() == v).to_string()
                            on:click=move |_| gravar_foco(json!({ "prazoTipo": (tipo_prazo.get_untracked() != v).then_some(v) }))>
                            <strong>{nome}</strong><span>{explica}</span>
                        </button>
                    }).collect_view()}
                </div>
                <Show when=move || tem_prazo.get()>
                    <label class="marcar">
                        <input type="checkbox" prop:checked=move || dados.with(|d| d.as_ref().is_some_and(|d| d.foco.fatal))
                            on:change=move |ev| gravar_foco(json!({ "fatal": event_target_checked(&ev) }))/>
                        " Hard deadline"
                    </label>
                    <p class="miudo">"Your phone warns you more often as the deadline gets closer."</p>
                </Show>
            </div>
            <div class="campos">
                // Quem se repete não aceita dia planejado.
                <Show when=move || !repete.get()>
                    {campo_texto("plannedFor", "Planned day", "date", tarefa(|t| t.planned_for.clone()))}
                </Show>
                {campo_texto("plannedTime", "Time", "time", tarefa(|t| t.planned_time.clone()))}
                {campo_texto("deadline", "Due", "date", tarefa(|t| t.deadline.clone()))}
                <label>"Duration in minutes"
                    <input type="number" min="1" max="99999" prop:value=minutos on:change=move |ev| {
                        let n = |s: &str| s.trim().parse::<i64>().ok().filter(|n| *n > 0);
                        gravar("estimateMin", "duration", json!(n(&event_target_value(&ev))), json!(n(&minutos.get_untracked())));
                    }/>
                </label>
                <label>"Area"
                    <select prop:value=area_atual on:change=move |ev| gravar("workspace", "area", json!(event_target_value(&ev)), json!(area_atual.get_untracked()))>
                        {area::opcoes()}
                    </select>
                </label>
                <label>"Status"
                    <select prop:value=estado_atual on:change=move |ev| {
                        let novo = event_target_value(&ev);
                        // Encerrar pelo estado apagaria a repetição: quem se repete usa "Feito".
                        gravar("status", "estado", json!(novo), json!(estado_atual.get_untracked()));
                    }>
                        {["todo", "doing", "waiting"].map(|s| view! { <option value=s>{estado(s)}</option> }).collect_view()}
                        {move || (estado_atual.get() == "done").then(|| view! { <option value="done">{estado("done")}</option> })}
                    </select>
                </label>
            </div>
            <Repete regra=regra hoje=ver(|d| d.hoje.clone()) mudar=mudar_regra/>
            <label>
                <span>"Folder" {move || dados.with(|d| d.as_ref().is_some_and(|d| d.pasta == "sumiu")).then(|| view! { <strong class="falta">" This folder no longer exists."</strong> })}</span>
                {
                    let pasta = tarefa(|t| t.source_path.clone());
                    view! { <input type="text" autocomplete="off" spellcheck="false" placeholder="C:\\folder\\of\\the\\subject" prop:value=pasta
                        on:change=move |ev| gravar("sourcePath", "folder", vazio_nulo(&texto::caminho_colado(&event_target_value(&ev))), vazio_nulo(&pasta.get_untracked()))/> }
                }
            </label>
            <details open=ha_opcoes>
                <summary>"More options"</summary>
                <div class="campos">
                    <label>"Priority"
                        <select prop:value=prioridade on:change=move |ev| gravar("priority", "prioridade", vazio_nulo(&event_target_value(&ev)), vazio_nulo(&prioridade.get_untracked()))>
                            <option value="">"No priority"</option>
                            <option value="alta">"High"</option>
                            <option value="media">"Medium"</option>
                            <option value="baixa">"Low"</option>
                        </select>
                    </label>
                    {campo_texto("deadlineTime", "Due time", "time", tarefa(|t| t.deadline_time.clone()))}
                </div>
                <EscolherTarefa rotulo="Part of" menos=id.get_value()
                    escolhida=Signal::derive(move || dados.with(|d| d.as_ref().and_then(|d| d.mae.clone())))
                    ao_escolher=ligar("parentId", "parent task", |d| d.mae.clone())/>
                <EscolherTarefa rotulo="Only starts after" menos=id.get_value()
                    escolhida=Signal::derive(move || dados.with(|d| d.as_ref().and_then(|d| d.depende.clone())))
                    ao_escolher=ligar("dependsOnId", "dependency", |d| d.depende.clone())/>
            </details>
            {move || dados.with(|d| d.as_ref().and_then(|d| d.meta.clone())).map(|m| view! { <p>"Goal: " <strong>{m}</strong></p> })}
            {move || dados.with(|d| d.as_ref().map(|d| (ligadas(c, "Steps", &d.filhas), ligadas(c, "Waiting for this one", &d.libera))))}
            {move || dados.with(|d| d.as_ref().map(|d| do_claude(&d.do_claude)))}
            <details on:toggle=ver_historico>
                <summary>"History"</summary>
                <ul class="eventos">
                    {move || eventos.get().map(|v| if v.is_empty() {
                        view! { <li>"Nothing recorded."</li> }.into_any()
                    } else {
                        v.into_iter().map(evento).collect_view().into_any()
                    })}
                </ul>
            </details>
            <p class="miudo">{ver(|d| if d.tarefa.created_at.is_empty() { String::new() } else { format!("Created on {}.", texto::quando(&d.tarefa.created_at)) })}</p>
        </div>
    }
}

/// Ida e volta de uma mudança de repetição, no mesmo `PATCH`: quem passa a se repetir perde o dia
/// planejado; quem deixa de se repetir fica para hoje.
fn corpos_da_regra(antiga: &Regra, nova: &Regra, planejada: Option<String>, hoje: &str) -> (Value, Value) {
    let (mut vai, mut volta) = (nova.campos(), antiga.campos());
    if nova.repete() {
        vai["plannedFor"] = Value::Null;
    } else {
        vai["plannedFor"] = json!(hoje);
    }
    if antiga.repete() != nova.repete() {
        volta["plannedFor"] = json!(planejada);
    }
    (vai, volta)
}

fn do_handoff(h: DoHandoff) -> Option<impl IntoView> {
    let quando = h.data.map_or(String::new(), |d| format!(", {}", texto::dia(&d)));
    h.passo.map(|passo| view! {
        <p class="ficha-handoff">
            <strong>"From the handoff" {quando} ": "</strong>{passo}
            {h.selo.map(|s| view! { <span class="miudo">" " {s}</span> })}
        </p>
    })
}

fn do_claude(v: &[Registro]) -> impl IntoView + use<> {
    let itens = v.iter().map(|r| view! {
        <li><span class="miudo">{texto::quando(&r.data)}</span><p>{r.resumo.clone()}</p></li>
    }).collect_view();
    (!v.is_empty()).then(|| view! { <section><h3>"What Claude did"</h3><ul class="ficha-claude">{itens}</ul></section> })
}

fn ligadas(c: Central, rotulo: &'static str, v: &[Citada]) -> impl IntoView + use<> {
    let itens = v.iter().cloned().map(|t| view! {
        <li><button type="button" on:click=move |_| c.abrir_ficha(t.id.clone())>
            <strong>{t.title.clone()}</strong> " " <span>{estado(&t.status)}</span>
        </button></li>
    }).collect_view();
    (!v.is_empty()).then(|| view! { <section><h3>{rotulo}</h3><ul class="linhas">{itens}</ul></section> })
}

fn nome_do_campo(campo: &str) -> String {
    match campo {
        "criada" => "Created",
        "title" => "Title",
        "description" => "Summary",
        "workspace" => "Area",
        "status" => "Status",
        "plannedFor" => "Planned day",
        "plannedTime" => "Time",
        "deadline" => "Due",
        "deadlineTime" => "Due time",
        "estimateMin" => "Duration",
        "sourcePath" => "Folder",
        "priority" => "Priority",
        "parentId" => "Parent task",
        "dependsOnId" => "Dependency",
        "goalId" => "Goal",
        "order" => "Order",
        "manter" => "Kept, even though postponed",
        "marco:comecou" => "Started",
        "marco:entregou" => "Delivered",
        outro => outro,
    }
    .into()
}

fn valor_do_evento(campo: &str, v: Option<String>) -> String {
    let Some(v) = v.filter(|v| !v.is_empty()) else { return "vazio".into() };
    match campo {
        "status" => estado(&v).into(),
        "workspace" => area::nome(&v),
        "plannedFor" | "deadline" => texto::dia(&v),
        c if c.starts_with("marco:") => texto::quando(&v),
        "parentId" | "dependsOnId" | "goalId" => "another task or goal".into(),
        _ if v.chars().count() > 80 => format!("{}...", v.chars().take(80).collect::<String>()),
        _ => v,
    }
}

fn evento(e: Evento) -> impl IntoView {
    let quem = match e.origem.as_str() {
        "ui" => "on screen",
        "sugestao" => "by an accepted suggestion",
        _ => "by Claude or a routine",
    };
    let mudou = if matches!(e.campo.as_str(), "criada" | "manter") || e.campo.starts_with("marco:") {
        String::new()
    } else {
        format!(": from {} to {}", valor_do_evento(&e.campo, e.valor_antigo), valor_do_evento(&e.campo, e.valor_novo))
    };
    view! { <li><strong>{nome_do_campo(&e.campo)}</strong>{mudou} <span>{format!(". {}, {quem}", texto::quando(&e.created_at))}</span></li> }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn repetir_no_mesmo_pedido() {
        const HOJE: &str = "2026-12-28";
        let (nao, sim) = (Regra::default(), Regra::default().com_tipo("daily", HOJE));
        let (vai, volta) = corpos_da_regra(&nao, &sim, Some("2026-12-30".into()), HOJE);
        assert_eq!((&vai["frequency"], &vai["startDate"], &vai["plannedFor"]), (&json!("daily"), &json!(HOJE), &Value::Null));
        assert_eq!((&volta["frequency"], &volta["plannedFor"]), (&Value::Null, &json!("2026-12-30")));
        let (vai, volta) = corpos_da_regra(&sim, &nao, None, HOJE);
        assert_eq!((&vai["frequency"], &vai["plannedFor"]), (&Value::Null, &json!(HOJE)));
        assert_eq!((&volta["frequency"], &volta["plannedFor"]), (&json!("daily"), &Value::Null));
        let (_, volta) = corpos_da_regra(&sim, &sim.com_cada(2), None, HOJE);
        assert!(volta.get("plannedFor").is_none());
    }
}
