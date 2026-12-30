//! Objetivos (`/roadmap`) e as etapas de um caso (`/objetivos/{raiz}`).

use leptos::ev;
use leptos::html::Input;

use crate::comum::prelude::*;
use crate::comum::tipos::estado;

const ABAS: [(&str, &str, &str); 4] = [
    ("ativo", "Active", "No active goal."),
    ("pausado", "Paused", "No paused goal."),
    ("concluido", "Completed", "No completed goal."),
    ("arquivado", "Archived", "No archived goal."),
];
const NAO_ACHADO: &str = "objetivo não encontrado";

#[derive(Clone, PartialEq, Deserialize)]
struct Metas {
    goals: Vec<Meta>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Caso {
    raiz: Tarefa,
    etapas: Vec<Tarefa>,
}

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct DaMeta {
    id: String,
    title: String,
    status: String,
    workspace: String,
    criada_por_rotina: bool,
}

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    id: String,
    title: String,
    description: Option<String>,
    status: String,
    sub_goals: Vec<Meta>,
    total_tasks: i64,
    tasks_concluidas: i64,
    tasks: Vec<DaMeta>,
}

/// Uma meta da aba e o nome de quem a contém.
#[derive(Clone, PartialEq, Debug)]
struct Achada {
    meta: Meta,
    dentro_de: Option<String>,
}

/// As metas com este status em qualquer nível. A que já está dentro de outra da mesma aba
/// aparece só lá dentro.
fn da_aba(metas: &[Meta], status: &str) -> Vec<Achada> {
    fn descer(metas: &[Meta], status: &str, pai: Option<&str>, dentro: bool, achadas: &mut Vec<Achada>) {
        for m in metas {
            let serve = m.status == status;
            if serve && !dentro {
                achadas.push(Achada { meta: m.clone(), dentro_de: pai.map(String::from) });
            }
            descer(&m.sub_goals, status, Some(&m.title), dentro || serve, achadas);
        }
    }
    let mut achadas = Vec::new();
    descer(metas, status, None, false, &mut achadas);
    achadas
}

/// Todas, na ordem da árvore: id e nome.
fn nomes(metas: &[Meta]) -> Vec<(String, String)> {
    metas.iter().flat_map(|m| std::iter::once((m.id.clone(), m.title.clone())).chain(nomes(&m.sub_goals))).collect()
}

/// `4 de 10 tarefas`.
fn progresso(feitas: i64, total: i64) -> String {
    match total {
        0 => "No tasks yet".into(),
        1 => format!("{feitas} of 1 task"),
        _ => format!("{feitas} of {total} tasks"),
    }
}

/// Largura da barra, de 0 a 100.
fn parte(feitas: i64, total: i64) -> i64 {
    if total <= 0 { 0 } else { (feitas * 100 / total).clamp(0, 100) }
}

/// Os botões de mudança de estado: rótulo, status novo e a frase do aviso.
fn mudancas(status: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    const PAUSAR: (&str, &str, &str) = ("Pause", "pausado", "Goal paused");
    const RETOMAR: (&str, &str, &str) = ("Resume", "ativo", "Goal resumed");
    const CONCLUIR: (&str, &str, &str) = ("Complete", "concluido", "Goal completed");
    const ARQUIVAR: (&str, &str, &str) = ("Archive", "arquivado", "Goal archived");
    const REABRIR: (&str, &str, &str) = ("Reopen", "ativo", "Goal reopened");
    match status {
        "ativo" => &[PAUSAR, CONCLUIR, ARQUIVAR],
        "pausado" => &[RETOMAR, CONCLUIR, ARQUIVAR],
        "concluido" => &[REABRIR, ARQUIVAR],
        "arquivado" => &[REABRIR],
        _ => &[],
    }
}

/// `3 de 5 concluídas`.
fn concluidas(etapas: &[Tarefa]) -> String {
    let feitas = etapas.iter().filter(|t| t.status == "done").count();
    format!("{feitas} of {} completed", etapas.len())
}

/// A frase da dependência, com o nome.
fn depois_de(etapa: &Tarefa, etapas: &[Tarefa]) -> Option<String> {
    let id = etapa.depends_on_id.as_deref()?;
    let nome = etapas.iter().find(|t| t.id == id).map_or_else(
        || "a task outside this case".to_string(),
        |t| format!("{}{}", t.title, if t.status == "done" { " (already done)" } else { "" }),
    );
    Some(format!("Only starts after: {nome}"))
}

fn nome_status(status: &str) -> &'static str {
    match status {
        "ativo" => "Active",
        "pausado" => "Paused",
        "concluido" => "Completed",
        "arquivado" => "Archived",
        _ => "No status",
    }
}

