//! As pastas de trabalho (ICM): o que pede atenção primeiro, o resto recolhido.
//!
//! Cada cartão é chaveado pela pasta e só se refaz quando os dados dela mudam; o que está aberto fica em
//! sinais, para a recarga não fechar nada.

use std::collections::{HashMap, HashSet};

use leptos::wasm_bindgen::{JsCast, JsValue};

use super::sessoes::{Abertas, gaveta};
use crate::comum::prelude::*;
use crate::comum::tipos::Citada;

/// Quantas das que pedem atenção ficam à vista.
const A_VISTA: usize = 5;

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Selo {
    frase: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Prazo {
    data: Option<String>,
    hora: Option<String>,
    texto: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Conversa {
    em: String,
    resumo: Option<String>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Divergencia {
    tarefa: Citada,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Pasta {
    chave: String,
    nome: String,
    area: String,
    caminho: String,
    passo: Option<String>,
    passo_data: Option<String>,
    ambiguo: bool,
    selo: Option<Selo>,
    prazos: Vec<Prazo>,
    /// Dia da última mudança do handoff; vazio = a pasta não tem um.
    modificado: Option<String>,
    tarefas: Vec<Citada>,
    ultima_conversa: Option<Conversa>,
    humano_checa: Vec<String>,
    divergencias: Vec<Divergencia>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Area {
    id: String,
    n: usize,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Resposta {
    hoje: String,
    atencao: Vec<Pasta>,
    em_dia: Vec<Pasta>,
    sem_handoff: Vec<Pasta>,
    areas: Vec<Area>,
}

/// As chaves das pastas da área escolhida; área vazia = todas.
fn chaves(lista: &[Pasta], area: &str) -> Vec<String> {
    lista.iter().filter(|p| area.is_empty() || p.area == area).map(|p| p.chave.clone()).collect()
}

/// A tarefa de prazo mais perto leva o contexto dela; sem tarefa, vai a pasta.
fn continuar(p: &Pasta) -> Pedido {
    p.tarefas.first().map_or_else(
        || Pedido::post("/api/abrir-claude", json!({ "pasta": p.caminho })),
        |t| Pedido::abrir_claude(&t.id),
    )
}

/// Com handoff, pede pela pasta dele; sem, pela tarefa (a pasta só vale com o arquivo lá).
fn atualizar_handoff(p: &Pasta) -> Pedido {
    let corpo = match p.tarefas.first().filter(|_| p.modificado.is_none()) {
        Some(t) => json!({ "taskId": t.id, "pedido": "handoff" }),
        None => json!({ "pasta": p.caminho, "pedido": "handoff" }),
    };
    Pedido::post("/api/abrir-claude", corpo)
}

/// A tarefa que retoma a pasta. O texto do handoff não é copiado: a ficha o mostra na hora, lido do arquivo.
fn tarefa_da_pasta(p: &Pasta, hoje: &str) -> Value {
    let id_area = if area::AREAS.iter().any(|(a, _)| *a == p.area) { p.area.as_str() } else { "pessoal" };
    json!({
        "title": format!("Continue: {}", p.nome),
        "workspace": id_area,
        "description": "Resume the work in this folder. The next step is in its _HANDOFF.md.",
        "deadline": p.prazos.first().map(|x| x.data.clone()).unwrap_or_else(|| Some(texto::somar_dias(hoje, 7))),
        "sourcePath": p.caminho,
    })
}

/// `navigator.clipboard.writeText`, sem depender de mais partes do `web_sys`.
fn copiar(texto: &str) -> bool {
    let pegar = |o: &JsValue, k: &str| js_sys::Reflect::get(o, &JsValue::from_str(k)).ok();
    let tentar = || {
        let area = pegar(&pegar(&window().into(), "navigator")?, "clipboard")?;
        let escrever: js_sys::Function = pegar(&area, "writeText")?.dyn_into().ok()?;
        escrever.call1(&area, &JsValue::from_str(texto)).ok()
    };
    tentar().is_some()
}

#[derive(Clone, Copy)]
struct Pagina {
    c: Central,
    dados: RwSignal<Option<Resposta>>,
    abertas: Abertas,
    /// Pastas que já ganharam tarefa nesta janela, com o id dela.
    criadas: RwSignal<HashMap<String, String>>,
}

impl Pagina {
    fn hoje(self) -> String {
        self.dados.with_untracked(|d| d.as_ref().map(|d| d.hoje.clone()).unwrap_or_default())
    }

    fn pasta(self, chave: String) -> Memo<Pasta> {
        Memo::new(move |_| {
            self.dados.with(|d| {
                d.iter()
                    .flat_map(|d| d.atencao.iter().chain(&d.em_dia).chain(&d.sem_handoff))
                    .find(|p| p.chave == chave)
                    .cloned()
                    .unwrap_or_default()
            })
        })
    }

    fn lista(self, chaves: Memo<Vec<String>>) -> impl IntoView {
        view! {
            <ul class="pas-lista">
                <For each=move || chaves.get() key=|k| k.clone() children=move |k| {
                    let p = self.pasta(k);
                    view! { <li class="pas-cartao">{move || p.with(|p| cartao(self, p))}</li> }
                }/>
            </ul>
        }
    }

    fn criar_tarefa(self, chave: String, corpo: Value) {
        if self.criadas.with_untracked(|g| g.contains_key(&chave)) {
            return;
        }
        self.c.agir(Pedido::post("/api/tasks", corpo), move |r| {
            if let Some(id) = r["id"].as_str() {
                self.criadas.update(|g| {
                    g.insert(chave, id.to_string());
                });
            }
            self.c.avisar("Task created.", vec![]);
        });
    }
}

fn cartao(t: Pagina, p: &Pasta) -> impl IntoView + use<> {
    let c = t.c;
    let hoje = t.hoje();
    let abrir = move |pedido: Pedido, frase: &'static str| c.agir(pedido, move |_| c.avisar(frase, vec![]));
    let claude = StoredValue::new(continuar(p));
    let handoff = StoredValue::new(atualizar_handoff(p));
    let caminho = StoredValue::new(p.caminho.clone());

    let escrito = p.passo_data.as_deref().map(|d| format!("written on {}", texto::dia(d)));
    let passo = p.passo.clone().map(|passo| {
        view! {
            <div class="pas-passo">
                <p class="pas-rotulo">"Next step"{escrito.map(|e| format!(", {e}"))}</p>
                <p>{passo}</p>
                {p.ambiguo.then(|| view! { <p class="miudo">"There may be a newer note in the file."</p> })}
            </div>
        }
    });
    let diverge = p
        .divergencias
        .iter()
        .map(|d| {
            let (id, titulo) = (d.tarefa.id.clone(), d.tarefa.title.clone());
            view! { <button type="button" class="pas-link" on:click=move |_| c.abrir_ficha(id.clone())>"See the task: " {titulo}</button> }
        })
        .collect_view();
    let prazos = p
        .prazos
        .iter()
        .map(|x| view! { <li><strong>{texto::prazo(x.data.as_deref(), x.hora.as_deref(), &hoje)}</strong>" " {x.texto.clone()}</li> })
        .collect_view();
    let tarefas = p
        .tarefas
        .iter()
        .map(|tarefa| {
            let id = tarefa.id.clone();
            let prazo = texto::prazo(tarefa.deadline.as_deref(), None, &hoje);
            view! {
                <li>
                    <button type="button" class="pas-link" on:click=move |_| c.abrir_ficha(id.clone())>{tarefa.title.clone()}</button>
                    <span class="miudo">{prazo}</span>
                </li>
            }
        })
        .collect_view();
    let conversa = p.ultima_conversa.as_ref().map(|u| {
        let quando = texto::quando(&u.em);
        view! { <p class="pas-conversa"><strong>"Last conversation, " {quando} ". "</strong>{u.resumo.clone()}</p> }
    });
    let confere = (!p.humano_checa.is_empty()).then(|| {
        let itens = p.humano_checa.iter().map(|i| view! { <li>{i.clone()}</li> }).collect_view();
        gaveta(t.abertas, format!("confere:{}", p.chave), "pas-confere", "What you check", view! { <ul>{itens}</ul> })
    });

    let abrir_pasta = match p.tarefas.first() {
        Some(tarefa) => {
            let id = tarefa.id.clone();
            view! {
                <button type="button" on:click=move |_| abrir(Pedido::abrir_pasta(&id), "Opening the folder.")>
                    {icone(ICONE_PASTA)} "Open the folder"
                </button>
            }
            .into_any()
        }
        None => view! {
            <button type="button" on:click=move |_| {
                if caminho.with_value(|x| copiar(x)) {
                    c.avisar("Path copied.", vec![]);
                } else {
                    c.avisar("Could not copy. The path is on the card.", vec![]);
                }
            }>{icone(ICONE_PASTA)} "Copy the path"</button>
        }
        .into_any(),
    };
    let criar = (p.tarefas.is_empty() && p.modificado.is_some()).then(|| {
        let dados = StoredValue::new((p.chave.clone(), tarefa_da_pasta(p, &hoje)));
        let criada = move || t.criadas.with(|g| dados.with_value(|d| g.get(&d.0).cloned()));
        view! {
            {move || match criada() {
                None => view! {
                    <button type="button" on:click=move |_| {
                        let (chave, corpo) = dados.get_value();
                        t.criar_tarefa(chave, corpo);
                    }>"Create a task for this folder"</button>
                }.into_any(),
                Some(id) => view! {
                    <button type="button" on:click=move |_| c.abrir_ficha(id.clone())>"Open the created task"</button>
                }.into_any(),
            }}
        }
    });

    view! {
        <p class="pas-topo">{area::etiqueta(&p.area)}</p>
        <h3>{p.nome.clone()}</h3>
        {p.selo.clone().map(|s| view! { <p class="pas-motivo">{s.frase}</p> })}
        {diverge}
        {passo}
        {(!p.prazos.is_empty()).then(|| view! { <ul class="pas-prazos">{prazos}</ul> })}
        {(!p.tarefas.is_empty()).then(|| view! { <ul class="pas-tarefas" aria-label="Tasks in this folder">{tarefas}</ul> })}
        {conversa}
        {confere}
        <div class="acoes">
            <button type="button" class="forte" on:click=move |_| abrir(claude.get_value(), "Opening Claude.")>
                {icone(ICONE_CLAUDE)} "Continue in Claude"
            </button>
            {abrir_pasta}
            {criar}
            <button type="button" on:click=move |_| abrir(handoff.get_value(), "Opening Claude.")>"Update the handoff"</button>
        </div>
        <p class="miudo pas-caminho">{p.caminho.clone()}</p>
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar::<Resposta>(|| "/api/pastas".into()).valor;
    let t = Pagina { c, dados, abertas: RwSignal::new(HashSet::new()), criadas: RwSignal::new(HashMap::new()) };
    let area = RwSignal::new(String::new());
    let todas = RwSignal::new(false);
    let carregou = Memo::new(move |_| dados.with(Option::is_some));
    let areas = Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| d.areas.clone()).unwrap_or_default()));
    let secao = move |qual: fn(&Resposta) -> &Vec<Pasta>| {
        Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| area.with(|a| chaves(qual(d), a))).unwrap_or_default()))
    };
    let atencao = secao(|d| &d.atencao);
    let em_dia = secao(|d| &d.em_dia);
    let sem_handoff = secao(|d| &d.sem_handoff);
    let visiveis = Memo::new(move |_| {
        let n = if todas.get() { usize::MAX } else { A_VISTA };
        atencao.with(|v| v.iter().take(n).cloned().collect())
    });
    let filtro = move |id: String, rotulo: String| {
        let (aperta, marcada) = (id.clone(), id);
        view! {
            <button type="button" aria-pressed=move || area.with(|a| *a == marcada).to_string()
                on:click=move |_| { area.set(aperta.clone()); todas.set(false); }>{rotulo}</button>
        }
    };
    view! {
        <h1 class="tela">"Folders"</h1>
        <Show
            when=move || carregou.get()
            fallback=move || c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Reading the folders..."</p> })
        >
            <main class="pas">
                <div class="acoes" role="group" aria-label="Filter by area">
                    {filtro(String::new(), "All".into())}
                    {move || areas.get().into_iter().map(|a| {
                        filtro(a.id.clone(), format!("{} ({})", area::nome(&a.id), a.n))
                    }).collect_view()}
                </div>
                <section>
                    <h2>"Needs attention (" {move || atencao.with(Vec::len)} ")"</h2>
                    {move || atencao.with(Vec::is_empty).then(|| view! { <p class="miudo">"No folder needs attention."</p> })}
                    {t.lista(visiveis)}
                    <Show when=move || { atencao.with(Vec::len) > A_VISTA }>
                        <div class="acoes pas-mais">
                            <button type="button" aria-expanded=move || todas.get().to_string()
                                on:click=move |_| todas.update(|v| *v = !*v)>
                                {move || if todas.get() {
                                    "Show less".to_string()
                                } else {
                                    format!("{} more", atencao.with(Vec::len).saturating_sub(A_VISTA))
                                }}
                            </button>
                        </div>
                    </Show>
                </section>
                {gaveta(t.abertas, "em-dia".into(), "painel", move || format!("Up to date ({})", em_dia.with(Vec::len)), t.lista(em_dia))}
                {gaveta(
                    t.abertas,
                    "sem-handoff".into(),
                    "painel",
                    move || format!("No handoff ({})", sem_handoff.with(Vec::len)),
                    t.lista(sem_handoff),
                )}
            </main>
        </Show>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn p(area: &str, tarefas: &[&str], modificado: bool) -> Pasta {
        Pasta {
            chave: format!("e:\\{area}"),
            area: area.into(),
            caminho: "E:\\x".into(),
            modificado: modificado.then(|| "2026-12-28".into()),
            tarefas: tarefas.iter().map(|id| Citada { id: (*id).into(), ..Default::default() }).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn filtro_por_area() {
        let v = [p("financas", &[], true), p("musica", &[], true)];
        assert_eq!(chaves(&v, "").len(), 2);
        assert_eq!(chaves(&v, "musica"), ["e:\\musica"]);
        assert!(chaves(&v, "atelier").is_empty());
    }

    #[test]
    fn pedidos_com_e_sem_tarefa() {
        assert_eq!(continuar(&p("financas", &["a", "b"], true)).corpo, json!({ "taskId": "a" }));
        assert_eq!(continuar(&p("financas", &[], true)).corpo, json!({ "pasta": "E:\\x" }));
        assert_eq!(atualizar_handoff(&p("financas", &["a"], true)).corpo, json!({ "pasta": "E:\\x", "pedido": "handoff" }));
        assert_eq!(atualizar_handoff(&p("financas", &["a"], false)).corpo, json!({ "taskId": "a", "pedido": "handoff" }));
    }

    #[test]
    fn tarefa_da_pasta_nao_copia_o_handoff() {
        let p: Pasta = serde_json::from_value(json!({ "chave": "k", "nome": "Caso x", "area": "metodo", "caminho": "E:\\work\\x",
            "passo": "segredo do caso", "prazos": [] }))
        .unwrap();
        let v = tarefa_da_pasta(&p, "2026-12-28");
        assert_eq!((v["title"].as_str(), v["workspace"].as_str()), (Some("Continue: Caso x"), Some("pessoal")));
        assert_eq!((v["deadline"].as_str(), v["sourcePath"].as_str()), (Some("2027-01-04"), Some("E:\\work\\x")));
        assert!(!v.to_string().contains("segredo"));
    }

    #[test]
    fn resposta_do_servidor() {
        let r: Resposta = serde_json::from_value(json!({ "hoje": "2026-12-28", "atencao": [{ "chave": "k", "passoData": null,
            "selo": { "id": "velho", "frase": "f" }, "humanoCheca": ["x"], "divergencias": [], "ultimaConversa": null,
            "tarefas": [{ "id": "a", "title": "t", "deadline": null, "plannedFor": null, "status": "todo" }] }],
            "emDia": [], "semHandoff": [], "areas": [{ "id": "musica", "n": 1 }] }))
        .unwrap();
        assert_eq!((r.atencao[0].selo.as_ref().unwrap().frase.as_str(), r.areas[0].n), ("f", 1));
    }
}
