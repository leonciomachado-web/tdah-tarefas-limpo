//! A tela Semana: um bloco por dia, um embaixo do outro, e o que ficou de fora recolhido no fim.
//!
//! Muda o dia arrastando ou pelo botão "Mudar dia"; os dois usam `POST /api/lote-dia`, que devolve
//! como estava antes para o Desfazer.

use leptos::ev;
use leptos::html;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::{JsCast, JsValue};

use crate::comum::prelude::*;

/// O `lote-dia` aceita até 200 mudanças por pedido.
const LOTE: usize = 200;

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Dia {
    data: String,
    carga_min: f64,
    capacidade_min: f64,
    percentual: f64,
    tarefas: Vec<Tarefa>,
    prazos: Vec<Tarefa>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Mudanca {
    id: String,
    title: String,
    de: String,
    para: String,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Semana {
    hoje: String,
    de: String,
    dias: Vec<Dia>,
    atrasadas: Vec<Tarefa>,
    sem_data: Vec<Tarefa>,
    esperando: Vec<Tarefa>,
    aliviar: Vec<Mudanca>,
    horizonte: Vec<Adiante>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Excesso {
    data: String,
    min: i64,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Fatal {
    id: String,
    title: String,
    data: String,
}

/// Uma das próximas semanas, resumida.
#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Adiante {
    de: String,
    ate: String,
    carga_min: i64,
    acima: Vec<Excesso>,
    fatais: Vec<Fatal>,
}

#[derive(Clone, PartialEq)]
struct Arrasto {
    id: String,
    titulo: String,
    de: String,
}

#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    /// Primeiro dia da janela; `None` = hoje.
    de: RwSignal<Option<String>>,
    area: RwSignal<String>,
    /// Dias com "Mais N" aberto.
    abertos: RwSignal<Vec<String>>,
    /// Qual "Mudar dia" está aberto.
    menu: RwSignal<Option<String>>,
    /// Dia com a proposta de aliviar na tela.
    aliviando: RwSignal<Option<String>>,
    arrasta: RwSignal<Option<Arrasto>>,
    /// Dia sob o mouse, só se ali dá para soltar.
    alvo: RwSignal<Option<String>>,
}

impl Estado {
    /// Grava mudanças de dia; o Desfazer devolve o `antes` de cada resposta.
    fn mudar_dias(self, mudancas: Vec<(String, Option<String>)>, frase: String) {
        if mudancas.is_empty() {
            return;
        }
        let pedidos = mudancas
            .chunks(LOTE)
            .map(|parte| {
                let lista: Vec<Value> = parte.iter().map(|(id, dia)| json!({ "id": id, "plannedFor": dia })).collect();
                lote(json!(lista))
            })
            .collect();
        self.c.agir_varios(pedidos, move |respostas| {
            self.menu.set(None);
            self.aliviando.set(None);
            let volta = respostas.into_iter().rev().map(|r| lote(r["antes"].clone())).collect();
            self.c.avisar(frase, volta);
        });
    }

    fn mover(self, id: String, titulo: &str, para: Option<String>, hoje: &str) {
        let frase = match &para {
            Some(d) => format!("Moved to {}: {}.", nome_no_meio(d, hoje), nome(titulo)),
            None => format!("No planned day now: {}.", nome(titulo)),
        };
        self.mudar_dias(vec![(id, para)], frase);
    }

    fn feito(self, t: &Tarefa, dia: &str) {
        let (vai, volta) = t.concluir(dia);
        let frase = format!("Completed: {}.", nome(&t.title));
        self.c.agir(vai, move |_| self.c.avisar(frase, vec![volta]));
    }
}

fn lote(mudancas: Value) -> Pedido {
    Pedido::post("/api/lote-dia", json!({ "mudancas": mudancas }))
}

fn nome(titulo: &str) -> String {
    texto::dividir(titulo).1.trim_end_matches('.').to_string()
}

/// O dia no meio de uma frase: `hoje`, `amanhã`, `ontem` ou `Thursday, Dec 31`.
fn nome_no_meio(dia: &str, hoje: &str) -> String {
    let n = texto::dia_falado(dia, hoje);
    if matches!(n.as_str(), "Today" | "Tomorrow" | "Yesterday") { n.to_lowercase() } else { n }
}

/// Para onde a tarefa pode ir: os dias da janela de hoje em diante (menos o do bloco), hoje se
/// estiver fora da janela, e "Sem data" se ela tiver dia marcado.
fn destinos(dias: &[String], hoje: &str, bloco: Option<&str>, planejada: bool) -> Vec<(Option<String>, String)> {
    let fora = !dias.iter().any(|d| d == hoje);
    let mut v: Vec<(Option<String>, String)> = fora
        .then_some(hoje)
        .into_iter()
        .chain(dias.iter().map(String::as_str))
        .filter(|d| *d >= hoje && Some(*d) != bloco)
        .map(|d| (Some(d.to_string()), texto::dia_falado(d, hoje)))
        .collect();
    if planejada {
        v.push((None, "No date".into()));
    }
    v
}

fn pode_receber(origem: &str, destino: &str, hoje: &str) -> bool {
    origem != destino && destino >= hoje
}

fn da_area(lista: &[Tarefa], area: &str) -> Vec<Tarefa> {
    lista.iter().filter(|t| area.is_empty() || t.workspace == area).cloned().collect()
}

/// `17 tarefas, 11h`.
fn resumo_do_dia(tarefas: usize, carga: i64) -> String {
    format!("{}, {}", texto::contar(tarefas, "task", "tasks"), texto::duracao(carga))
}

fn acima(carga: i64, capacidade: i64) -> Option<String> {
    let sobra = carga - capacidade.max(0);
    (sobra > 0).then(|| format!("{} over what fits", texto::duracao(sobra)))
}

/// O `?de=AAAA-MM-DD` do endereço, se for uma data.
fn de_do_endereco(busca: &str) -> Option<String> {
    busca
        .trim_start_matches('?')
        .split('&')
        .find_map(|p| p.strip_prefix("de="))
        .filter(|d| d.len() == 10 && texto::dia_da_semana(d).is_some())
        .map(String::from)
}

fn nome_da_rotina(id: &str) -> &str {
    match id {
        "digest" => "daily summary",
        "backstop" => "routine backstop",
        "verificacao" => "check",
        "timer-cutoff" => "forgotten timer stop",
        "checkin-noite-envio" => "evening message",
        "checkin-noite-fechamento" => "evening wrap-up",
        "checkin-manha-envio" => "morning message",
        "checkin-manha-leitura" => "reading the morning reply",
        "despejo-voz" => "voice notes",
        "verificar-schema" => "data check",
        "vigia-waiting" => "watch on waiting tasks",
        "sessoes-varredura" => "reading Claude's conversations",
        outro => outro,
    }
}

fn linha_rotinas(rotinas: &[String]) -> Option<String> {
    let nomes: Vec<&str> = rotinas.iter().map(|r| nome_da_rotina(r)).collect();
    match nomes.len() {
        0 => None,
        1 => Some(format!("An automatic routine failed: {}.", nomes[0])),
        n => Some(format!("{n} automatic routines failed: {}.", nomes.join(", "))),
    }
}

fn linha_conversas(n: u64) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 Claude conversation open and idle".into()),
        n => Some(format!("{n} Claude conversations open and idle")),
    }
}

