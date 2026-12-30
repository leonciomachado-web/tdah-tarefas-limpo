//! A tela Agora: uma tarefa por vez e o resto do dia ao lado.

mod foco;
mod lado;
mod parar;
mod tempo;
mod travei;

use std::time::Duration;

use leptos::html::{H1, Input, Textarea};

use crate::comum::pedidos::{adiar, concluir, pode_adiar};
use crate::comum::prelude::*;

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    id: String,
    title: String,
    status: String,
    planned_for: Option<String>,
    planned_time: Option<String>,
    deadline: Option<String>,
    deadline_time: Option<String>,
    estimate_min: Option<i64>,
    recorrente: bool,
    /// `ok`, `falta` (sem vínculo) ou `sumiu` (o caminho não existe mais).
    pasta: String,
    caminho: Option<String>,
    descricao: Option<String>,
    grupo: String,
    comece_por: Option<String>,
    foco: Foco,
    handoff: Option<DoHandoff>,
    /// Posição entre as escolhidas do dia, de 1 a 3.
    escolhida: Option<u8>,
}

impl Item {
    /// Prazo de fora ou fatal, no dia ou vencido.
    fn urgente(&self, hoje: &str) -> bool {
        (self.foco.fatal || self.foco.prazo_tipo.as_deref() == Some("real"))
            && self.deadline.as_deref().is_some_and(|d| !d.is_empty() && d <= hoje)
    }

