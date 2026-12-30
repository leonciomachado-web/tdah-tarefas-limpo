//! As conversas do Claude Code ligadas às tarefas: primeiro as que esperam o usuário.
//!
//! A lista se refaz a cada 20 s. Cada cartão é chaveado pela conversa e só o texto dele muda, e o
//! que está aberto fica num sinal: a recarga não fecha nada nem tira o foco.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use crate::comum::prelude::*;

/// As gavetas (`<details>`) abertas, por nome.
pub(super) type Abertas = RwSignal<HashSet<String>>;

pub(super) fn gaveta<V: IntoView + 'static>(
    abertas: Abertas,
    chave: String,
    classe: &'static str,
    titulo: impl IntoView + 'static,
    dentro: V,
) -> impl IntoView {
    let (ler, gravar) = (chave.clone(), chave);
    view! {
        <details class=classe prop:open=move || abertas.with(|a| a.contains(&ler))
            on:toggle=move |ev| {
                let aberta = event_target::<web_sys::HtmlDetailsElement>(&ev).open();
                if abertas.with_untracked(|a| a.contains(&gravar)) != aberta {
                    abertas.update(|a| {
                        if aberta { a.insert(gravar.clone()); } else { a.remove(&gravar); }
                    });
                }
            }>
            <summary>{titulo}</summary>
            {dentro}
        </details>
    }
}

/// A hora de agora, atualizada a cada 30 s para o "há X min" andar sozinho.
pub(super) fn relogio() -> RwSignal<i64> {
    let ler = || js_sys::Date::now() as i64;
    let agora = RwSignal::new(ler());
    if let Ok(h) = set_interval_with_handle(move || agora.set(ler()), Duration::from_secs(30)) {
        on_cleanup(move || h.clear());
    }
    agora
}