fn barra(feitas: i64, total: i64) -> impl IntoView {
    view! { <div class="obj-barra" aria-hidden="true"><div style=format!("width:{}%", parte(feitas, total))></div></div> }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar::<Metas>(|| "/api/goals".into());
    let aba = RwSignal::new("ativo");
    // Quais "Objetivos internos" estão abertos: gravar não pode fechá-los.
    let abertos = RwSignal::new(Vec::<String>::new());
    let novo = RwSignal::new(false);
    let editando = RwSignal::new(None::<String>);
    view! {
        <h1 class="tela">"Goals"</h1>
        <main class="obj">
            <div class="acoes" role="group" aria-label="Which goals to show">
                {ABAS.iter().map(|(status, rotulo, _)| view! {
                    <button type="button" aria-pressed=move || (aba.get() == *status).to_string()
                        on:click=move |_| aba.set(status)>{*rotulo}</button>
                }).collect_view()}
                <button type="button" class="forte obj-novo" aria-expanded=move || novo.get().to_string()
                    on:click=move |_| novo.update(|n| *n = !*n)>"New goal"</button>
            </div>
            <Show when=move || novo.get()>{move || formulario(c, dados, novo, aba)}</Show>
            {dados.mostrar(move |d| {
                let status = aba.get();
                let achadas = da_aba(&d.goals, status);
                if achadas.is_empty() {
                    let vazio = ABAS.iter().find(|a| a.0 == status).map_or("", |a| a.2);
                    return view! { <p class="painel">{vazio}</p> }.into_any();
                }
                achadas.into_iter().map(|a| view! {
                    <section class="painel">{meta(c, a.meta, a.dentro_de, abertos, editando)}</section>
                }).collect_view().into_any()
            })}
        </main>
    }
}

fn formulario(c: Central, dados: Dados<Metas>, novo: RwSignal<bool>, aba: RwSignal<&'static str>) -> impl IntoView {
    let titulo = RwSignal::new(String::new());
    let descricao = RwSignal::new(String::new());
    let pai = RwSignal::new(String::new());
    let campo = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if let Some(i) = campo.get() {
            let _ = i.focus();
        }
    });
    let opcoes = Memo::new(move |_| dados.valor.with(|d| d.as_ref().map(|d| nomes(&d.goals)).unwrap_or_default()));
    view! {
        <form class="painel obj-form" on:submit=move |ev| {
            ev.prevent_default();
            let t = titulo.get_untracked().trim().to_string();
            if t.is_empty() {
                c.avisar("Write the title of the goal.", vec![]);
                return;
            }
            let mut corpo = json!({ "title": t });
            let d = descricao.get_untracked().trim().to_string();
            if !d.is_empty() {
                corpo["description"] = d.into();
            }
            let p = pai.get_untracked();
            if !p.is_empty() {
                corpo["parentGoalId"] = p.into();
            }
            c.agir(Pedido::post("/api/goals", corpo), move |_| {
                novo.set(false);
                aba.set("ativo");
                c.avisar("Goal created.", vec![]);
            });
        }>
            <label for="obj-titulo">"Title"</label>
            <input id="obj-titulo" type="text" autocomplete="off" required node_ref=campo
                on:input=move |ev| titulo.set(event_target_value(&ev))/>
            <label for="obj-descricao">"Description (optional)"</label>
            <textarea id="obj-descricao" rows="2" on:input=move |ev| descricao.set(event_target_value(&ev))></textarea>
            <label for="obj-pai">"Inside which goal"</label>
            <select id="obj-pai" on:change=move |ev| pai.set(event_target_value(&ev))>
                <option value="">"None"</option>
                {move || opcoes.get().into_iter().map(|(id, nome)| {
                    let escolhida = pai.with_untracked(|p| *p == id);
                    view! { <option value=id selected=escolhida>{nome}</option> }
                }).collect_view()}
            </select>
            <div class="acoes"><button type="submit" class="forte">"Create goal"</button></div>
        </form>
    }
}

/// Título e descrição de um objetivo, no lugar dele.
fn editor(c: Central, id: String, titulo: String, descricao: Option<String>, editando: RwSignal<Option<String>>) -> impl IntoView {
    let (novo_titulo, nova_descricao) = (RwSignal::new(titulo.clone()), RwSignal::new(descricao.clone().unwrap_or_default()));
    let campo = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if let Some(i) = campo.get() {
            let _ = i.focus();
        }
    });
    view! {
        <form class="obj-form" on:submit=move |ev| {
            ev.prevent_default();
            let caminho = format!("/api/goals/{id}");
            let corpo = json!({ "title": novo_titulo.get_untracked(), "description": nova_descricao.get_untracked() });
            let volta = Pedido::patch(caminho.clone(), json!({ "title": titulo, "description": descricao }));
            c.agir(Pedido::patch(caminho, corpo), move |_| {
                editando.set(None);
                c.avisar("Goal saved.", vec![volta]);
            });
        }>
            <label>"Title"
                <input type="text" autocomplete="off" required node_ref=campo prop:value=move || novo_titulo.get()
                    on:input=move |ev| novo_titulo.set(event_target_value(&ev))/>
            </label>
            <label>"Description"
                <textarea rows="3" prop:value=move || nova_descricao.get()
                    on:input=move |ev| nova_descricao.set(event_target_value(&ev))></textarea>
            </label>
            <div class="acoes">
                <button type="submit" class="forte">"Save"</button>
                <button type="button" on:click=move |_| editando.set(None)>"Cancel"</button>
            </div>
        </form>
    }
}