    fn prazo(&self, hoje: &str) -> String {
        let tipo = self.foco.prazo_tipo.as_deref();
        texto::prazo_com_tipo(self.deadline.as_deref(), self.deadline_time.as_deref(), hoje, tipo, self.foco.fatal)
    }
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Andamento {
    task_id: String,
    desde: i64,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Externo {
    title: String,
    planned_time: Option<String>,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Carga {
    carga_min: f64,
    capacidade_min: f64,
    percentual: f64,
}

#[derive(Clone, PartialEq, Deserialize)]
struct DiaHoje {
    comecou: bool,
    fechou: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Compromisso {
    title: String,
    hora: String,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Parou {
    task_id: String,
    em: i64,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Agora {
    hoje: String,
    em_andamento: Option<Andamento>,
    fila: Vec<Item>,
    externos: Vec<Externo>,
    carga: Carga,
    do_claude: Vec<Item>,
    dia: DiaHoje,
    proximo_compromisso: Option<Compromisso>,
    capturas: usize,
    dias_fora: i64,
    contador_parou: Option<Parou>,
}

#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    /// "Agora não": só na memória desta janela.
    pulos: RwSignal<Vec<String>>,
    puxada: RwSignal<Option<String>>,
    titulo: NodeRef<H1>,
    /// Uma ação trocou o cartão: o foco vai para o título novo, e Enter repetido não aciona o
    /// botão do cartão seguinte.
    quer_foco: StoredValue<bool>,
    /// "Travei" aberto: a tarefa e o motivo tocado.
    trava: RwSignal<Option<(String, Option<usize>)>>,
    passo: RwSignal<Option<travei::Passo>>,
    /// Anda de 5 em 5 segundos: o disco, os avisos e a pergunta dos 5 minutos.
    relogio: RwSignal<i64>,
    /// "Parar" aberto, para a tarefa do contador.
    parando: RwSignal<Option<String>>,
    tempo: RwSignal<tempo::Guardado>,
    /// O próximo compromisso: título e hora.
    proximo: Memo<Option<(String, String)>>,
    filtro: RwSignal<lado::Filtro>,
    modo_foco: RwSignal<bool>,
    dispensado: RwSignal<bool>,
    abrir_resto: RwSignal<bool>,
    abrir_atrasadas: RwSignal<bool>,
    abrir_claude: RwSignal<bool>,
}

impl Estado {
    fn agir(self, pedido: Pedido, deu_certo: impl FnOnce(Estado) + 'static) {
        self.c.agir(pedido, move |_| {
            self.quer_foco.set_value(true);
            deu_certo(self);
        });
    }

    fn avisar(self, texto: String, id: &str, volta: Vec<Pedido>) {
        let id = id.to_string();
        self.c.avisar(texto, volta);
        self.c.aviso.update(|a| {
            if let Some(a) = a {
                a.ao_desfazer = Some(Callback::new(move |()| self.trazer(id.clone())));
            }
        });
    }

    fn feito(self, t: Item, hoje: String, correndo: bool) {
        let (vai, volta) = concluir(&t.id, t.recorrente, &t.status, &hoje);
        self.agir(vai, move |e| {
            e.esquecer_passo(&t.id);
            e.parando.set(None);
            let contador = if correndo { " If you undo, the timer does not start again by itself." } else { "" };
            e.avisar(format!("Completed: {}.{contador}", nome(&t)), &t.id, vec![volta]);
        });
    }

    fn adiar(self, t: Item, hoje: String) {
        let (vai, volta) = adiar(&t.id, t.planned_for.as_deref());
        self.agir(vai, move |e| {
            e.esquecer_passo(&t.id);
            let mut frase = format!("Moved to tomorrow: {}.", nome(&t));
            // Prazo que não é meta, ou escolha do dia, seguram a tarefa na lista.
            let meta = t.foco.prazo_tipo.as_deref() == Some("meta") && !t.foco.fatal;
            let prazo = t.deadline.as_deref().filter(|d| !meta && !d.is_empty() && *d <= hoje.as_str());
            let motivo = match prazo {
                Some(d) if d == hoje => Some("It is due today"),
                Some(_) => Some("It is overdue"),
                None => t.escolhida.map(|_| "It is one of today's chosen tasks"),
            };
            if let Some(motivo) = motivo {
                frase.push_str(&format!(" {motivo}, so it stays at the end of the list."));
                e.pulos.update(|p| texto::pular(p, &t.id));
                e.soltar(&t.id);
            }
            e.avisar(frase, &t.id, vec![volta]);
        });
    }

    /// Troca quem faz a tarefa, com Desfazer.
    fn quem_faz(self, t: Item, quem: &'static str) {
        self.c.agir(Pedido::foco(&t.id, json!({ "quemFaz": quem })), move |r| {
            self.quer_foco.set_value(true);
            self.soltar(&t.id);
            let frase = if quem == "claude" {
                format!("Moved to the \"Claude can do\" list: {}. It gets done when you ask for the day's tasks.", nome(&t))
            } else {
                format!("Back to you: {}.", nome(&t))
            };
            self.avisar(frase, &t.id, vec![Pedido::foco(&t.id, r["antes"].clone())]);
        });
    }

    /// Grava um campo de texto da tarefa; vazio não faz nada.
    fn gravar(self, id: String, campo: &'static str, valor: String) {
        if !valor.is_empty() {
            self.agir(Pedido::tarefa(&id, json!({ campo: valor })), |_| ());
        }
    }

    fn trazer(self, id: String) {
        self.pulos.update(|p| p.retain(|x| *x != id));
        self.puxada.set(Some(id));
    }

    fn soltar(self, id: &str) {
        if self.puxada.with_untracked(|p| p.as_deref() == Some(id)) {
            self.puxada.set(None);
        }
    }

    fn puxar(self, id: String) {
        if !self.c.ocupado.get_untracked() {
            self.quer_foco.set_value(true);
            self.trazer(id);
            self.c.aviso.set(None);
        }
    }

    fn agora_nao(self, t: &Item, sozinha: bool) {
        if self.c.ocupado.get_untracked() {
            return;
        }
        if sozinha {
            self.c.avisar("This is the only task on today's list.", vec![]);
            return;
        }
        self.quer_foco.set_value(true);
        self.pulos.update(|p| texto::pular(p, &t.id));
        self.soltar(&t.id);
        self.c.aviso.set(None);
    }
}

fn nome(t: &Item) -> String {
    texto::dividir(&t.title).1.trim_end_matches('.').to_string()
}

/// O cartão: a tarefa, o contador dela, se é a única, e o que houver sobre o contador (parado ou em outra).
#[derive(Clone, PartialEq)]
struct Cartao {
    item: Item,
    desde: Option<i64>,
    sozinha: bool,
    parou: Option<i64>,
    outra: Option<Item>,
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar_a_cada::<Agora>(Duration::from_secs(60), || "/api/agora".into()).valor;
    let proximo = Memo::new(move |_| {
        dados.with(|d| d.as_ref()?.proximo_compromisso.as_ref().map(|p| (p.title.clone(), p.hora.clone())))
    });
    let e = Estado {
        c,
        pulos: RwSignal::new(Vec::new()),
        puxada: RwSignal::new(None),
        titulo: NodeRef::new(),
        quer_foco: StoredValue::new(false),
        trava: RwSignal::new(None),
        passo: RwSignal::new(travei::ler()),
        relogio: RwSignal::new(travei::agora_ms()),
        parando: RwSignal::new(None),
        tempo: RwSignal::new(tempo::Guardado::ler()),
        proximo,
        filtro: RwSignal::new(lado::Filtro::default()),
        modo_foco: RwSignal::new(false),
        dispensado: RwSignal::new(false),
        abrir_resto: RwSignal::new(false),
        abrir_atrasadas: RwSignal::new(false),
        abrir_claude: RwSignal::new(false),
    };
    foco::iniciar(e);
    if let Ok(h) = set_interval_with_handle(move || e.relogio.set(travei::agora_ms()), Duration::from_secs(5)) {
        on_cleanup(move || h.clear());
    }
    // O aviso vale para o contador, esteja ou não a tarefa dele no cartão.
    Effect::new(move |_| {
        e.relogio.track();
        dados.with(|d| {
            let Some(d) = d else { return };
            let Some(a) = &d.em_andamento else { return };
            if let Some(t) = d.fila.iter().find(|t| t.id == a.task_id) {
                tempo::avisar(e, &a.task_id, a.desde, t.estimate_min);
            }
        });
    });
    // A fila desta janela (filtros, pulos e toques) e se algo coube no tempo pedido.
    let ordenada = Memo::new(move |_| {
        dados.with(|d| {
            let Some(d) = d else { return (Vec::new(), true) };
            let correndo = d.em_andamento.as_ref().map(|a| a.task_id.as_str());
            let puxada = e.puxada.get();
            let pesos = lado::pesos(&d.fila, &d.hoje, correndo, puxada.as_deref());
            let (ficam, coube) = lado::filtrar(&pesos, e.filtro.get());
            let ids: Vec<&str> = ficam.iter().map(|i| d.fila[*i].id.as_str()).collect();
            let ordem = e.pulos.with(|p| texto::ordenar(&ids, p, puxada.as_deref()));
            (ordem.into_iter().map(|i| d.fila[ficam[i]].clone()).collect::<Vec<Item>>(), coube)
        })
    });
    let lista = Memo::new(move |_| ordenada.with(|o| o.0.clone()));
    let coube = Memo::new(move |_| ordenada.with(|o| o.1));
    let hoje = Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| d.hoje.clone()).unwrap_or_default()));
    let carregou = Memo::new(move |_| dados.with(Option::is_some));
    // Em `Memo`: recarregar sem novidade não refaz as listas do lado nem tira o foco delas.
    let momento = Memo::new(move |_| {
        dados.with(|d| d.as_ref().map_or((false, false), |d| (d.dia.comecou, d.dias_fora >= 2)))
    });
    let dele = Memo::new(move |_| dados.with(|d| d.as_ref().map(|d| d.do_claude.clone()).unwrap_or_default()));
    // O cartão só é refeito quando algo dele muda: recarregar em silêncio não tira o foco.
    let atual = Memo::new(move |antes: Option<&Option<Cartao>>| {
        let t = lista.with(|l| l.first().cloned())?;
        let novo = dados.with(|d| {
            let d = d.as_ref()?;
            let a = d.em_andamento.as_ref();
            Some(Cartao {
                desde: a.filter(|a| a.task_id == t.id).map(|a| a.desde),
                sozinha: lista.with(|l| l.len() == 1),
                parou: d.contador_parou.as_ref().filter(|p| p.task_id == t.id).map(|p| p.em),
                outra: a.filter(|a| a.task_id != t.id).and_then(|a| d.fila.iter().find(|x| x.id == a.task_id).cloned()),
                item: t.clone(),
            })
        })?;
        // Com "Parar" aberto, o que está sendo digitado não se perde numa recarga.
        match antes.and_then(Option::as_ref) {
            Some(v) if e.parando.with(Option::is_some) && v.item.id == novo.item.id && v.desde == novo.desde => Some(v.clone()),
            _ => Some(novo),
        }
    });
    Effect::new(move |_| {
        atual.track();
        if e.quer_foco.get_value() {
            e.quer_foco.set_value(false);
            focar(e);
        }
    });
    Effect::new(move |antes: Option<()>| {
        e.trava.track();
        if antes.is_some() {
            focar(e);
        }
    });

    view! {
        <Show
            when=move || carregou.get()
            fallback=move || c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> })
        >
            <main class="agora">
                <div class="ag-coluna">
                    {move || match atual.get() {
                        Some(x) if e.trava.with(|v| v.as_ref().is_some_and(|(id, _)| *id == x.item.id)) => {
                            let motivo = e.trava.with(|v| v.as_ref().and_then(|(_, m)| *m));
                            travei::cartao(e, x.item, motivo, lista)
                        }
                        Some(x) => cartao(e, x, hoje.get()).into_any(),
                        None => view! {
                            <section class="cartao vazio">
                                {tempo::compromisso(e)}
                                <h1 class="t1" tabindex="-1" node_ref=e.titulo>"The day is closed."</h1>
                                <p>"Nothing else of yours for today."</p>
                                <a class="principal" href="/semana">"See the week"</a>
                            </section>
                        }.into_any(),
                    }}
                    {foco::rodape(e)}
                </div>
                <aside>
                    {lado::topo(e, dados)}
                    {lado::filtros(e, lista, coube)}
                    {move || {
                        let (comecou, voltando) = momento.get();
                        lado::resto(e, lista.get(), &hoje.get(), comecou, voltando)
                    }}
                    {move || lado::do_claude(e, dele.get())}
                    {move || dados.with(|d| d.as_ref().map(|d| (externos(d), carga(&d.carga))))}
                </aside>
            </main>
        </Show>
    }
}

