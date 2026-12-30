//! Acompanhamento de uma rodada em que o Claude executa várias tarefas. O que espera o usuário vem
//! primeiro, e dali ele responde: Ok, Não agora, Vetar ou uma nota. A resposta fica guardada até o
//! Claude ler. O Ok daqui não autoriza enviar nada para fora (decisão D1 do plano).
//!
//! O quadro se refaz a cada 4 s. Os cartões são chaveados pelo item e o que está aberto fica num
//! sinal: a recarga não fecha nada nem tira o foco.

use std::collections::HashSet;
use std::time::Duration;

use super::sessoes::{Abertas, gaveta, ha, relogio};
use crate::comum::prelude::*;

/// Na ordem da tela: coluna do servidor e nome. `outros` recebe a coluna que a tela não conhece.
const SECOES: [(&str, &str); 10] = [
    ("pacote", "Waiting for your ok"),
    ("so_dono", "Only you"),
    ("rodando", "Running"),
    ("verificando", "Checking"),
    ("fila", "Queue"),
    ("triagem", "Triage"),
    ("aguardando", "Waiting"),
    ("bloqueado", "Blocked"),
    ("feito", "Done"),
    ("outros", "Others"),
];

const SEM_SINAL_MS: i64 = 10 * 60_000;

const AVISO_DO_OK: &str = "This Ok does not allow sending anything out (email, delivery, publication, push or deploy). To send, Claude asks for your confirmation in its own window.";

/// Como cada resposta aparece na tela.
fn nome_resposta(tipo: &str) -> &'static str {
    match tipo {
        "ok" => "Ok",
        "nao" => "Not now",
        "vetar" => "Veto",
        "nota" => "Note",
        _ => "Reply",
    }
}

/// `POST /api/orquestrador/acoes`. Os campos `*Vista` são o que está na tela: o servidor recusa se
/// o item já mudou.
fn pedido_resposta(rodada: &str, i: &Item, tipo: &str, texto: Option<String>) -> Pedido {
    Pedido::post(
        "/api/orquestrador/acoes",
        json!({
            "rodadaId": rodada, "itemId": i.id, "tipo": tipo, "texto": texto,
            "acaoVista": i.acao, "arquivoVisto": i.arquivo, "decisaoVista": i.decisao,
        }),
    )
}

/// Desfazer é recolher a resposta antes de o Claude ler; se ele já leu, o servidor avisa.
fn pedido_cancelar(id: &str) -> Pedido {
    Pedido::post(format!("/api/orquestrador/acoes/{id}/lida"), json!({ "resultado": "cancelled by you" }))
}

fn secao_de(coluna: &str) -> &'static str {
    SECOES.iter().find(|(id, _)| *id == coluna).map_or("outros", |s| s.0)
}

fn nome_secao(coluna: &str) -> &'static str {
    let id = secao_de(coluna);
    SECOES.iter().find(|s| s.0 == id).map_or("Others", |s| s.1)
}

fn sem_itens(com: &[&str]) -> Option<String> {
    let vazias: Vec<&str> =
        SECOES.iter().filter(|(id, _)| *id != "outros" && !com.contains(id)).map(|s| s.1).collect();
    (!vazias.is_empty()).then(|| format!("No items in: {}.", vazias.join(", ")))
}

fn nome_grupo(grupo: &str) -> &'static str {
    match grupo {
        "1" => "Group 1",
        "2" => "Group 2",
        "3" => "Group 3",
        "no_dia" => "On day",
        "fora" => "Outside the plan",
        _ => "Other group",
    }
}

fn nome_fase(fase: &str) -> &'static str {
    match fase {
        "triagem" => "Triage",
        "executando" => "Executing",
        "conduzindo" => "Leading",
        "fechada" => "Closed",
        _ => "Unknown phase",
    }
}

/// A frase do prazo e se é urgente, contra o dia de hoje em São Paulo.
fn prazo(deadline: &str, agora: i64) -> (String, bool) {
    let data = deadline.get(..10).unwrap_or(deadline);
    let hoje = texto::dia_sp(agora);
    (texto::prazo(Some(data), None, &hoje), data <= hoje.as_str())
}