fn meta(
    c: Central,
    m: Meta,
    dentro_de: Option<String>,
    abertos: RwSignal<Vec<String>>,
    editando: RwSignal<Option<String>>,
) -> AnyView {
    let dados = StoredValue::new((m.id.clone(), m.title.clone(), m.description.clone()));
    let aqui = move || editando.with(|e| dados.with_value(|d| e.as_ref() == Some(&d.0)));
    let id = m.id;
    let chave = id.clone();
    let aberto = abertos.with_untracked(|a| a.contains(&id));
    let antes = m.status.clone();
    let titulo = m.title.clone();
    let sem_nada = m.tasks.is_empty() && m.sub_goals.is_empty();
    let n = m.sub_goals.len();
    let botoes = mudancas(&m.status)
        .iter()
        .map(|&(rotulo, status, frase)| {
            let (id, antes, titulo) = (id.clone(), antes.clone(), titulo.clone());
            view! {
                <button type="button" on:click=move |_| {
                    let caminho = format!("/api/goals/{id}");
                    let volta = Pedido::patch(caminho.clone(), json!({ "status": antes }));
                    let aviso = format!("{frase}: {titulo}.");
                    c.agir(Pedido::patch(caminho, json!({ "status": status })), move |_| c.avisar(aviso, vec![volta]));
                }>{rotulo}</button>
            }
        })
        .collect_view();
    let tarefas = m
        .tasks
        .into_iter()
        .map(|t| {
            let situacao = if t.status == "done" { "Done" } else { estado(&t.status) };
            view! {
                <li>
                    <button type="button" class="obj-tarefa" on:click=move |_| c.abrir_ficha(t.id.clone())>
                        <strong>{situacao}": "</strong>{t.title}
                    </button>
                    {area::etiqueta(&t.workspace)}
                    {t.criada_por_rotina.then(|| view! { <span class="miudo">"Created automatically"</span> })}
                </li>
            }
        })
        .collect_view();
    let internas = m
        .sub_goals
        .into_iter()
        .map(|s| view! { <div class="obj-interno">{meta(c, s, None, abertos, editando)}</div> })
        .collect_view();
    view! {
        {dentro_de.map(|d| view! { <p class="miudo">"Inside: " {d}</p> })}
        <h2>{m.title}</h2>
        <p class="miudo">{nome_status(&m.status)}</p>
        {barra(m.tasks_concluidas, m.total_tasks)}
        <p>{progresso(m.tasks_concluidas, m.total_tasks)}</p>
        {m.description.filter(|d| !d.is_empty()).map(|d| view! { <p class="obj-descricao">{d}</p> })}
        <ul class="obj-tarefas">{tarefas}</ul>
        {sem_nada.then(|| view! { <p class="miudo">"No tasks or goals inside."</p> })}
        {(n > 0).then(|| view! {
            <details open=aberto on:toggle=move |ev: ev::Event| {
                let abriu = event_target::<web_sys::HtmlDetailsElement>(&ev).open();
                abertos.update(|a| {
                    a.retain(|x| *x != chave);
                    if abriu {
                        a.push(chave.clone());
                    }
                });
            }>
                <summary>"Goals inside (" {n} ")"</summary>
                {internas}
            </details>
        })}
        {move || aqui().then(|| {
            let (id, titulo, descricao) = dados.get_value();
            editor(c, id, titulo, descricao, editando)
        })}
        <div class="acoes">
            {botoes}
            <button type="button" aria-expanded=move || aqui().to_string()
                on:click=move |_| editando.set((!aqui()).then(|| dados.with_value(|d| d.0.clone())))>"Edit"</button>
        </div>
    }
    .into_any()
}