fn focar(e: Estado) {
    request_animation_frame(move || {
        if let Some(h) = e.titulo.get_untracked() {
            let _ = h.focus();
        }
    });
}

/// "Comece por" e de onde veio: o passo do "Travei", o anotado, o do handoff ou a primeira etapa.
/// O que repete o "Você parou aqui" não aparece de novo.
fn comece_por(travei: Option<String>, t: &Item) -> Option<(String, Option<String>)> {
    let do_handoff = t.handoff.as_ref().and_then(|h| {
        let inicio = if h.ambiguo { "Maybe, from the handoff" } else { "From the handoff" };
        let de = h.data.as_deref().map_or(inicio.to_string(), |d| format!("{inicio}, {}", texto::dia(d)));
        Some((h.passo.clone()?, Some(de)))
    });
    let parado = t.foco.onde_parei.as_deref().map(str::trim);
    [travei.map(|p| (p, None)), t.foco.proximo_passo.clone().map(|p| (p, None)), do_handoff, t.comece_por.clone().map(|p| (p, None))]
        .into_iter()
        .flatten()
        .find(|(p, _)| !p.trim().is_empty() && Some(p.trim()) != parado)
}

fn cartao(e: Estado, x: Cartao, hoje: String) -> impl IntoView {
    let Cartao { item: t, desde, sozinha, parou, outra } = x;
    let (assunto, acao) = texto::dividir(&t.title);
    let letra = texto::tamanho(&acao);
    let correndo = desde.is_some();
    let tempo_dela = t.estimate_min.filter(|m| *m > 0 && !correndo).map(|m| format!(" Takes about {}.", texto::duracao(m)));
    let marcada = if t.grupo == "atrasada" {
        t.planned_for.as_deref().map(|d| format!(" It was planned for {}.", texto::dia(d)))
    } else {
        t.planned_time.as_deref().filter(|h| !h.is_empty()).map(|h| format!(" Planned for {}.", texto::hora(h)))
    };
    let id = StoredValue::new(t.id.clone());
    let abrir = move |caminho: &'static str| e.agir(Pedido::post(caminho, json!({ "taskId": id.get_value() })), |_| ());
    let (feita, adiada, pulada, passada) = (t.clone(), t.clone(), t.clone(), t.clone());
    let perguntar = Memo::new(move |_| {
        let agora = e.relogio.get();
        correndo && e.passo.with(|p| p.as_ref().is_some_and(|p| id.with_value(|id| p.hora_de_perguntar(id, agora))))
    });
    let da_pergunta = StoredValue::new((t.clone(), hoje.clone()));
    let parei = t.foco.onde_parei.clone().filter(|p| !p.trim().is_empty()).map(|p| {
        let quando = t.foco.onde_parei_em.as_deref().map(|d| format!(" on {}", texto::quando(d)));
        view! { <p class="ag-parou"><span>"You stopped here" {quando}</span>{p}</p> }
    });
    let do_item = StoredValue::new(t.clone());
    let passo = move || {
        let meu = e.passo.with(|p| p.as_ref().filter(|p| id.with_value(|id| *id == p.tarefa)).map(|p| p.texto.clone()));
        do_item.with_value(|t| comece_por(meu, t)).map(|(p, de)| view! {
            <p class="passo"><span>"Begin with"</span><strong>{p}</strong>{de.map(|d| view! { <span>{d}</span> })}</p>
        })
    };
    let selo = t.handoff.as_ref().and_then(|h| h.selo.clone()).map(|s| view! { <p class="ag-selo">{s}</p> });
    // "Parar" vale para a tarefa do contador, seja a do cartão ou outra.
    let do_contador = correndo.then(|| t.clone()).or_else(|| outra.clone());
    let do_contador_id = StoredValue::new(do_contador.as_ref().map(|t| t.id.clone()));
    let parando = Memo::new(move |_| {
        e.parando.with(|p| p.is_some() && do_contador_id.with_value(|id| id == p))
    });
    let para_parar = StoredValue::new(do_contador);
    let relogio_dela = desde.map(|d| tempo::disco(e, t.clone(), d, hoje.clone(), perguntar));
    let avisos = tempo::situacao(e, &t, parou.filter(|_| !correndo), outra);
    let claude = t.foco.quem_faz.as_deref() != Some("claude");
    let (hoje_feito, hoje_adiar) = (hoje.clone(), hoje.clone());
    let adiavel = pode_adiar(t.recorrente, t.planned_for.as_deref(), &hoje);
    // Só os botões que estão na tela, na mesma ordem.
    let explicados = [
        (!correndo, ajuda::COMECAR),
        (true, ajuda::FEITO),
        (correndo, ajuda::PARAR),
        (true, ajuda::TRAVEI),
        (true, ajuda::AGORA_NAO),
        (adiavel, ajuda::AMANHA),
        (true, ajuda::FICHA),
        (t.pasta != "sumiu", ajuda::CONTINUAR),
        (claude, ajuda::PASSAR),
        (t.pasta == "ok", ajuda::PASTA),
        (t.pasta != "ok", ajuda::VINCULAR),
    ];
    let explicados = explicados.into_iter().filter(|(ha, _)| *ha).map(|(_, b)| b).collect();
    view! {
        <section class="cartao" aria-label="Current task">
            {tempo::compromisso(e)}
            {assunto.map(|a| view! { <p class="assunto">{a}</p> })}
            <h1 class=letra tabindex="-1" node_ref=e.titulo>{acao}</h1>
            <p class="quando"><strong>{t.prazo(&hoje)}"."</strong>{(t.status == "waiting").then_some(" Waiting for a reply: today is the day to check.")}{marcada}{tempo_dela}</p>
            {parei}
            {passo}
            {selo}
            {resumo(e, &t)}
            {relogio_dela}
            {avisos}
            {move || perguntar.get().then(|| {
                let (t, hoje) = da_pergunta.get_value();
                travei::pergunta(e, t, hoje)
            })}
            {move || parando.get().then(|| para_parar.get_value().map(|t| parar::formulario(e, t)))}
            <div class="botoes" hidden=move || perguntar.get() || parando.get() aria-busy=move || e.c.ocupado.get().to_string()>
                {(!correndo).then(|| view! {
                    <button type="button" class="principal" on:click=move |_| abrir("/api/agora/comecar")>"Start"</button>
                })}
                <button type="button" class=if correndo { "principal" } else { "segundo" }
                    on:click=move |_| e.feito(feita.clone(), hoje_feito.clone(), correndo)>"Done"</button>
                {correndo.then(|| view! {
                    <button type="button" class="segundo" on:click=move |_| e.parando.set(Some(id.get_value()))>"Stop"</button>
                })}
                <button type="button" class="segundo travei" on:click=move |_| e.travar(id.get_value())>"I'm stuck"</button>
                <button type="button" class="leve" on:click=move |_| e.agora_nao(&pulada, sozinha)>
                    "Not now, show another"
                </button>
                {adiavel.then(|| view! {
                    <button type="button" class="leve" on:click=move |_| e.adiar(adiada.clone(), hoje_adiar.clone())>
                        "Leave for tomorrow"
                    </button>
                })}
            </div>
            <div class="atalhos">
                <button type="button" on:click=move |_| e.c.abrir_ficha(id.get_value())>"See the details"</button>
                {(t.pasta != "sumiu").then(|| view! {
                    <button type="button" on:click=move |_| abrir("/api/abrir-claude")>
                        {icone(ICONE_CLAUDE)} "Continue in Claude"
                    </button>
                })}
                {claude.then(|| view! {
                    <button type="button" on:click=move |_| e.quem_faz(passada.clone(), "claude")>"Leave for Claude to do later"</button>
                })}
                {if t.pasta == "ok" {
                    view! {
                        <button type="button" title=t.caminho.clone() on:click=move |_| abrir("/api/abrir-pasta")>
                            {icone(ICONE_PASTA)} "Open the folder"
                        </button>
                    }.into_any()
                } else {
                    sem_pasta(e, &t).into_any()
                }}
            </div>
            {ajuda::botoes(explicados)}
        </section>
    }
}