fn sem_sinal(fase: &str, atualizada_em: &str, agora: i64) -> bool {
    fase != "fechada" && texto::ms_iso(atualizada_em).is_some_and(|m| agora - m > SEM_SINAL_MS)
}

fn ferramenta(nome: &str) -> &'static str {
    match nome {
        "Bash" | "PowerShell" => "running a command",
        "Read" => "reading a file",
        "Edit" | "Write" => "writing a file",
        "Grep" | "Glob" => "procurando",
        "Agent" | "Task" => "calling a subagent",
        "WebSearch" | "WebFetch" => "searching the internet",
        _ => "using a tool",
    }
}

fn atividade(a: &Atividade, agora: i64) -> String {
    let mut r = match a.estado.as_str() {
        "ativo" => "Active.",
        "ocioso" => "Quiet for a short while.",
        "parado" => "Stopped.",
        _ => "Unknown status.",
    }
    .to_string();
    if let Some(f) = &a.ultima_ferramenta {
        let quando = a.ultima_ferramenta_em.as_deref().unwrap_or(&a.ultima_atividade_em);
        let quando = texto::ms_iso(quando).map_or(String::new(), |m| format!(", {}", ha(agora, m)));
        r.push_str(&format!(" Last step: {}{quando}.", ferramenta(f)));
    }
    if let Some(n) = a.ferramentas {
        r.push_str(&format!(" {}.", texto::contar(n, "action", "actions")));
    }
    if let Some(ms) = a.duracao_ms {
        r.push_str(&format!(" Took {}.", texto::duracao((ms + 30_000) / 60_000)));
    }
    r
}