#[component]
pub fn Etapas(raiz: String) -> impl IntoView {
    let c = Central::usar();
    let dados = carregar::<Caso>(move || format!("/api/objetivos/{raiz}"));
    // Caso que não existe tem texto próprio: a faixa comum de erro sai.
    let sumiu = RwSignal::new(false);
    Effect::new(move |_| {
        if c.erro.with(|e| e.as_deref() == Some(NAO_ACHADO)) {
            sumiu.set(true);
            c.erro.set(None);
        }
    });
    let corpo = move || match dados.valor.get() {
        Some(caso) => etapas(c, caso).into_any(),
        None if sumiu.get() => view! {
            <p class="painel">"I found no steps for this case. It may have been deleted or have no steps yet."</p>
        }
        .into_any(),
        None => match c.erro.get() {
            Some(_) => view! { <p class="painel">"The steps could not be loaded."</p> }.into_any(),
            None => view! { <p class="espera">"Loading..."</p> }.into_any(),
        },
    };
    view! {
        <main class="obj">
            <p><a href="/metricas">"Back to metrics"</a></p>
            {corpo}
        </main>
    }
}

fn etapas(c: Central, caso: Caso) -> impl IntoView {
    let total = caso.etapas.len() as i64;
    let feitas = caso.etapas.iter().filter(|t| t.status == "done").count() as i64;
    let linhas = caso
        .etapas
        .iter()
        .map(|t| {
            let depende = depois_de(t, &caso.etapas);
            let (id, titulo, situacao) = (t.id.clone(), t.title.clone(), estado(&t.status));
            view! {
                <li>
                    <button type="button" class="obj-etapa" on:click=move |_| c.abrir_ficha(id.clone())>
                        <strong>{titulo}</strong>
                        <span>{situacao}</span>
                        {depende.map(|d| view! { <span>{d}</span> })}
                    </button>
                </li>
            }
        })
        .collect_view();
    view! {
        <h1 class="tela obj-caso">{caso.raiz.title}</h1>
        {barra(feitas, total)}
        <p>{concluidas(&caso.etapas)}</p>
        <ol class="obj-etapas">{linhas}</ol>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn m(id: &str, status: &str, sub: Vec<Meta>) -> Meta {
        Meta { id: id.into(), title: format!("Meta {id}"), status: status.into(), sub_goals: sub, ..Default::default() }
    }

    fn vistas(metas: &[Meta], status: &str) -> Vec<(String, Option<String>)> {
        da_aba(metas, status).into_iter().map(|a| (a.meta.id, a.dentro_de)).collect()
    }

    #[test]
    fn pausado_dentro_de_ativo_aparece_em_pausados() {
        let arvore = [m("a", "ativo", vec![m("b", "pausado", vec![m("c", "ativo", vec![])]), m("d", "ativo", vec![])])];
        assert_eq!(vistas(&arvore, "pausado"), [("b".into(), Some("Meta a".into()))]);
        assert_eq!(vistas(&arvore, "ativo"), [("a".into(), None)], "c e d já estão dentro de a");
        assert!(vistas(&arvore, "arquivado").is_empty());
        assert_eq!(nomes(&arvore).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c", "d"]);
    }

    #[test]
    fn frases_e_botoes() {
        assert_eq!(progresso(4, 10), "4 of 10 tasks");
        assert_eq!(progresso(0, 1), "0 of 1 task");
        assert_eq!(progresso(0, 0), "No tasks yet");
        assert_eq!((parte(4, 10), parte(0, 0), parte(3, 3)), (40, 0, 100));
        let r = |s: &str| mudancas(s).iter().map(|x| (x.0, x.1)).collect::<Vec<_>>();
        assert_eq!(r("ativo"), [("Pause", "pausado"), ("Complete", "concluido"), ("Archive", "arquivado")]);
        assert_eq!(r("pausado"), [("Resume", "ativo"), ("Complete", "concluido"), ("Archive", "arquivado")]);
        assert_eq!(r("concluido"), [("Reopen", "ativo"), ("Archive", "arquivado")]);
        assert_eq!(r("arquivado"), [("Reopen", "ativo")]);
    }

    #[test]
    fn etapas_do_caso() {
        let t = |id: &str, status: &str, depende: Option<&str>| Tarefa {
            id: id.into(),
            title: format!("Etapa {id}"),
            status: status.into(),
            depends_on_id: depende.map(String::from),
            ..Default::default()
        };
        let v = [t("a", "done", None), t("b", "todo", Some("a")), t("c", "todo", Some("b")), t("d", "todo", Some("x"))];
        assert_eq!(concluidas(&v), "1 of 4 completed");
        assert_eq!(depois_de(&v[0], &v), None);
        assert_eq!(depois_de(&v[1], &v).as_deref(), Some("Only starts after: Etapa a (already done)"));
        assert_eq!(depois_de(&v[2], &v).as_deref(), Some("Only starts after: Etapa b"));
        assert_eq!(depois_de(&v[3], &v).as_deref(), Some("Only starts after: a task outside this case"));
    }
}