/// Pasta é opcional: o campo fica recolhido, menos quando a pasta gravada sumiu.
fn sem_pasta(e: Estado, t: &Item) -> impl IntoView + use<> {
    let campo = NodeRef::<Input>::new();
    let id = t.id.clone();
    let sumiu = t.pasta == "sumiu";
    let motivo = t.caminho.clone().filter(|_| sumiu).map(|c| view! {
        <strong>"The linked folder no longer exists: " {c} ". "</strong>
    });
    view! {
        <details class="preencher" open=sumiu>
            <summary>{icone(ICONE_PASTA)} "Link a folder"</summary>
            <form on:submit=move |ev| {
                ev.prevent_default();
                if let Some(c) = campo.get_untracked() {
                    e.gravar(id.clone(), "sourcePath", texto::caminho_colado(&c.value()));
                }
            }>
                <label for="folder">{motivo} "Paste the address of the folder for this project, note or subject:"</label>
                <input id="folder" type="text" autocomplete="off" spellcheck="false" placeholder="C:\\folder\\of\\the\\subject" node_ref=campo/>
                <button type="submit">"Save"</button>
            </form>
        </details>
    }
}

/// O resumo é o que diz do que se trata, na tela e na conversa com o Claude. Sem ele, a tela pede.
fn resumo(e: Estado, t: &Item) -> AnyView {
    let campo = NodeRef::<Textarea>::new();
    let id = t.id.clone();
    let fatal = t.foco.fatal;
    let Some(d) = t.descricao.as_deref().map(texto::sem_marca_fatal).filter(|d| !d.is_empty()) else {
        return view! {
            <form class="sem-resumo" on:submit=move |ev| {
                ev.prevent_default();
                if let Some(c) = campo.get_untracked() {
                    // A marca do prazo fatal mora na descrição: escrever o resumo não pode tirá-la.
                    let marca = if fatal { "\n#fatal" } else { "" };
                    e.gravar(id.clone(), "description", format!("{}{marca}", c.value().trim()));
                }
            }>
                <label for="resumo"><strong>"The summary is missing."</strong>" Say in one or two sentences what this is about and where it stands. Claude will read it too:"</label>
                <textarea id="resumo" rows="2" node_ref=campo></textarea>
                <button type="submit">"Save summary"</button>
            </form>
        }.into_any();
    };
    let (curto, tem_mais) = texto::resumo(&d);
    if tem_mais {
        view! {
            <details class="resumo">
                <summary><span class="curto">{curto}</span><span class="mais">"See all"</span></summary>
                <p>{d}</p>
            </details>
        }.into_any()
    } else {
        view! { <p class="resumo">{curto}</p> }.into_any()
    }
}