/// O valor de `rodada` em `?a=1&rodada=x`; vazio é a mais recente.
fn rodada_do_endereco(busca: &str) -> String {
    let pares = busca.trim_start_matches('?').split('&');
    pares.filter_map(|p| p.split_once('=')).find(|(k, _)| *k == "rodada").map_or(String::new(), |p| p.1.into())
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Atividade {
    agente_id: String,
    descricao: Option<String>,
    modelo: Option<String>,
    estado: String,
    ultima_atividade_em: String,
    ultima_ferramenta: Option<String>,
    ultima_ferramenta_em: Option<String>,
    duracao_ms: Option<i64>,
    ferramentas: Option<usize>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Item {
    id: String,
    task_id: Option<String>,
    titulo: String,
    grupo: String,
    coluna: String,
    onda: Option<i64>,
    agente: Option<String>,
    modelo: Option<String>,
    passo: Option<String>,
    arquivo: Option<String>,
    acao: Option<String>,
    decisao: Option<String>,
    hora_marcada: Option<String>,
    coluna_desde: String,
    deadline: Option<String>,
    source_path: Option<String>,
    atividade: Option<Atividade>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Rodada {
    id: String,
    dia: String,
    fase: String,
    onda_atual: i64,
    atualizada_em: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Evento {
    id: String,
    item_id: Option<String>,
    texto: String,
    criado_em: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Resposta {
    id: String,
    item_id: Option<String>,
    tipo: String,
    texto: Option<String>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Espera {
    desde: String,
}

#[derive(Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Quadro {
    rodada: Option<Rodada>,
    itens: Vec<Item>,
    eventos_recentes: Vec<Evento>,
    /// Ok, veto ou nota do usuário que o Claude ainda não leu.
    #[serde(default)]
    acoes_pendentes: Vec<Resposta>,
    #[serde(default)]
    subagentes_sem_card: Vec<Atividade>,
    aguardando_aprovacao: Option<Espera>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Rodadas {
    rodadas: Vec<Rodada>,
}

#[derive(Clone, Copy)]
struct Pagina {
    c: Central,
    /// Só o quadro da rodada escolhida: o da anterior não vale enquanto o novo não chega.
    quadro: Memo<Option<Quadro>>,
    agora: RwSignal<i64>,
    abertas: Abertas,
}

fn enviar(p: Pagina, pedido: Pedido, frase: &'static str, depois: impl FnOnce() + 'static) {
    p.c.agir(pedido, move |r| {
        depois();
        let volta = r["acao"]["id"].as_str().map(pedido_cancelar);
        p.c.avisar(frase, volta.into_iter().collect());
    });
}

/// Os botões de resposta do cartão. Some em rodada fechada.
fn respostas(p: Pagina, i: Memo<Item>) -> impl IntoView {
    let rodada = Memo::new(move |_| {
        p.quadro.with(|q| {
            let r = q.as_ref()?.rodada.as_ref()?;
            (r.fase != "fechada").then(|| r.id.clone())
        })
    });
    let aberta = Memo::new(move |_| rodada.with(Option::is_some));
    let responder = move |tipo: &'static str, frase: &'static str| {
        let Some(r) = rodada.get_untracked() else { return };
        enviar(p, i.with_untracked(|i| pedido_resposta(&r, i, tipo, None)), frase, || {});
    };
    let pendentes = move || {
        let id = i.with(|i| i.id.clone());
        p.quadro.with(|q| {
            q.iter()
                .flat_map(|q| &q.acoes_pendentes)
                .filter(|a| a.item_id.as_ref() == Some(&id))
                .map(|a| {
                    let nota = a.texto.as_ref().map(|t| format!(": {t}"));
                    view! {
                        <p class="orq-enviado">
                            "Sent to Claude, not read yet: " <strong>{nome_resposta(&a.tipo)}</strong> {nota}
                        </p>
                    }
                })
                .collect_view()
        })
    };
    let no_pacote = Memo::new(move |_| i.with(|i| i.coluna == "pacote"));
    let decidiu = Memo::new(move |_| i.with(|i| i.decisao.as_deref().is_some_and(|d| !d.is_empty())));
    let sem_acao = move || i.with(|i| i.acao.as_deref().is_none_or(str::is_empty));
    // O sinal fica fora do que se refaz a cada leitura: a recarga não apaga o que está sendo digitado.
    let nota = RwSignal::new(String::new());
    let mandar_nota = move || {
        let Some(r) = rodada.get_untracked() else { return };
        let t = nota.get_untracked().trim().to_string();
        if !t.is_empty() {
            let pedido = i.with_untracked(|i| pedido_resposta(&r, i, "nota", Some(t)));
            enviar(p, pedido, "Note sent.", move || nota.set(String::new()));
        }
    };
    let campo = i.with_untracked(|i| format!("orq-nota-{}", i.id));
    view! {
        {pendentes}
        <Show when=move || aberta.get()>
            <Show when=move || no_pacote.get()>
                <p class="orq-texto">
                    <strong>"What will be done: "</strong>
                    {move || i.with(|i| i.acao.clone()).filter(|v| !v.is_empty()).unwrap_or_else(|| "Claude has not described it yet, so Ok is off.".into())}
                </p>
                {move || i.with(|i| i.arquivo.clone()).filter(|v| !v.is_empty())
                    .map(|v| view! { <p class="orq-texto"><strong>"File: "</strong>{v}</p> })}
                <p class="miudo">{AVISO_DO_OK}</p>
                <div class="acoes">
                    <button type="button" disabled=sem_acao
                        on:click=move |_| responder("ok", "Ok sent. It does not allow sending anything out.")>
                        "Ok"
                    </button>
                    <button type="button" on:click=move |_| responder("nao", "Reply sent: not now.")>"Not now"</button>
                </div>
            </Show>
            <Show when=move || decidiu.get()>
                <p class="orq-texto">
                    <strong>"I decided for you: "</strong>{move || i.with(|i| i.decisao.clone())}
                </p>
                <div class="acoes">
                    <button type="button" on:click=move |_| responder("vetar", "Veto sent.")>"Veto"</button>
                </div>
            </Show>
            <form class="orq-nota acoes" on:submit=move |ev| {
                ev.prevent_default();
                mandar_nota();
            }>
                <label for=campo.clone()>"Note to Claude"</label>
                <input id=campo.clone() type="text" maxlength="500" autocomplete="off"
                    prop:value=move || nota.get()
                    on:input=move |ev| nota.set(event_target_value(&ev))/>
                <button type="submit">"Send note"</button>
            </form>
        </Show>
    }
}

fn cartao(p: Pagina, id: String) -> impl IntoView {
    let chave = id.clone();
    let i = Memo::new(move |_| {
        p.quadro.with(|q| q.as_ref().and_then(|q| q.itens.iter().find(|i| i.id == chave)).cloned()).unwrap_or_default()
    });
    let tarefa = Memo::new(move |_| i.with(|i| i.task_id.clone().filter(|t| !t.is_empty())));
    let pasta = Memo::new(move |_| i.with(|i| i.source_path.as_deref().is_some_and(|s| !s.is_empty())));
    let botoes = move |id: String| {
        let (claude, explorar, ficha) = (id.clone(), id.clone(), id);
        let abrir = move |pedido: Pedido, frase: &'static str| p.c.agir(pedido, move |_| p.c.avisar(frase, vec![]));
        view! {
            <div class="acoes">
                {pasta.get().then(|| view! {
                    <button type="button" on:click=move |_| abrir(Pedido::abrir_pasta(&explorar), "Opening the folder.")>
                        {icone(ICONE_PASTA)} "Open the folder"
                    </button>
                })}
                <button type="button" on:click=move |_| abrir(Pedido::abrir_claude(&claude), "Opening Claude.")>
                    {icone(ICONE_CLAUDE)} "Continue in Claude"
                </button>
                <button type="button" on:click=move |_| p.c.abrir_ficha(ficha.clone())>"See the task"</button>
            </div>
        }
    };
    let eventos = Memo::new(move |_| {
        let id = i.with(|i| i.id.clone());
        p.quadro.with(|q| {
            q.iter().flat_map(|q| &q.eventos_recentes).filter(|e| e.item_id.as_ref() == Some(&id)).cloned().collect::<Vec<_>>()
        })
    });
    let trecho = move |rotulo: &'static str, valor: fn(&Item) -> Option<String>| {
        move || i.with(valor).filter(|v| !v.is_empty()).map(|v| view! {
            <p class="orq-texto"><strong>{rotulo} ": "</strong>{v}</p>
        })
    };
    let detalhe = view! {
        {trecho("Action", |i| i.acao.clone())}
        {trecho("Decision", |i| i.decisao.clone())}
        {trecho("File", |i| i.arquivo.clone())}
        <h4>"Timeline"</h4>
        {move || eventos.with(|v| v.is_empty()).then(|| view! { <p class="miudo">"No recent records."</p> })}
        <ul class="orq-tempo">
            <For each=move || eventos.get() key=|e| e.id.clone() children=|e| view! {
                <li><span class="miudo">{texto::quando(&e.criado_em)}</span> " " {e.texto}</li>
            }/>
        </ul>
    };
    let etiquetas = move || {
        i.with(|i| {
            let onda = i.onda.map(|o| format!(", wave {o}"));
            view! {
                <span class="miudo">{nome_secao(&i.coluna)} ", " {nome_grupo(&i.grupo)} {onda}</span>
                {i.decisao.as_deref().is_some_and(|d| !d.is_empty())
                    .then(|| view! { <strong class="orq-selo">"I decided for you"</strong> })}
                {i.hora_marcada.as_deref().filter(|h| !h.is_empty())
                    .map(|h| view! { <span class="orq-selo">"Planned for " {texto::hora(h)}</span> })}
                {i.deadline.as_deref().filter(|d| !d.is_empty()).map(|d| {
                    let (frase, urgente) = prazo(d, p.agora.get());
                    view! { <span class="orq-selo" class:falta=urgente>{urgente.then_some("Urgent: ")} {frase}</span> }
                })}
            }
        })
    };
    view! {
        <li class="orq-cartao">
            <h3>{move || i.with(|i| i.titulo.clone())}</h3>
            <p class="orq-linha">{etiquetas}</p>
            {move || i.with(|i| {
                let quem: Vec<&str> = [&i.agente, &i.modelo].into_iter().flatten().map(String::as_str).filter(|x| !x.is_empty()).collect();
                (!quem.is_empty()).then(|| view! { <p class="miudo">"Who is doing it: " {quem.join(", ")}</p> })
            })}
            {move || i.with(|i| i.passo.clone()).filter(|x| !x.is_empty()).map(|x| view! { <p>"Step: " {x}</p> })}
            {move || i.with(|i| i.atividade.as_ref().map(|a| atividade(a, p.agora.get())))
                .map(|a| view! { <p class="miudo">{a}</p> })}
            <p class="miudo">{move || i.with(|i| {
                texto::ms_iso(&i.coluna_desde).map(|m| format!("Entered this step {}.", ha(p.agora.get(), m)))
            })}</p>
            {respostas(p, i)}
            {move || tarefa.get().map(botoes)}
            {gaveta(p.abertas, id, "orq-detalhe", "See details", detalhe)}
        </li>
    }
}

fn secao(p: Pagina, coluna: &'static str, nome: &'static str) -> impl IntoView {
    let ids = Memo::new(move |_| {
        p.quadro.with(|q| {
            let itens = q.iter().flat_map(|q| &q.itens);
            itens.filter(|i| secao_de(&i.coluna) == coluna).map(|i| i.id.clone()).collect::<Vec<_>>()
        })
    });
    let tem = Memo::new(move |_| ids.with(|v| !v.is_empty()));
    let titulo = move || format!("{nome} ({})", ids.with(Vec::len));
    let lista = move || {
        view! {
            <ul class="orq-lista">
                <For each=move || ids.get() key=|id| id.clone() children=move |id| cartao(p, id)/>
            </ul>
        }
    };
    view! {
        <Show when=move || tem.get()>
            {if coluna == "feito" {
                gaveta(p.abertas, "feito".into(), "painel", titulo, lista()).into_any()
            } else {
                view! { <section class=format!("orq-{coluna}")><h2>{titulo}</h2>{lista()}</section> }.into_any()
            }}
        </Show>
    }
}

fn avisos(p: Pagina) -> impl IntoView {
    let precisa = Memo::new(move |_| {
        p.quadro.with(|q| q.iter().flat_map(|q| &q.itens).filter(|i| matches!(i.coluna.as_str(), "pacote" | "so_dono")).count())
    });
    let sem_card = Memo::new(move |_| p.quadro.with(|q| q.as_ref().map(|q| q.subagentes_sem_card.clone()).unwrap_or_default()));
    view! {
        <p class="orq-precisa">
            {move || match precisa.get() {
                0 => view! { <span>"Needs you: 0"</span> }.into_any(),
                n => view! { <a href="#orq-precisa">"Needs you: " {n}</a> }.into_any(),
            }}
        </p>
        <p class="miudo">{move || p.quadro.with(|q| q.as_ref().and_then(|q| q.rodada.as_ref()).map(|r| {
            let quando = texto::ms_iso(&r.atualizada_em).map_or(String::new(), |m| format!(" Updated {}.", ha(p.agora.get(), m)));
            format!("Phase: {}, wave {}.{quando}", nome_fase(&r.fase), r.onda_atual)
        }))}</p>
        {move || p.quadro.with(|q| {
            let q = q.as_ref()?;
            let r = q.rodada.as_ref()?;
            let agora = p.agora.get();
            sem_sinal(&r.fase, &r.atualizada_em, agora).then(|| {
                let desde = texto::ms_iso(&r.atualizada_em).map_or(String::new(), |m| ha(agora, m));
                view! { <p class="orq-alerta">"Attention: no signal from Claude. The last one was " {desde} "."</p> }
            })
        })}
        {move || p.quadro.with(|q| q.as_ref().and_then(|q| q.aguardando_aprovacao.as_ref()).map(|a| a.desde.clone()))
            .map(|d| {
                let desde = texto::ms_iso(&d).map_or(String::new(), |m| format!(" {}", ha(p.agora.get(), m)));
                view! { <p class="orq-alerta">"Claude is waiting for your approval" {desde} "."</p> }
            })}
        {move || {
            let n = p.quadro.with(|q| q.as_ref().map_or(0, |q| q.acoes_pendentes.len()));
            (n > 0).then(|| view! {
                <p class="miudo">{texto::contar(n, "reply of yours has not been read yet", "replies of yours have not been read yet")} " by Claude."</p>
            })
        }}
        {move || sem_card.with(|v| (!v.is_empty()).then(|| view! {
            <section class="painel">
                <h2>"Subagents without a card (" {v.len()} ")"</h2>
                <ul class="orq-tempo">
                    {v.iter().map(|a| {
                        let nome = a.descricao.clone().unwrap_or_else(|| a.agente_id.clone());
                        let modelo = a.modelo.as_ref().map(|m| format!(" ({m})"));
                        view! { <li><strong>{nome}</strong>{modelo} <br/> <span class="miudo">{atividade(a, p.agora.get())}</span></li> }
                    }).collect_view()}
                </ul>
            </section>
        }))}
    }
}

/// Guarda a rodada escolhida no endereço, sem recarregar a página.
fn no_endereco(rodada: &str) {
    let lugar = window().location().pathname().unwrap_or_default();
    let url = if rodada.is_empty() {
        lugar
    } else {
        format!("{lugar}?rodada={}", String::from(js_sys::encode_uri_component(rodada)))
    };
    if let Ok(h) = window().history() {
        let _ = h.replace_state_with_url(&wasm_bindgen::JsValue::NULL, "", Some(&url));
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let inicial = window().location().search().unwrap_or_default();
    let escolhida = RwSignal::new(rodada_do_endereco(&inicial));
    let cada = Duration::from_secs(4);
    let dados = carregar_a_cada::<Quadro>(cada, move || match escolhida.get().as_str() {
        "" => "/api/orquestrador".into(),
        r => format!("/api/orquestrador?rodada={}", String::from(js_sys::encode_uri_component(r))),
    })
    .valor;
    let rodadas = carregar_a_cada::<Rodadas>(cada, || "/api/orquestrador/rodadas".into()).valor;
    let quadro = Memo::new(move |_| {
        let e = escolhida.get();
        dados.with(|q| q.clone().filter(|q| e.is_empty() || q.rodada.as_ref().is_some_and(|r| r.id == e)))
    });
    let p = Pagina { c, quadro, agora: relogio(), abertas: RwSignal::new(HashSet::new()) };
    // `None` = carregando; `Some(false)` = ainda não houve rodada.
    let ha_rodada = Memo::new(move |_| quadro.with(|q| q.as_ref().map(|q| q.rodada.is_some())));
    let lista = Memo::new(move |_| rodadas.with(|r| r.as_ref().map(|r| r.rodadas.clone()).unwrap_or_default()));
    let vazias = move || {
        quadro.with(|q| {
            let com: Vec<&str> = q.iter().flat_map(|q| &q.itens).map(|i| secao_de(&i.coluna)).collect();
            sem_itens(&com)
        })
    };
    let seletor = Memo::new(move |_| lista.with(|l| l.len() > 1) || !escolhida.get().is_empty());
    view! {
        <h1 class="tela">"Orchestrator"</h1>
        <Show when=move || seletor.get()>
            <label class="orq-seletor">"Round: "
                <select on:change=move |ev| {
                    let v = event_target_value(&ev);
                    no_endereco(&v);
                    escolhida.set(v);
                }>
                    <option value="" prop:selected=move || escolhida.with(String::is_empty)>"Most recent"</option>
                    <For each=move || lista.get() key=|r| (r.id.clone(), r.fase.clone()) children=move |r| {
                        let id = r.id.clone();
                        view! {
                            <option value=r.id prop:selected=move || escolhida.with(|e| *e == id)>
                                {texto::dia(&r.dia)} ", " {nome_fase(&r.fase)}
                            </option>
                        }
                    }/>
                </select>
            </label>
        </Show>
        {move || match ha_rodada.get() {
            None => c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> }).into_any(),
            Some(false) => view! { <p class="espera">"No round yet."</p> }.into_any(),
            Some(true) => ().into_any(),
        }}
        <Show when=move || ha_rodada.get() == Some(true)>
            <main class="orq">
                {avisos(p)}
                <div id="orq-precisa" class="orq-bloco">
                    {SECOES[..2].iter().map(|(id, nome)| secao(p, id, nome)).collect_view()}
                </div>
                {SECOES[2..].iter().map(|(id, nome)| secao(p, id, nome)).collect_view()}
                <p class="miudo">{vazias}</p>
            </main>
        </Show>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn ordem_das_secoes() {
        let ids: Vec<&str> = SECOES.iter().map(|s| s.0).collect();
        assert_eq!(ids, ["pacote", "so_dono", "rodando", "verificando", "fila", "triagem", "aguardando", "bloqueado", "feito", "outros"]);
        assert_eq!((secao_de("rodando"), secao_de("coluna_nova")), ("rodando", "outros"));
        assert_eq!(nome_secao("so_dono"), "Only you");
    }

    #[test]
    fn vazios_numa_linha() {
        assert_eq!(
            sem_itens(&["pacote", "rodando", "fila", "triagem", "aguardando", "bloqueado", "so_dono", "verificando"]),
            Some("No items in: Done.".into())
        );
        assert!(sem_itens(&[]).unwrap().starts_with("No items in: Waiting for your ok, Only you, "));
        assert!(!sem_itens(&[]).unwrap().contains("Others"));
    }

    #[test]
    fn prazo_na_data_de_sao_paulo() {
        // 29/12 às 01h UTC ainda é 28/12 em São Paulo.
        let agora = texto::ms_iso("2026-12-29T01:00:00Z").unwrap();
        assert_eq!(prazo("2026-12-28", agora), ("Due today".into(), true));
        assert_eq!(prazo("2026-12-29", agora), ("Due Dec 29".into(), false));
        assert_eq!(prazo("2026-12-26T00:00:00.000Z", agora), ("Due Dec 26 (overdue)".into(), true));
    }

    #[test]
    fn sem_sinal_depois_de_dez_minutos() {
        let t = texto::ms_iso("2026-12-28T12:00:00Z").unwrap();
        let em = "2026-12-28T12:00:00.000Z";
        assert!(!sem_sinal("executando", em, t + 10 * 60_000));
        assert!(sem_sinal("executando", em, t + 11 * 60_000));
        assert!(!sem_sinal("fechada", em, t + 3_600_000));
    }

    #[test]
    fn atividade_em_portugues() {
        let agora = texto::ms_iso("2026-12-28T12:05:00Z").unwrap();
        let mut a = Atividade {
            estado: "ativo".into(),
            ultima_atividade_em: "2026-12-28T12:04:00Z".into(),
            ultima_ferramenta: Some("Read".into()),
            ferramentas: Some(1),
            duracao_ms: Some(180_000),
            ..Default::default()
        };
        assert_eq!(atividade(&a, agora), "Active. Last step: reading a file, 1 min ago. 1 action. Took 3 min.");
        a = Atividade { estado: "estranho".into(), ..Default::default() };
        assert_eq!(atividade(&a, agora), "Unknown status.");
    }

    #[test]
    fn a_resposta_leva_o_que_estava_na_tela() {
        let i = Item { id: "i1".into(), acao: Some("fazer x".into()), ..Default::default() };
        let p = pedido_resposta("r1", &i, "ok", None);
        assert_eq!((p.metodo, p.caminho.as_str()), ("POST", "/api/orquestrador/acoes"));
        assert_eq!(
            p.corpo,
            json!({"rodadaId": "r1", "itemId": "i1", "tipo": "ok", "texto": null,
                "acaoVista": "fazer x", "arquivoVisto": null, "decisaoVista": null})
        );
        assert_eq!(pedido_cancelar("a1").caminho, "/api/orquestrador/acoes/a1/lida");
        assert_eq!(["ok", "nao", "vetar", "nota"].map(nome_resposta), ["Ok", "Not now", "Veto", "Note"]);
        assert!(AVISO_DO_OK.contains("does not allow sending"));
    }

    #[test]
    fn nomes_e_endereco() {
        assert_eq!(["1", "no_dia", "fora", "9"].map(nome_grupo), ["Group 1", "On day", "Outside the plan", "Other group"]);
        assert_eq!([nome_fase("executando"), nome_fase("x")], ["Executing", "Unknown phase"]);
        assert_eq!(rodada_do_endereco("?a=1&rodada=ck9"), "ck9");
        assert_eq!(rodada_do_endereco(""), "");
    }
}