/// `ev.dataTransfer.setData`, por reflexão: o `web-sys` daqui não liga o tipo `DataTransfer`.
fn levar_texto(ev: &ev::DragEvent, texto: &str) {
    let Ok(dados) = js_sys::Reflect::get(ev, &"dataTransfer".into()) else { return };
    if let Ok(f) = js_sys::Reflect::get(&dados, &"setData".into()).and_then(|f| f.dyn_into::<js_sys::Function>()) {
        let _ = f.call2(&dados, &"text/plain".into(), &texto.into());
    }
}

fn endereco_atual() -> Option<String> {
    de_do_endereco(&window().location().search().unwrap_or_default())
}

fn guardar_no_endereco(de: Option<&str>) {
    let url = de.map_or("/semana".to_string(), |d| format!("/semana?de={d}"));
    if let Ok(h) = window().history() {
        let _ = h.replace_state_with_url(&JsValue::NULL, "", Some(&url));
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let e = Estado {
        c: Central::usar(),
        de: RwSignal::new(endereco_atual()),
        area: RwSignal::new(String::new()),
        abertos: RwSignal::new(Vec::new()),
        menu: RwSignal::new(None),
        aliviando: RwSignal::new(None),
        arrasta: RwSignal::new(None),
        alvo: RwSignal::new(None),
    };
    let dados = carregar::<Semana>(move || match e.de.get() {
        Some(d) => format!("/api/semana?de={d}"),
        None => "/api/semana".into(),
    });
    Effect::new(move |_| guardar_no_endereco(e.de.get().as_deref()));
    let andar = move |dias: i64| {
        let base = e.de.get_untracked().or_else(|| dados.valor.with_untracked(|d| d.as_ref().map(|d| d.de.clone())));
        if let Some(base) = base {
            e.de.set(Some(texto::somar_dias(&base, dias)));
        }
    };

    view! {
        <main class="semana">
            <h1 class="tela">"Week"</h1>
            <div class="acoes controles">
                <button type="button" on:click=move |_| andar(-7)>"Previous"</button>
                <button type="button" on:click=move |_| e.de.set(None)>"Today"</button>
                <button type="button" on:click=move |_| andar(7)>"Next"</button>
                <select aria-label="Area" on:change=move |ev| e.area.set(event_target_value(&ev))>
                    <option value="">"All areas"</option>
                    {area::opcoes()}
                </select>
            </div>
            {avisos()}
            {dados.mostrar(move |s| dias(e, s))}
            {blocos(e, dados)}
            {proximas(e, dados)}
        </main>
    }
}

/// Rotina que falhou e conversa parada. Se não der para ler, não mostra nada.
fn avisos() -> impl IntoView {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Alerta {
        job_name: String,
    }
    #[derive(Deserialize)]
    struct Rotinas {
        alertas: Vec<Alerta>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Conversas {
        contagem_aberta_parada: u64,
    }
    let rotinas = RwSignal::new(None::<String>);
    let conversas = RwSignal::new(None::<String>);
    spawn_local(async move {
        if let Ok(r) = pedidos::ler::<Rotinas>("/api/jobruns?nao-resolvidos=1").await {
            let ids: Vec<String> = r.alertas.into_iter().map(|a| a.job_name).collect();
            let _ = rotinas.try_set(linha_rotinas(&ids));
        }
    });
    spawn_local(async move {
        if let Ok(c) = pedidos::ler::<Conversas>("/api/sessoes?resumo=contagem").await {
            let _ = conversas.try_set(linha_conversas(c.contagem_aberta_parada));
        }
    });
    view! {
        {move || rotinas.get().map(|t| view! { <p class="recado">{t}</p> })}
        {move || conversas.get().map(|t| view! { <p class="recado"><a href="/sessoes">{t}</a></p> })}
    }
}

fn dias(e: Estado, s: Semana) -> impl IntoView {
    let janela: Vec<String> = s.dias.iter().map(|d| d.data.clone()).collect();
    let area = e.area.get();
    let (hoje, aliviar) = (s.hoje, s.aliviar);
    s.dias
        .into_iter()
        .map(|d| {
            let mudancas: Vec<Mudanca> = aliviar.iter().filter(|m| m.de == d.data).cloned().collect();
            bloco(e, d, mudancas, &janela, &hoje, &area)
        })
        .collect_view()
}

fn bloco(e: Estado, d: Dia, mudancas: Vec<Mudanca>, janela: &[String], hoje: &str, area: &str) -> impl IntoView + use<> {
    let data = StoredValue::new(d.data.clone());
    let hoje_v = StoredValue::new(hoje.to_string());
    let eh_hoje = d.data == hoje;
    let titulo = texto::dia_falado(&d.data, hoje);
    let tarefas = da_area(&d.tarefas, area);
    let prazos = da_area(&d.prazos, area);
    let (carga, cabe) = (d.carga_min as i64, d.capacidade_min as i64);
    let resumo = resumo_do_dia(tarefas.len(), carga);
    let excesso = acima(carga, cabe);
    let largura = format!("width:{}%", d.percentual.clamp(0.0, 100.0));
    let mostra = if eh_hoje { 5 } else { 3 };
    let resto = tarefas.len().saturating_sub(mostra);
    let vazio = tarefas.is_empty() && prazos.is_empty();
    let ja_passou = d.data.as_str() < hoje;
    let aberto = move || e.abertos.with(|a| data.with_value(|d| a.contains(d)));
    let cartoes = tarefas
        .into_iter()
        .enumerate()
        .map(|(i, t)| cartao(e, t, &d.data, janela, hoje, (i >= mostra).then_some(data)))
        .collect_view();
    let pergunta = StoredValue::new(mudancas);
    let tem_o_que_mudar = pergunta.with_value(|m| !m.is_empty());

    let sobre = move |ev: ev::DragEvent| {
        let vale = e.arrasta.with_untracked(|a| {
            a.as_ref().is_some_and(|a| data.with_value(|d| hoje_v.with_value(|h| pode_receber(&a.de, d, h))))
        });
        if vale {
            ev.prevent_default();
            if e.alvo.with_untracked(|x| data.with_value(|d| x.as_ref() != Some(d))) {
                e.alvo.set(Some(data.get_value()));
            }
        }
    };
    let saiu = move |ev: ev::DragEvent| {
        // Passar de um filho para outro também dispara: só vale ao sair do bloco.
        let bloco = ev.current_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        let para = ev.related_target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
        let dentro = bloco.is_some_and(|b| b.contains(para.as_ref()));
        if !dentro && e.alvo.with_untracked(|x| data.with_value(|d| x.as_ref() == Some(d))) {
            e.alvo.set(None);
        }
    };
    let soltou = move |ev: ev::DragEvent| {
        ev.prevent_default();
        e.alvo.set(None);
        let Some(a) = e.arrasta.get_untracked() else { return };
        e.arrasta.set(None);
        let (destino, hoje) = (data.get_value(), hoje_v.get_value());
        if pode_receber(&a.de, &destino, &hoje) {
            e.mover(a.id, &a.titulo, Some(destino), &hoje);
        }
    };

    view! {
        <section class="painel dia" class:hoje=eh_hoje
            class:alvo=move || e.alvo.with(|x| data.with_value(|d| x.as_ref() == Some(d)))
            on:dragover=sobre on:dragleave=saiu on:drop=soltou>
            <div class="lado">
                <h2>{titulo}</h2>
                <p>{resumo}</p>
                <div class="barra" class:cheia=excesso.is_some() aria-hidden="true"><div style=largura></div></div>
                {excesso.map(|frase| view! {
                    <p class="excesso">{frase}</p>
                    {(!ja_passou).then(|| if tem_o_que_mudar {
                        view! {
                            <button type="button" on:click=move |_| e.aliviando.set(Some(data.get_value()))>"Lighten the day"</button>
                        }.into_any()
                    } else {
                        view! { <p class="miudo">"Nothing here changes day by itself."</p> }.into_any()
                    })}
                })}
            </div>
            <div class="conteudo">
                {move || {
                    let aqui = e.aliviando.with(|x| data.with_value(|d| x.as_ref() == Some(d)));
                    (aqui && tem_o_que_mudar).then(|| proposta(e, pergunta.get_value(), hoje_v.get_value()))
                }}
                <ul class="grade">{cartoes}</ul>
                {(resto > 0).then(|| view! {
                    <button type="button" class="mais" aria-expanded=move || aberto().to_string()
                        on:click=move |_| e.abertos.update(|a| {
                            let d = data.get_value();
                            if a.contains(&d) { a.retain(|x| *x != d) } else { a.push(d) }
                        })>
                        {move || if aberto() { "Show less".to_string() } else { format!("{resto} more") }}
                    </button>
                })}
                {prazos.into_iter().map(|t| {
                    let marcada = t.planned_for.as_deref().map(|p| nome_no_meio(p, hoje)).unwrap_or_default();
                    let id = t.id.clone();
                    view! {
                        <p class="vence">
                            <strong>"Due on this day: "</strong>
                            <button type="button" on:click=move |_| e.c.abrir_ficha(id.clone())>{t.title.clone()}</button>
                            <span>"Planned for " {marcada} "."</span>
                        </p>
                    }
                }).collect_view()}
                {vazio.then(|| view! { <p>"Nothing planned for this day."</p> })}
            </div>
        </section>
    }
}

fn proposta(e: Estado, mudancas: Vec<Mudanca>, hoje: String) -> impl IntoView {
    let linhas = mudancas
        .iter()
        .map(|m| {
            let (de, para) = (nome_no_meio(&m.de, &hoje), nome_no_meio(&m.para, &hoje));
            view! { <li><strong>{m.title.clone()}</strong>": from " {de} " to " {para}</li> }
        })
        .collect_view();
    let n = mudancas.len();
    let vao: Vec<(String, Option<String>)> = mudancas.into_iter().map(|m| (m.id, Some(m.para))).collect();
    view! {
        <div class="proposta">
            <p>"What would change:"</p>
            <ul>{linhas}</ul>
            <div class="acoes">
                <button type="button" class="forte" on:click=move |_| {
                    let frase = format!("Day lightened: {} moved.", texto::contar(n, "task", "tasks"));
                    e.mudar_dias(vao.clone(), frase);
                }>"Confirm"</button>
                <button type="button" on:click=move |_| e.aliviando.set(None)>"Cancel"</button>
            </div>
        </div>
    }
}

/// O botão "Mudar dia" e o menu que abre no lugar. Escape fecha.
fn mudar_dia(e: Estado, chave: String, id: String, titulo: String, opcoes: Vec<(Option<String>, String)>, hoje: String) -> impl IntoView {
    let chave = StoredValue::new(chave);
    let dados = StoredValue::new((id, titulo, opcoes, hoje));
    let botao = NodeRef::<html::Button>::new();
    let aberto = move || e.menu.with(|m| chave.with_value(|k| m.as_ref() == Some(k)));
    let aberto_agora = move || e.menu.with_untracked(|m| chave.with_value(|k| m.as_ref() == Some(k)));
    view! {
        <div class="mudar" on:keydown=move |ev| {
            if ev.key() == "Escape" && aberto_agora() {
                e.menu.set(None);
                if let Some(b) = botao.get_untracked() {
                    let _ = b.focus();
                }
            }
        }>
            <button type="button" node_ref=botao aria-expanded=move || aberto().to_string()
                on:click=move |_| e.menu.set((!aberto_agora()).then(|| chave.get_value()))>"Change day"</button>
            {move || aberto().then(|| {
                let (id, titulo, opcoes, hoje) = dados.get_value();
                view! {
                    <div class="opcoes" role="group" aria-label="To which day">
                        {opcoes.into_iter().map(|(dia, rotulo)| {
                            let (id, titulo, hoje) = (id.clone(), titulo.clone(), hoje.clone());
                            view! {
                                <button type="button" on:click=move |_| e.mover(id.clone(), &titulo, dia.clone(), &hoje)>
                                    {rotulo}
                                </button>
                            }
                        }).collect_view()}
                    </div>
                }
            })}
        </div>
    }
}

/// `escondido`: o dia do bloco, se este cartão só aparece depois de "Mais N".
fn cartao(e: Estado, t: Tarefa, dia: &str, janela: &[String], hoje: &str, escondido: Option<StoredValue<String>>) -> impl IntoView + use<> {
    let (assunto, acao) = texto::dividir(&t.title);
    let prazo = t.deadline.as_deref().filter(|d| !d.is_empty()).map(|d| {
        texto::prazo(Some(d), t.deadline_time.as_deref(), hoje)
    });
    let hora = t.planned_time.as_deref().filter(|h| !h.is_empty()).map(|h| format!("At {}", texto::hora(h)));
    let move_de_dia = !t.externo && !t.repete();
    let arrasto = Arrasto { id: t.id.clone(), titulo: t.title.clone(), de: dia.to_string() };
    let topo = if t.externo {
        view! { <strong>{acao}</strong> }.into_any()
    } else {
        let id = t.id.clone();
        view! { <button type="button" class="titulo" on:click=move |_| e.c.abrir_ficha(id.clone())>{acao}</button> }.into_any()
    };
    let botoes = (!t.externo).then(|| {
        let feita = t.clone();
        let dia_feito = dia.to_string();
        let mudar = move_de_dia.then(|| {
            let opcoes = destinos(janela, hoje, Some(dia), t.planned_for.is_some());
            mudar_dia(e, format!("{dia}:{}", t.id), t.id.clone(), t.title.clone(), opcoes, hoje.to_string())
        });
        view! {
            <div class="pe">
                <button type="button" on:click=move |_| e.feito(&feita, &dia_feito)>"Done"</button>
                {mudar}
            </div>
        }
    });
    let fora = move || {
        escondido.is_some_and(|d| !e.abertos.with(|a| d.with_value(|d| a.contains(d))))
    };
    view! {
        <li class:escondida=fora class:arrastavel=move_de_dia draggable=if move_de_dia { "true" } else { "false" }
            on:dragstart=move |ev: ev::DragEvent| {
                if !move_de_dia {
                    return;
                }
                // O Firefox só começa o arrasto com algum dado.
                levar_texto(&ev, &arrasto.titulo);
                e.arrasta.set(Some(arrasto.clone()));
            }
            on:dragend=move |_| {
                e.arrasta.set(None);
                e.alvo.set(None);
            }>
            {topo}
            {assunto.map(|a| view! { <span>{a}</span> })}
            <span>{area::etiqueta(&t.workspace)}</span>
            {prazo.map(|p| view! { <strong>{p}</strong> })}
            {hora.map(|h| view! { <span>{h}</span> })}
            {(t.status == "waiting").then(|| view! { <span class="miudo">"Waiting"</span> })}
            {t.externo.then(|| view! { <span class="miudo">"external calendar"</span> })}
            {botoes}
        </li>
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Qual {
    Atrasadas,
    SemData,
    Esperando,
}

/// Os três blocos recolhidos. O `<details>` não é refeito ao recarregar, para não fechar sozinho.
fn blocos(e: Estado, dados: Dados<Semana>) -> impl IntoView {
    let um = move |qual: Qual, nome: &'static str, nada: &'static str| {
        let lista = Memo::new(move |_| {
            let area = e.area.get();
            dados.valor.with(|s| {
                s.as_ref().map_or_else(Vec::new, |s| {
                    let de_qual = match qual {
                        Qual::Atrasadas => &s.atrasadas,
                        Qual::SemData => &s.sem_data,
                        Qual::Esperando => &s.esperando,
                    };
                    da_area(de_qual, &area)
                })
            })
        });
        let datas = Memo::new(move |_| {
            dados.valor.with(|s| {
                s.as_ref().map_or_else(Default::default, |s| {
                    (s.hoje.clone(), s.dias.iter().map(|d| d.data.clone()).collect::<Vec<_>>())
                })
            })
        });
        view! {
            // Nunca `fora`: é a cortina do menu, fixa e do tamanho da tela.
            <details class="painel semana-resto">
                <summary>{move || format!("{nome} ({})", lista.with(Vec::len))}</summary>
                {(qual == Qual::Atrasadas).then(|| view! {
                    {move || (!lista.with(Vec::is_empty)).then(|| view! {
                        <button type="button" on:click=move |_| {
                            let hoje = datas.get_untracked().0;
                            let vao: Vec<(String, Option<String>)> =
                                lista.get_untracked().into_iter().map(|t| (t.id, Some(hoje.clone()))).collect();
                            let n = texto::contar(vao.len(), "task moved", "tasks moved");
                            e.mudar_dias(vao, format!("{n} to today."));
                        }>"Bring all to today"</button>
                    })}
                })}
                {move || {
                    let (hoje, janela) = datas.get();
                    let itens = lista.get();
                    if itens.is_empty() {
                        view! { <p>{nada}</p> }.into_any()
                    } else {
                        let linhas = itens.into_iter().map(|t| linha(e, qual, t, &janela, &hoje)).collect_view();
                        view! { <ul>{linhas}</ul> }.into_any()
                    }
                }}
            </details>
        }
    };
    view! {
        {um(Qual::Atrasadas, "Overdue", "Nothing overdue.")}
        {um(Qual::SemData, "No date", "Every task has a date.")}
        {um(Qual::Esperando, "Waiting", "Nothing waiting.")}
    }
}

fn linha(e: Estado, qual: Qual, t: Tarefa, janela: &[String], hoje: &str) -> impl IntoView + use<> {
    let (assunto, acao) = texto::dividir(&t.title);
    let prazo = t.deadline.as_deref().filter(|d| !d.is_empty()).map(|d| {
        texto::prazo(Some(d), t.deadline_time.as_deref(), hoje)
    });
    let marcada = t.planned_for.as_deref().filter(|d| !d.is_empty()).map(|d| format!("Planned for {}", texto::dia(d)));
    let id = t.id.clone();
    let mudar = (qual != Qual::Esperando).then(|| {
        let opcoes = destinos(janela, hoje, None, t.planned_for.is_some());
        mudar_dia(e, format!("fora:{}", t.id), t.id.clone(), t.title.clone(), opcoes, hoje.to_string())
    });
    view! {
        <li>
            <button type="button" class="titulo" on:click=move |_| e.c.abrir_ficha(id.clone())>{acao}</button>
            {assunto.map(|a| view! { <span>{a}</span> })}
            {area::etiqueta(&t.workspace)}
            {prazo.map(|p| view! { <strong>{p}</strong> })}
            {marcada.map(|m| view! { <span>{m}</span> })}
            {mudar}
        </li>
    }
}

/// `Terça, 30 min over what fits; Quinta, 1h`.
fn dias_acima(v: &[Excesso]) -> String {
    let um = |x: &Excesso| {
        let nome = texto::dia_da_semana(&x.data).map_or("", |n| texto::SEMANA[n]);
        format!("{nome} {}: {}", texto::dia(&x.data), texto::duracao(x.min))
    };
    match v {
        [] => "No day is over what fits.".into(),
        v => format!("Over what fits: {}.", v.iter().map(um).collect::<Vec<_>>().join("; ")),
    }
}

/// Recolhido no fim, como os outros blocos; o `<details>` não é refeito ao recarregar.
fn proximas(e: Estado, dados: Dados<Semana>) -> impl IntoView {
    let semanas = Memo::new(move |_| dados.valor.with(|s| s.as_ref().map_or_else(Vec::new, |s| s.horizonte.clone())));
    let linha = move |s: Adiante| {
        view! {
            <li>
                <a class="semana-link" href=format!("/semana?de={}", s.de)>{texto::dia(&s.de)} " a " {texto::dia(&s.ate)}</a>
                <span>{texto::duracao(s.carga_min)} " planned"</span>
                <span>{dias_acima(&s.acima)}</span>
                {s.fatais.into_iter().map(|f| view! {
                    <p class="semana-fatal">
                        <strong>"Hard deadline on " {texto::dia(&f.data)} ": "</strong>
                        <button type="button" on:click=move |_| e.c.abrir_ficha(f.id.clone())>{f.title}</button>
                    </p>
                }).collect_view()}
            </li>
        }
    };
    view! {
        <details class="painel semana-resto">
            <summary>"Next weeks"</summary>
            <ul>{move || semanas.get().into_iter().map(linha).collect_view()}</ul>
        </details>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-28"; // segunda

    fn janela(de: &str) -> Vec<String> {
        (0..7).map(|n| texto::somar_dias(de, n)).collect()
    }

    #[test]
    fn para_onde_pode_ir() {
        let v = destinos(&janela(HOJE), HOJE, Some(HOJE), true);
        assert_eq!(v.len(), 7, "seis dias e Sem data");
        assert_eq!(v[0], (Some("2026-12-29".into()), "Tomorrow".into()));
        assert_eq!(v[6], (None, "No date".into()));
        assert_eq!(destinos(&janela(HOJE), HOJE, None, false).len(), 7, "de fora da semana: os sete dias");
        let passada = destinos(&janela("2026-12-14"), HOJE, Some("2026-12-14"), false);
        assert_eq!(passada, [(Some(HOJE.into()), "Today".into())], "semana passada: só dá para trazer para hoje");
    }

    #[test]
    fn onde_da_para_soltar() {
        assert!(pode_receber(HOJE, "2026-12-30", HOJE));
        assert!(!pode_receber(HOJE, HOJE, HOJE), "mesmo dia não faz nada");
        assert!(!pode_receber(HOJE, "2026-12-27", HOJE), "dia que passou não");
    }

    #[test]
    fn frases() {
        assert_eq!(resumo_do_dia(17, 660), "17 tasks, 11h");
        assert_eq!(acima(720, 480).as_deref(), Some("4h over what fits"));
        assert_eq!(acima(30, -60).as_deref(), Some("30 min over what fits"));
        assert_eq!(acima(480, 480), None);
        assert_eq!(nome_no_meio("2026-12-29", HOJE), "tomorrow");
        assert_eq!(nome_no_meio("2026-12-31", HOJE), "Thursday, Dec 31");
    }

    #[test]
    fn linha_das_proximas() {
        assert_eq!(dias_acima(&[]), "No day is over what fits.");
        let x = |data: &str, min| Excesso { data: data.into(), min };
        assert_eq!(
            dias_acima(&[x("2026-12-29", 30), x("2026-12-31", 60)]),
            "Over what fits: Tuesday Dec 29: 30 min; Thursday Dec 31: 1h."
        );
    }

    #[test]
    fn avisos_discretos() {
        assert_eq!(linha_rotinas(&[]), None);
        assert_eq!(linha_rotinas(&["digest".into()]).unwrap(), "An automatic routine failed: daily summary.");
        assert_eq!(
            linha_rotinas(&["despejo-voz".into(), "nova".into()]).unwrap(),
            "2 automatic routines failed: voice notes, nova."
        );
        assert_eq!(linha_conversas(0), None);
        assert_eq!(linha_conversas(3).unwrap(), "3 Claude conversations open and idle");
    }

    #[test]
    fn semana_no_endereco() {
        assert_eq!(de_do_endereco("?de=2027-01-04").as_deref(), Some("2027-01-04"));
        assert_eq!(de_do_endereco("?x=1&de=2027-01-04").as_deref(), Some("2027-01-04"));
        for ruim in ["", "?de=", "?de=ontem", "?de=2027-1-4"] {
            assert_eq!(de_do_endereco(ruim), None, "{ruim}");
        }
    }

    #[test]
    fn filtro_de_area() {
        let t = |area: &str| Tarefa { workspace: area.into(), ..Default::default() };
        let lista = [t("financas"), t("pessoal")];
        assert_eq!(da_area(&lista, "").len(), 2);
        assert_eq!(da_area(&lista, "financas").len(), 1);
    }
}