/// `há 12 min`, a partir de dois instantes em milissegundos.
pub(super) fn ha(agora: i64, desde: i64) -> String {
    match (agora - desde) / 60_000 {
        ..=0 => "just now".into(),
        m @ 1..=1439 => format!("{} ago", texto::duracao(m)),
        m => format!("{} ago", texto::contar((m / 1440) as usize, "day", "days")),
    }
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(default)]
struct Aprovacao {
    desde: String,
    mensagem: Option<String>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Sessao {
    claude_session_id: String,
    origem_app: bool,
    task_id: Option<String>,
    titulo_janela: Option<String>,
    cwd: Option<String>,
    workspace: String,
    spawned_at: Option<String>,
    encerrada_em: Option<String>,
    estado: Option<String>,
    motivo: Option<String>,
    ressalva: Option<String>,
    aguardando_aprovacao: Option<Aprovacao>,
    ultimo_turno_em: Option<String>,
    turnos: Option<f64>,
    ultimo_turno_resumo: Option<String>,
    tokens: Option<f64>,
    tokens_subagentes: Option<f64>,
    custo_usd: Option<f64>,
    modelos_nao_tabelados: Vec<String>,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Uso {
    input: f64,
    output: f64,
    cache_read: f64,
    #[serde(rename = "cacheWrite5m")]
    cache_write_5m: f64,
    #[serde(rename = "cacheWrite1h")]
    cache_write_1h: f64,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Janela {
    tokens: f64,
    custo_usd: Option<f64>,
    modelos_nao_tabelados: Vec<String>,
    por_modelo: BTreeMap<String, Uso>,
    rotulo: String,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Janelas {
    cinco_horas: Janela,
    sete_dias: Janela,
    data_tabela_precos: String,
    #[serde(rename = "meta5hUsd")]
    meta_5h_usd: Option<f64>,
    #[serde(rename = "meta7dUsd")]
    meta_7d_usd: Option<f64>,
    #[serde(rename = "metaTokens5h")]
    meta_tokens_5h: Option<f64>,
    raiz_transcripts_acessivel: bool,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Anomalias {
    linhas_descartadas: f64,
    linhas_sem_chave: f64,
    arquivos_com_erro: f64,
    divergencias_session_id: f64,
    linhas_sem_quebra_de_cache: f64,
    tokens_cache_sem_quebra: f64,
}

#[derive(Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Diagnostico {
    identidade_erro: f64,
    identidade_rejeitada: f64,
    sem_spawn_pid_registrado: f64,
    reboot_invalidou_pid: f64,
    anomalias_transcript: Anomalias,
    raiz_transcripts_acessivel: bool,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Resposta {
    sessoes: Vec<Sessao>,
    diagnostico: Diagnostico,
    janelas: Janelas,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Tarefas {
    tasks: Vec<Tarefa>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grupo {
    Espera,
    Trabalhando,
    Resto,
}

/// Pedido de aprovação ou aberta e parada: espera o usuário. `aberta`: o Claude está trabalhando.
fn grupo(estado: Option<&str>, aguardando: bool) -> Grupo {
    match estado {
        _ if aguardando => Grupo::Espera,
        Some("aberta_parada") => Grupo::Espera,
        Some("aberta") => Grupo::Trabalhando,
        _ => Grupo::Resto,
    }
}

fn nome_estado(estado: Option<&str>) -> &'static str {
    match estado {
        Some("aberta") => "Open",
        Some("aberta_parada") => "Open and idle",
        Some("encerrada") => "Closed",
        Some("indeterminada") => "Can't tell whether it is open",
        _ => "Unknown status",
    }
}

fn ms(iso: &Option<String>) -> Option<i64> {
    iso.as_deref().and_then(texto::ms_iso)
}

/// A evidência do estado, em uma frase. Aprovação pendente e ressalva vencem o motivo.
fn frase(s: &Sessao, agora: i64) -> String {
    let quando = |iso: &Option<String>| ms(iso).map(|m| ha(agora, m));
    if let Some(a) = &s.aguardando_aprovacao {
        let desde = texto::ms_iso(&a.desde).map_or(String::new(), |m| format!(" {}", ha(agora, m)));
        return format!("Waiting for your approval{desde}.");
    }
    if s.ressalva.is_some() {
        return "It may be the same window after the conversation was cleared. The last signal is from before that.".into();
    }
    let com = |frase: &str, iso: &Option<String>| quando(iso).map(|q| format!("{frase} {q}."));
    match s.motivo.as_deref() {
        Some("encerrada_no_banco" | "identidade_rejeitada") => com("Closing was noticed", &s.encerrada_em),
        Some("sem_spawn_pid_registrado") => Some("The window was not recorded.".into()),
        Some("reboot_invalidou_pid") => Some("The computer restarted after it was opened.".into()),
        Some("identidade_falhou_ferramenta") => Some("The window could not be checked now.".into()),
        Some("identidade_confirmada_mtime_recente") => com("Answered", &s.ultimo_turno_em),
        Some("identidade_confirmada_mtime_ausente") => Some("Opened and has not answered yet.".into()),
        Some("identidade_confirmada_mtime_antigo") => com("Last answer", &s.ultimo_turno_em),
        _ => None,
    }
    .unwrap_or_else(|| "No information about what happened.".into())
}

/// `aberta há 2h` ou `durou 40 min`; `None` se falta dado.
fn idade(s: &Sessao, agora: i64) -> Option<String> {
    let abriu = ms(&s.spawned_at)?;
    let durou = |fim: i64| format!("lasted {}", texto::duracao(((fim - abriu) / 60_000).max(0)));
    match s.estado.as_deref() {
        Some("aberta" | "aberta_parada") => Some(format!("opened {}", ha(agora, abriu))),
        // O fim percebido é sempre depois do real: o último turno fica mais perto.
        Some("encerrada") => ms(&s.ultimo_turno_em).or_else(|| ms(&s.encerrada_em)).map(durou),
        _ => ms(&s.ultimo_turno_em).map(durou),
    }
}

/// Número inteiro com ponto de milhar.
fn milhar(n: f64) -> String {
    let d = format!("{:.0}", n.abs());
    let mut r = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            r.push(',');
        }
        r.push(c);
    }
    r
}

fn dinheiro(v: f64) -> String {
    let c = (v.abs() * 100.0).round() as i64;
    format!("US$ {}.{:02}", milhar((c / 100) as f64), c % 100)
}

fn percentual(valor: f64, meta: f64) -> i64 {
    if meta > 0.0 { (valor / meta * 100.0).round() as i64 } else { 0 }
}

/// O período que o servidor escreve, com datas `dd/mm` e sem o nome do fuso.
fn periodo(rotulo: &str) -> String {
    let sem_fuso = rotulo.split(" (fuso").next().unwrap_or_default();
    let sem_fuso = sem_fuso.replace("mais a hora em curso", "plus the current hour").replace("mais o dia em curso", "plus today");
    let palavras = sem_fuso.split(' ').map(|p| {
        if p == "as" {
            return "to".to_string();
        }
        let (data, virgula) = p.strip_suffix(',').map_or((p, ""), |d| (d, ","));
        if data.len() == 10 { format!("{}{virgula}", texto::dia(data)) } else { p.to_string() }
    });
    palavras.collect::<Vec<_>>().join(" ")
}

/// O título da tarefa; sem ela, o da janela.
fn titulo(tarefa: Option<&str>, janela: Option<&str>) -> String {
    tarefa
        .or_else(|| janela.map(|j| j.strip_prefix("Claude - ").unwrap_or(j)))
        .filter(|t| !t.is_empty())
        .unwrap_or("Conversation without a task")
        .into()
}

fn area_de(tarefa: Option<&str>, conversa: &str) -> AnyView {
    let id = tarefa.filter(|a| !a.is_empty()).unwrap_or(conversa);
    if area::AREAS.iter().any(|(a, _)| *a == id) {
        area::etiqueta(id).into_any()
    } else {
        view! { <span class="miudo">"Outside the areas"</span> }.into_any()
    }
}

fn custo(s: &Sessao) -> String {
    match s.custo_usd {
        Some(v) => dinheiro(v),
        None if !s.modelos_nao_tabelados.is_empty() => format!("no price for {}", s.modelos_nao_tabelados.join(", ")),
        None => "can't be estimated".into(),
    }
}

fn tokens(s: &Sessao) -> String {
    let Some(n) = s.tokens else { return "no data".into() };
    match s.tokens_subagentes.filter(|x| *x > 0.0) {
        Some(x) => format!("{} ({} in subagents)", milhar(n), milhar(x)),
        None => milhar(n),
    }
}

#[derive(Clone, Copy)]
struct Pagina {
    c: Central,
    dados: RwSignal<Option<Resposta>>,
    /// Id da tarefa: título e área.
    nomes: Memo<HashMap<String, (String, String)>>,
    agora: RwSignal<i64>,
    abertas: Abertas,
}

impl Pagina {
    /// Ids das conversas do aplicativo num grupo: aprovação pendente primeiro, depois a mais nova.
    fn ids(self, qual: Grupo) -> Memo<Vec<String>> {
        Memo::new(move |_| {
            self.dados.with(|d| {
                let mut v: Vec<&Sessao> = d
                    .iter()
                    .flat_map(|d| &d.sessoes)
                    .filter(|s| s.origem_app && grupo(s.estado.as_deref(), s.aguardando_aprovacao.is_some()) == qual)
                    .collect();
                v.sort_by_key(|s| (s.aguardando_aprovacao.is_none(), std::cmp::Reverse(ms(&s.spawned_at))));
                v.into_iter().map(|s| s.claude_session_id.clone()).collect()
            })
        })
    }

    fn sessao(self, id: String) -> Memo<Sessao> {
        Memo::new(move |_| {
            self.dados
                .with(|d| d.as_ref().and_then(|d| d.sessoes.iter().find(|s| s.claude_session_id == id)).cloned())
                .unwrap_or_default()
        })
    }

    fn lista(self, ids: Memo<Vec<String>>) -> impl IntoView {
        view! {
            <ul class="ses-lista">
                <For each=move || ids.get() key=|id| id.clone() children=move |id| cartao(self, id)/>
            </ul>
        }
    }
}

/// São centenas: só entram na página com a gaveta aberta, e de 30 em 30.
fn encerradas(t: Pagina, ids: Memo<Vec<String>>) -> impl IntoView {
    const PARTE: usize = 30;
    let quantas = RwSignal::new(PARTE);
    let aberta = Memo::new(move |_| t.abertas.with(|a| a.contains("resto")));
    let visiveis = Memo::new(move |_| {
        if aberta.get() { ids.with(|v| v.iter().take(quantas.get()).cloned().collect()) } else { Vec::new() }
    });
    let faltam = move || if aberta.get() { ids.with(Vec::len).saturating_sub(quantas.get()) } else { 0 };
    view! {
        {t.lista(visiveis)}
        {move || (faltam() > 0).then(|| view! {
            <button type="button" on:click=move |_| quantas.update(|q| *q += PARTE)>
                "Show more (remaining: " {faltam()} ")"
            </button>
        })}
    }
}

fn cartao(t: Pagina, id: String) -> impl IntoView {
    let s = t.sessao(id.clone());
    let tarefa = Memo::new(move |_| s.with(|s| s.task_id.clone()));
    let nome = Memo::new(move |_| {
        let id = tarefa.get();
        t.nomes.with(|n| id.and_then(|id| n.get(&id).cloned()))
    });
    let botoes = move |id: String| {
        let (claude, pasta, ficha) = (id.clone(), id.clone(), id);
        let abrir = move |pedido: Pedido, frase: &'static str| t.c.agir(pedido, move |_| t.c.avisar(frase, vec![]));
        view! {
            <div class="acoes">
                <button type="button" class="forte" on:click=move |_| abrir(Pedido::abrir_claude(&claude), "Opening Claude.")>
                    {icone(ICONE_CLAUDE)} "Continue in Claude"
                </button>
                <button type="button" on:click=move |_| abrir(Pedido::abrir_pasta(&pasta), "Opening the folder.")>
                    {icone(ICONE_PASTA)} "Open the folder"
                </button>
                <button type="button" on:click=move |_| t.c.abrir_ficha(ficha.clone())>"See the task"</button>
            </div>
        }
    };
    let dado = move |rotulo: &'static str, valor: fn(&Sessao) -> String| {
        view! { <dt>{rotulo}</dt><dd>{move || s.with(valor)}</dd> }
    };
    let detalhe = view! {
        <dl>
            {dado("Last turn", |s| s.ultimo_turno_resumo.clone().unwrap_or_else(|| "no turn recorded".into()))}
            {dado("Turns", |s| s.turnos.map_or("no data".into(), milhar))}
            {dado("Tokens", tokens)}
            {dado("Estimated cost", custo)}
            {dado("Folder", |s| s.cwd.clone().unwrap_or_else(|| "no data".into()))}
        </dl>
        {move || s.with(|s| s.aguardando_aprovacao.as_ref().and_then(|a| a.mensagem.clone()))
            .map(|m| view! { <p class="miudo">"Approval request: " {m}</p> })}
    };
    view! {
        <li class="ses-cartao">
            <p class="ses-topo">
                {move || s.with(|s| nome.with(|n| area_de(n.as_ref().map(|n| n.1.as_str()), &s.workspace)))}
                <span class="miudo">{move || s.with(|s| {
                    let estado = nome_estado(s.estado.as_deref());
                    idade(s, t.agora.get()).map_or(estado.to_string(), |i| format!("{estado}, {i}"))
                })}</span>
            </p>
            <h3>{move || s.with(|s| nome.with(|n| titulo(n.as_ref().map(|n| n.0.as_str()), s.titulo_janela.as_deref())))}</h3>
            <p class="ses-frase">{move || s.with(|s| frase(s, t.agora.get()))}</p>
            {move || tarefa.get().map(botoes)}
            {gaveta(t.abertas, id, "ses-detalhe", "Details", detalhe)}
        </li>
    }
}

fn medidor(valor: f64, meta: Option<f64>, como: fn(f64) -> String) -> AnyView {
    let Some(meta) = meta.filter(|m| *m > 0.0) else {
        return view! { <p class="miudo">"No target set."</p> }.into_any();
    };
    let p = percentual(valor, meta);
    let largura = format!("width:{}%", p.clamp(0, 100));
    view! {
        <div class="barra" class:cheia={p > 100} aria-hidden="true"><div style=largura></div></div>
        <p class="miudo">{p} "% of the target of " {como(meta)} {(p > 100).then_some(". Over the target.")}</p>
    }
    .into_any()
}

fn janela(nome: &'static str, j: &Janela, legivel: bool, meta_usd: Option<f64>, meta_tokens: Option<Option<f64>>) -> impl IntoView + use<> {
    let corpo = if !legivel {
        view! { <p class="falta">"No data now: this computer's conversations could not be read."</p> }.into_any()
    } else {
        view! {
            <p class="ses-numero">{j.custo_usd.map_or("Cost not estimated".into(), dinheiro)}</p>
            {j.custo_usd.map(|v| medidor(v, meta_usd, dinheiro))}
            <p>{milhar(j.tokens)} " tokens"</p>
            {meta_tokens.map(|m| medidor(j.tokens, m, |v| format!("{} tokens", milhar(v))))}
        }
        .into_any()
    };
    view! { <div><h3>{nome}</h3><p class="miudo">{periodo(&j.rotulo)}</p>{corpo}</div> }
}

fn modelos(nome: &'static str, j: &Janela) -> impl IntoView + use<> {
    let mut v: Vec<(String, f64)> = j
        .por_modelo
        .iter()
        .map(|(m, u)| (m.clone(), u.input + u.output + u.cache_read + u.cache_write_5m + u.cache_write_1h))
        .collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    view! {
        <h4>{nome}</h4>
        <ul class="ses-modelos">
            {v.into_iter().map(|(m, n)| view! { <li><span>{m}</span><span>{milhar(n)} " tokens"</span></li> }).collect_view()}
        </ul>
        {(!j.modelos_nao_tabelados.is_empty()).then(|| view! {
            <p class="miudo">"No price in the table: " {j.modelos_nao_tabelados.join(", ")}</p>
        })}
    }
}

fn consumo(t: Pagina) -> impl IntoView {
    let j = Memo::new(move |_| t.dados.with(|d| d.as_ref().map(|d| d.janelas.clone()).unwrap_or_default()));
    let detalhe = view! {
        {move || j.with(|j| view! {
            {modelos("Last 5 hours", &j.cinco_horas)}
            {modelos("Last 7 days", &j.sete_dias)}
            <p class="miudo">"Reference prices from " {data_br(&j.data_tabela_precos)} "."</p>
        })}
        <p class="miudo">"The cost in dollars is always an estimate, never a charge."</p>
        <p class="miudo">"The total is partial: only this computer's conversations are included. Conversations on the web, on another computer or in another account are left out."</p>
    };
    view! {
        <section class="painel ses-consumo">
            <h2>"Usage"</h2>
            {move || j.with(|j| {
                let ok = j.raiz_transcripts_acessivel;
                view! {
                    <div class="ses-janelas">
                        {janela("Last 5 hours", &j.cinco_horas, ok, j.meta_5h_usd, Some(j.meta_tokens_5h))}
                        {janela("Last 7 days", &j.sete_dias, ok, j.meta_7d_usd, None)}
                    </div>
                }
            })}
            {gaveta(t.abertas, "modelos".into(), "", "By model, and caveats", detalhe)}
        </section>
    }
}

/// `2026-12-23` vira `23/12/2026`.
fn data_br(d: &str) -> String {
    d.split('-').rev().collect::<Vec<_>>().join("/")
}

fn fora(t: Pagina) -> impl IntoView {
    let ids = Memo::new(move |_| {
        t.dados.with(|d| {
            let mut v: Vec<&Sessao> = d.iter().flat_map(|d| &d.sessoes).filter(|s| !s.origem_app).collect();
            v.sort_by_key(|s| s.aguardando_aprovacao.is_none());
            v.into_iter().map(|s| s.claude_session_id.clone()).collect::<Vec<_>>()
        })
    });
    let esperando = Memo::new(move |_| {
        t.dados.with(|d| d.iter().flat_map(|d| &d.sessoes).filter(|s| !s.origem_app && s.aguardando_aprovacao.is_some()).count())
    });
    let linha = move |id: String| {
        let s = t.sessao(id);
        let campo = move |valor: fn(&Sessao) -> String| view! { <td>{move || s.with(valor)}</td> };
        view! {
            <tr>
                {campo(|s| s.cwd.clone().unwrap_or_else(|| "no data".into()))}
                <td>{move || s.with(|s| area_de(None, &s.workspace))}</td>
                <td>
                    {move || s.with(|s| {
                        let agora = t.agora.get();
                        let quando = match &s.aguardando_aprovacao {
                            Some(_) => frase(s, agora),
                            None => ms(&s.ultimo_turno_em).map_or(String::new(), |m| format!("Changed {}.", ha(agora, m))),
                        };
                        view! { <strong class:falta=s.aguardando_aprovacao.is_some()>{quando}</strong> }
                    })}
                    " " {move || s.with(|s| s.ultimo_turno_resumo.clone())}
                </td>
                {campo(|s| s.turnos.map_or("no data".into(), milhar))}
                {campo(tokens)}
                {campo(custo)}
            </tr>
        }
    };
    let titulo = move || {
        let n = esperando.get();
        let aviso = if n > 0 { format!(", {} approval", texto::contar(n, "is waiting for", "are waiting for")) } else { String::new() };
        format!("Conversations open outside the app ({}{aviso})", ids.with(Vec::len))
    };
    let dentro = view! {
        <p class="miudo">"Opened directly on the computer, with no linked task. They count in the usage above."</p>
        <div class="ses-rolagem" tabindex="0" role="region" aria-label="Conversations outside the app">
            <table>
                <thead><tr>
                    <th scope="col">"Folder"</th><th scope="col">"Area"</th><th scope="col">"Last turn"</th>
                    <th scope="col">"Turns"</th><th scope="col">"Tokens"</th><th scope="col">"Estimated cost"</th>
                </tr></thead>
                <tbody><For each=move || ids.get() key=|id| id.clone() children=linha/></tbody>
            </table>
        </div>
    };
    gaveta(t.abertas, "fora".into(), "painel", titulo, dentro)
}

fn tecnicos(t: Pagina) -> impl IntoView {
    let d = Memo::new(move |_| t.dados.with(|d| d.as_ref().map(|d| d.diagnostico.clone()).unwrap_or_default()));
    let contadores = move || {
        d.with(|d| {
            let a = &d.anomalias_transcript;
            [
                ("Conversation lines that could not be read", a.linhas_descartadas),
                ("Lines without identification", a.linhas_sem_chave),
                ("Files with a read error", a.arquivos_com_erro),
                ("Differences between the main conversation and a subagent", a.divergencias_session_id),
                ("Lines with cached memory not split by duration", a.linhas_sem_quebra_de_cache),
                ("Tokens in those lines (the cost may come out a little low)", a.tokens_cache_sem_quebra),
                ("Windows that could not be checked", d.identidade_erro),
                ("Windows that now belong to another program or were closed", d.identidade_rejeitada),
                ("Conversations without a recorded window", d.sem_spawn_pid_registrado),
                ("Conversations affected by a computer restart", d.reboot_invalidou_pid),
            ]
            .map(|(nome, n)| view! { <dt>{nome}</dt><dd>{milhar(n)}</dd> })
            .collect_view()
        })
    };
    let dentro = view! {
        <p>"Open: the window was checked and answered less than 30 minutes ago, or was just opened."</p>
        <p>"Open and idle: the window exists and has not answered for more than 30 minutes."</p>
        <p>"Can't tell: the window was not recorded, or the computer restarted."</p>
        <p>"Closed: the window was closed. The time is when the app noticed it."</p>
        <p>"Each conversation's tokens already include those of its subagents."</p>
        {move || (!d.with(|d| d.raiz_transcripts_acessivel))
            .then(|| view! { <p class="falta">"The conversations folder could not be read now."</p> })}
        <p>"Counters from the last reading. If any of them grows, it is worth checking:"</p>
        <dl>{contadores}</dl>
    };
    gaveta(t.abertas, "tecnicos".into(), "painel", "Technical details", dentro)
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar_a_cada::<Resposta>(Duration::from_secs(20), || "/api/sessoes".into()).valor;
    let tarefas = carregar::<Tarefas>(|| "/api/tasks".into()).valor;
    let nomes = Memo::new(move |_| {
        tarefas.with(|t| {
            t.iter().flat_map(|t| &t.tasks).map(|t| (t.id.clone(), (t.title.clone(), t.workspace.clone()))).collect()
        })
    });
    let t = Pagina { c, dados, nomes, agora: relogio(), abertas: RwSignal::new(HashSet::new()) };
    let carregou = Memo::new(move |_| dados.with(Option::is_some));
    let (espera, trabalhando, resto) = (t.ids(Grupo::Espera), t.ids(Grupo::Trabalhando), t.ids(Grupo::Resto));
    let vazio = move |ids: Memo<Vec<String>>, frase: &'static str| {
        move || ids.with(Vec::is_empty).then(|| view! { <p class="miudo">{frase}</p> })
    };
    view! {
        <h1 class="tela">"Sessions"</h1>
        <Show
            when=move || carregou.get()
            fallback=move || c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> })
        >
            <main class="ses">
                <section class="ses-espera">
                    <h2>"Waiting for you (" {move || espera.with(Vec::len)} ")"</h2>
                    {vazio(espera, "No conversation waiting for you.")}
                    {t.lista(espera)}
                </section>
                <section>
                    <h2>"Working now (" {move || trabalhando.with(Vec::len)} ")"</h2>
                    {vazio(trabalhando, "No conversation working now.")}
                    {t.lista(trabalhando)}
                </section>
                {gaveta(
                    t.abertas,
                    "resto".into(),
                    "painel",
                    move || format!("Closed and unconfirmed ({})", resto.with(Vec::len)),
                    encerradas(t, resto),
                )}
                {consumo(t)}
                {fora(t)}
                {tecnicos(t)}
            </main>
        </Show>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const AGORA: i64 = 1_798_510_310_000; // 2026-12-28, 23h11 UTC

    #[test]
    fn grupos() {
        assert_eq!(grupo(Some("aberta_parada"), false), Grupo::Espera);
        assert_eq!(grupo(Some("aberta"), true), Grupo::Espera);
        assert_eq!(grupo(None, true), Grupo::Espera);
        assert_eq!(grupo(Some("aberta"), false), Grupo::Trabalhando);
        for e in [Some("encerrada"), Some("indeterminada"), Some("novo_estado"), None] {
            assert_eq!(grupo(e, false), Grupo::Resto);
        }
        assert_eq!(
            [Some("aberta"), Some("aberta_parada"), Some("encerrada"), Some("indeterminada"), Some("xyz"), None].map(nome_estado),
            ["Open", "Open and idle", "Closed", "Can't tell whether it is open", "Unknown status", "Unknown status"]
        );
    }

    #[test]
    fn tempo_relativo() {
        let h = |min: i64| ha(AGORA, AGORA - min * 60_000);
        assert_eq!([0, 12, 65, 1439, 1440, 3000].map(h), ["just now", "12 min ago", "1h 05m ago", "23h 59m ago", "1 day ago", "2 days ago"]);
        assert_eq!(h(-5), "just now");
    }

    #[test]
    fn evidencia() {
        let s = |motivo: &str, turno: Option<i64>| Sessao {
            motivo: Some(motivo.into()),
            ultimo_turno_em: turno.map(|m| iso(AGORA - m * 60_000)),
            encerrada_em: Some(iso(AGORA - 3_600_000)),
            ..Default::default()
        };
        assert_eq!(frase(&s("identidade_confirmada_mtime_recente", Some(3)), AGORA), "Answered 3 min ago.");
        assert_eq!(frase(&s("identidade_confirmada_mtime_antigo", Some(45)), AGORA), "Last answer 45 min ago.");
        assert_eq!(frase(&s("identidade_confirmada_mtime_ausente", None), AGORA), "Opened and has not answered yet.");
        assert_eq!(frase(&s("encerrada_no_banco", None), AGORA), "Closing was noticed 1h ago.");
        assert_eq!(frase(&s("motivo_novo", None), AGORA), "No information about what happened.");
        let mut a = s("identidade_confirmada_mtime_antigo", Some(45));
        a.aguardando_aprovacao = Some(Aprovacao { desde: iso(AGORA - 120_000), mensagem: None });
        assert_eq!(frase(&a, AGORA), "Waiting for your approval 2 min ago.");
        a.aguardando_aprovacao = None;
        a.ressalva = Some("x".into());
        assert!(frase(&a, AGORA).starts_with("It may be the same window"), "a ressalva vence o motivo");
    }

    #[test]
    fn numeros() {
        assert_eq!([0.0, 999.0, 1000.0, 1_234_567.0].map(milhar), ["0", "999", "1,000", "1,234,567"]);
        assert_eq!(dinheiro(1234.5), "US$ 1,234.50");
        assert_eq!(dinheiro(0.0), "US$ 0.00");
        assert_eq!((percentual(50.0, 200.0), percentual(300.0, 200.0), percentual(1.0, 0.0)), (25, 150, 0));
    }

    #[test]
    fn periodo_sem_nome_interno() {
        assert_eq!(periodo("18:00 as 22:00, mais a hora em curso"), "18:00 to 22:00, plus the current hour");
        assert_eq!(
            periodo("2026-12-21 as 2026-12-27, mais o dia em curso (fuso America/Sao_Paulo)"),
            "Dec 21 to Dec 27, plus today"
        );
    }

    #[test]
    fn nome_do_cartao() {
        assert_eq!(titulo(Some("Casa: revisar"), Some("Claude - outro")), "Casa: revisar");
        assert_eq!(titulo(None, Some("Claude - outro")), "outro");
        assert_eq!(titulo(None, None), "Conversation without a task");
    }

    fn iso(ms: i64) -> String {
        chrono::DateTime::from_timestamp_millis(ms).unwrap().to_rfc3339()
    }
}