fn linha(e: Estado, t: Item, hoje: &str, marcar_sem_duracao: bool) -> impl IntoView + use<> {
    let (assunto, acao) = texto::dividir(&t.title);
    let mut detalhes: Vec<String> = assunto.into_iter().collect();
    if t.deadline.as_deref().is_some_and(|d| !d.is_empty()) {
        detalhes.push(t.prazo(hoje));
    }
    match t.estimate_min.filter(|m| *m > 0) {
        Some(m) => detalhes.push(texto::duracao(m)),
        None if marcar_sem_duracao => detalhes.push("no duration".into()),
        None => {}
    }
    let id = t.id;
    view! {
        <li><button type="button" on:click=move |_| e.puxar(id.clone())>
            <strong>{acao}</strong>
            <span>{detalhes.join(". ")}</span>
        </button></li>
    }
}

fn externos(d: &Agora) -> impl IntoView + use<> {
    let linhas = d.externos.iter().map(|x| {
        let hora = x.planned_time.as_deref().map_or("All day".to_string(), texto::hora);
        view! { <li><strong>{hora}</strong> " " {x.title.clone()}</li> }
    }).collect_view();
    (!d.externos.is_empty()).then(|| view! { <section><h2>"On the calendar"</h2><ul class="externos">{linhas}</ul></section> })
}

fn carga(c: &Carga) -> impl IntoView + use<> {
    let (carga, cabe) = (c.carga_min as i64, c.capacidade_min.max(0.0) as i64);
    let frase = format!("{} of planned work, {} free in the day", texto::duracao(carga), texto::duracao(cabe));
    let excesso = carga - cabe;
    let passou = excesso > 0;
    let largura = format!("width:{}%", c.percentual.clamp(0.0, 100.0));
    view! {
        <section>
            <h2>"Fits in the day"</h2>
            <div class="barra" class:cheia=passou aria-hidden="true"><div style=largura></div></div>
            <p>{frase}"."</p>
            {passou.then(|| view! { <p class="excesso">{texto::duracao(excesso)} " over what fits."</p> })}
        </section>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn item() -> Item {
        serde_json::from_value(json!({
            "id": "a", "title": "t", "status": "todo", "plannedFor": null, "plannedTime": null, "deadline": null,
            "deadlineTime": null, "estimateMin": null, "recorrente": false, "pasta": "falta", "caminho": null,
            "descricao": null, "grupo": "hoje", "comecePor": "etapa", "foco": {}, "handoff": null, "escolhida": null
        }))
        .unwrap()
    }

    #[test]
    fn comece_por_na_ordem_e_sem_repetir() {
        let mut t = item();
        let ver = |t: &Item, travei: Option<&str>| comece_por(travei.map(String::from), t).map(|(p, de)| (p, de.unwrap_or_default()));
        let par = |p: &str, de: &str| Some((p.to_string(), de.to_string()));
        assert_eq!(ver(&t, None), par("etapa", ""));
        t.handoff = Some(DoHandoff { passo: Some("do arquivo".into()), data: Some("2026-12-27".into()), ..Default::default() });
        assert_eq!(ver(&t, None), par("do arquivo", "From the handoff, Dec 27"));
        t.handoff = Some(DoHandoff { passo: Some("do arquivo".into()), ambiguo: true, ..Default::default() });
        assert_eq!(ver(&t, None), par("do arquivo", "Maybe, from the handoff"));
        t.foco.proximo_passo = Some("anotado".into());
        assert_eq!(ver(&t, None), par("anotado", ""));
        assert_eq!(ver(&t, Some("do travei")), par("do travei", ""));
        assert_eq!(ver(&t, Some("")), par("anotado", ""), "passo vazio não vale");
        t.foco.onde_parei = Some("anotado".into());
        assert_eq!(ver(&t, None), par("do arquivo", "Maybe, from the handoff"), "não repete o que já está acima");
    }

    #[test]
    fn urgente_so_com_prazo_de_fora_ou_fatal_no_dia() {
        let mut t = item();
        t.deadline = Some("2026-12-28".into());
        assert!(!t.urgente("2026-12-28"));
        t.foco.fatal = true;
        assert!(t.urgente("2026-12-28") && !t.urgente("2026-12-27"));
    }
}
