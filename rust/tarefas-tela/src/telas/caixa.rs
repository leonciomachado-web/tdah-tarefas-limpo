//! A caixa de entrada: o que foi anotado e ainda não virou nada, uma coisa de cada vez.
//! Teclado: T (virar tarefa), C (o Claude organiza), D (depois), X (descartar).

use leptos::html::{H1, H2, Input};
use leptos::ev;

use crate::comum::anotar::{Campo, tecla_solta};
use crate::comum::prelude::*;
use crate::comum::rapida;

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(default)]
struct Sugestao {
    titulo: String,
    area: Option<String>,
    dia: Option<String>,
    prazo: Option<String>,
    minutos: Option<i64>,
}

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Captura {
    id: String,
    texto: String,
    origem: String,
    estado: String,
    criada_em: String,
    sugestao: Sugestao,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Lista {
    capturas: Vec<Captura>,
}

#[derive(Clone, PartialEq, Debug, Default)]
struct Form {
    titulo: String,
    area: String,
    dia: String,
    prazo: String,
    data_minha: bool,
    passo: String,
    minutos: Option<i64>,
    /// Texto de e-mail: `#`, `!`, `@` e `~` são só texto, não atalhos.
    simples: bool,
}

impl Form {
    /// Já preenchido com a escrita rápida do texto e, no que ela não diz, com a sugestão.
    fn de(c: &Captura, hoje: &str) -> Form {
        let s = &c.sugestao;
        let simples = c.origem == "email";
        let r = if simples { rapida::Rapida::default() } else { rapida::ler(c.texto.lines().next().unwrap_or_default(), hoje) };
        Form {
            titulo: if simples { s.titulo.clone() } else { rapida::ler(&s.titulo, hoje).titulo },
            area: r.area.map(String::from).or_else(|| s.area.clone()).unwrap_or_default(),
            dia: r.dia.or_else(|| s.dia.clone()).unwrap_or_default(),
            prazo: r.prazo.or_else(|| s.prazo.clone()).unwrap_or_else(|| texto::somar_dias(hoje, 7)),
            data_minha: true,
            passo: String::new(),
            minutos: r.minutos.or(s.minutos),
            simples,
        }
    }

    /// O que for digitado no título (`#área !30/12 @tomorrow ~30m`) vale mais que o campo.
    fn com_rapida(&self, hoje: &str) -> Form {
        if self.simples {
            return self.clone();
        }
        let r = rapida::ler(&self.titulo, hoje);
        Form {
            titulo: r.titulo,
            area: r.area.map_or_else(|| self.area.clone(), String::from),
            dia: r.dia.unwrap_or_else(|| self.dia.clone()),
            prazo: r.prazo.unwrap_or_else(|| self.prazo.clone()),
            minutos: r.minutos.or(self.minutos),
            ..self.clone()
        }
    }

    fn falta(&self) -> Option<&'static str> {
        if self.titulo.trim().is_empty() {
            Some("Write the title.")
        } else if self.area.is_empty() {
            Some("Choose the area.")
        } else if self.prazo.is_empty() {
            Some("Choose the due date.")
        } else if !self.dia.is_empty() && self.dia > self.prazo {
            Some("The day is after the due date.")
        } else {
            None
        }
    }

    /// O corpo do `PATCH /api/capturas/{id}`. O texto original vai para o resumo.
    fn corpo(&self, original: &str) -> Value {
        let mut t = json!({
            "title": self.titulo.trim(),
            "workspace": self.area,
            "description": original,
            "deadline": self.prazo,
            "foco": { "prazoTipo": if self.data_minha { "meta" } else { "real" } },
        });
        if !self.dia.is_empty() {
            t["plannedFor"] = json!(self.dia);
        }
        if let Some(m) = self.minutos {
            t["estimateMin"] = json!(m);
        }
        if !self.passo.trim().is_empty() {
            t["foco"]["proximoPasso"] = json!(self.passo.trim());
        }
        json!({ "tarefa": t })
    }
}

fn semana_que_vem(hoje: &str) -> String {
    texto::somar_dias(hoje, texto::dia_da_semana(hoje).map_or(7, |n| 7 - n as i64))
}

fn de_onde(origem: &str) -> &'static str {
    match origem {
        "foco" => ", in focus mode",
        "celular" => ", from the phone",
        "voz" => ", by voice",
        "claude" => ", by Claude",
        "email" => ", from an email",
        _ => "",
    }
}

fn pedido(id: &str, corpo: Value) -> Pedido {
    Pedido::patch(format!("/api/capturas/{id}"), corpo)
}

#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    /// "Depois": só na memória desta janela.
    pulos: RwSignal<Vec<String>>,
    /// O formulário de virar tarefa está aberto?
    virando: RwSignal<bool>,
    /// Uma decisão trocou o cartão: o foco vai para a contagem nova.
    quer_foco: StoredValue<bool>,
    hoje: StoredValue<String>,
}

impl Estado {
    fn gravar(self, pedido: Pedido, aviso: String, volta: Vec<Pedido>) {
        self.c.agir(pedido, move |r| {
            self.quer_foco.set_value(true);
            self.c.avisar(aviso, volta);
            if let Some(a) = r["aviso"].as_str() {
                self.c.erro.set(Some(a.into()));
            }
        });
    }

    fn mudar(self, id: &str, estado: &str, aviso: &str) {
        let volta = vec![pedido(id, json!({ "estado": "aberta" }))];
        self.gravar(pedido(id, json!({ "estado": estado })), aviso.into(), volta);
    }

    fn depois(self, id: &str, quantas: usize) {
        if self.c.ocupado.get_untracked() {
            return;
        }
        if quantas == 1 {
            self.c.avisar("This is the only one in the inbox.", vec![]);
        } else {
            self.quer_foco.set_value(true);
            self.c.aviso.set(None);
            self.pulos.update(|p| texto::pular(p, id));
        }
    }

    fn virar(self) {
        self.virando.set(true);
    }
}

#[component]
pub fn Tela() -> impl IntoView {
    let c = Central::usar();
    let dados = carregar::<Lista>(|| "/api/capturas".into()).valor;
    let e = Estado {
        c,
        pulos: RwSignal::new(Vec::new()),
        virando: RwSignal::new(false),
        quer_foco: StoredValue::new(false),
        hoje: StoredValue::new(texto::dia_sp(js_sys::Date::now() as i64)),
    };
    let filtrar = move |estado: &'static str| {
        Memo::new(move |_| {
            dados.with(|d| {
                d.iter().flat_map(|d| &d.capturas).filter(|x| x.estado == estado).cloned().collect::<Vec<_>>()
            })
        })
    };
    let abertas = filtrar("aberta");
    let com_claude = filtrar("claude");
    let carregou = Memo::new(move |_| dados.with(Option::is_some));
    let quantas = Memo::new(move |_| abertas.with(Vec::len));
    // Só muda quando a da frente muda: recarregar em silêncio não apaga o que foi digitado.
    let atual = Memo::new(move |_| {
        abertas.with(|a| {
            let ids: Vec<&str> = a.iter().map(|x| x.id.as_str()).collect();
            e.pulos.with(|p| texto::ordenar(&ids, p, None)).first().map(|n| a[*n].id.clone())
        })
    });
    let titulo = NodeRef::<H1>::new();
    let contagem = NodeRef::<H2>::new();
    // Uma vez à vista, o campo fica: senão sumiria ao guardar a primeira anotação.
    let com_campo = RwSignal::new(false);
    Effect::new(move |_| {
        if carregou.get() && quantas.get() == 0 {
            com_campo.set(true);
        }
    });
    Effect::new(move |_| {
        atual.track();
        e.virando.set(false);
        if e.quer_foco.get_value() {
            e.quer_foco.set_value(false);
            request_animation_frame(move || {
                if let Some(h) = contagem.get_untracked() {
                    let _ = h.focus();
                } else if let Some(h) = titulo.get_untracked() {
                    let _ = h.focus();
                }
            });
        }
    });
    let teclas = window_event_listener(ev::keydown, move |ev| {
        let Some(id) = atual.get_untracked() else { return };
        if !tecla_solta(&ev) || e.virando.get_untracked() {
            return;
        }
        match ev.key().to_lowercase().as_str() {
            "t" => e.virar(),
            "c" => e.mudar(&id, "claude", "Left with Claude."),
            "d" => e.depois(&id, quantas.get_untracked()),
            "x" => e.mudar(&id, "descartada", "Discarded."),
            _ => return,
        }
        // Sem isto, a letra cairia no campo que acabou de abrir.
        ev.prevent_default();
    });
    on_cleanup(move || teclas.remove());
    let claude_aberto = RwSignal::new(false);

    view! {
        <h1 class="tela" tabindex="-1" node_ref=titulo>"Inbox"</h1>
        <Show
            when=move || carregou.get()
            fallback=move || c.erro.with(Option::is_none).then(|| view! { <p class="espera">"Loading..."</p> })
        >
            <main class="cx">
                {move || match atual.get() {
                    Some(id) => {
                        let item = abertas.with_untracked(|a| {
                            a.iter().enumerate().find(|(_, x)| x.id == id).map(|(n, x)| (n, x.clone()))
                        });
                        item.map(|(n, x)| cartao(e, x, n, quantas, contagem)).into_any()
                    }
                    None => view! { <p class="painel">"Nothing in the inbox."</p> }.into_any(),
                }}
                <Show when=move || com_campo.get()>
                    <div class="painel"><Campo/></div>
                </Show>
                <Show when=move || !com_claude.with(Vec::is_empty)>
                    <details class="painel cx-claude" open=claude_aberto.get_untracked()
                        on:toggle=move |ev| claude_aberto.set(event_target::<web_sys::HtmlDetailsElement>(&ev).open())>
                        <summary>{move || format!("With Claude ({})", com_claude.with(Vec::len))}</summary>
                        <ul>
                            <For each=move || com_claude.get() key=|x| x.id.clone() children=move |x| {
                                view! {
                                    <li>
                                        <span class="cx-texto">{x.texto}</span>
                                        <button type="button" on:click=move |_| {
                                            let volta = vec![pedido(&x.id, json!({ "estado": "claude" }))];
                                            e.gravar(pedido(&x.id, json!({ "estado": "aberta" })), "Back in the inbox.".into(), volta);
                                        }>"Bring back"</button>
                                    </li>
                                }
                            }/>
                        </ul>
                        <button type="button" class="forte" on:click=move |_| {
                            c.agir(Pedido::post("/api/abrir-claude", json!({ "pedido": "caixa" })), move |_| {
                                c.avisar("Claude is organizing. The proposals show up in Decide in a few minutes.", vec![]);
                            });
                        }>"Organize now"</button>
                    </details>
                </Show>
            </main>
        </Show>
    }
}

fn cartao(e: Estado, x: Captura, posicao: usize, quantas: Memo<usize>, contagem: NodeRef<H2>) -> impl IntoView {
    let quando = format!("Written on {}{}.", texto::quando(&x.criada_em), de_onde(&x.origem));
    let corpo_texto = x.texto.clone();
    let x = StoredValue::new(x);
    let id = move || x.with_value(|x| x.id.clone());
    view! {
        <section class="painel cx-cartao" aria-label="Current note">
            <h2 tabindex="-1" node_ref=contagem>{move || format!("{} of {}", (posicao + 1).min(quantas.get()), quantas.get())}</h2>
            <p class="miudo">{quando}</p>
            <p class="cx-texto">{corpo_texto}</p>
            <Show when=move || e.virando.get() fallback=move || view! {
                <div class="acoes">
                    <button type="button" class="forte" aria-keyshortcuts="T" on:click=move |_| e.virar()>"Make it a task"</button>
                    <button type="button" aria-keyshortcuts="C"
                        on:click=move |_| e.mudar(&id(), "claude", "Left with Claude.")>"Let Claude organize it"</button>
                    <button type="button" aria-keyshortcuts="D"
                        on:click=move |_| e.depois(&id(), quantas.get_untracked())>"Later"</button>
                    <button type="button" aria-keyshortcuts="X"
                        on:click=move |_| e.mudar(&id(), "descartada", "Discarded.")>"Discard"</button>
                </div>
                <p class="miudo">"Keyboard: T, C, D and X."</p>
            }>
                {move || x.with_value(|x| formulario(e, x))}
            </Show>
        </section>
    }
}

fn formulario(e: Estado, x: &Captura) -> impl IntoView + use<> {
    let c = e.c;
    let hoje = e.hoje;
    let f = RwSignal::new(hoje.with_value(|h| Form::de(x, h)));
    let falta = RwSignal::new(None::<&'static str>);
    let campo = NodeRef::<Input>::new();
    Effect::new(move |_| {
        if let Some(i) = campo.get() {
            request_animation_frame(move || {
                let _ = i.focus();
                i.select();
            });
        }
    });
    let id = x.id.clone();
    let original = x.texto.clone();
    let salvar = move |ev: ev::SubmitEvent| {
        ev.prevent_default();
        let v = f.with_untracked(|f| hoje.with_value(|h| f.com_rapida(h)));
        falta.set(v.falta());
        if falta.get_untracked().is_none() {
            let volta = vec![pedido(&id, json!({ "estado": "aberta" }))];
            e.gravar(pedido(&id, v.corpo(&original)), format!("It became a task: {}.", v.titulo), volta);
        }
    };
    let entendi = move || {
        hoje.with_value(|h| {
            let r = f.with(|f| if f.simples { rapida::Rapida::default() } else { rapida::ler(&f.titulo, h) });
            let mut v = Vec::new();
            v.extend(r.area.map(|a| format!("area {}", area::nome(a))));
            v.extend(r.dia.map(|d| format!("day {}", texto::dia_falado(&d, h))));
            v.extend(r.prazo.map(|d| format!("due {}", texto::dia_falado(&d, h))));
            v.extend(r.minutos.map(|m| format!("duration {}", texto::duracao(m))));
            (!v.is_empty()).then(|| view! { <small>"Understood: " {v.join(", ")} "."</small> })
        })
    };
    let dias = hoje.with_value(|h| {
        [("Today", h.clone()), ("Tomorrow", texto::somar_dias(h, 1)), ("Next week", semana_que_vem(h)), ("No day", String::new())]
    });
    view! {
        <form class="cx-form" on:submit=salvar on:keydown=move |ev| if ev.key() == "Escape" {
            ev.prevent_default();
            e.virando.set(false);
        }>
            <label>"Title"
                <input type="text" autocomplete="off" node_ref=campo prop:value=move || f.with(|f| f.titulo.clone())
                    on:input=move |ev| f.update(|f| f.titulo = event_target_value(&ev))/>
                {entendi}
            </label>
            <fieldset>
                <legend>"Area"</legend>
                <div class="acoes">
                    {area::AREAS.map(|(id, nome)| view! {
                        <button type="button" aria-pressed=move || f.with(|f| f.area == id).to_string()
                            on:click=move |_| f.update(|f| f.area = id.into())>{nome}</button>
                    }).collect_view()}
                </div>
            </fieldset>
            <fieldset>
                <legend>"Day"</legend>
                <div class="acoes">
                    {dias.map(|(nome, dia)| {
                        let marcado = dia.clone();
                        view! {
                            <button type="button" aria-pressed=move || f.with(|f| f.dia == marcado).to_string()
                                on:click=move |_| f.update(|f| f.dia = dia.clone())>{nome}</button>
                        }
                    }).collect_view()}
                </div>
            </fieldset>
            <label>"Due"
                <input type="date" prop:value=move || f.with(|f| f.prazo.clone())
                    on:input=move |ev| f.update(|f| f.prazo = event_target_value(&ev))/>
            </label>
            <label class="cx-marcar"><input type="checkbox" prop:checked=move || f.with(|f| f.data_minha)
                on:change=move |ev| f.update(|f| f.data_minha = event_target_checked(&ev))/>" It's my own date"</label>
            <label>"First step (if you like)"
                <input type="text" autocomplete="off" maxlength="280" prop:value=move || f.with(|f| f.passo.clone())
                    on:input=move |ev| f.update(|f| f.passo = event_target_value(&ev))/>
            </label>
            {move || falta.get().map(|m| view! { <p class="falta" role="alert">{m}</p> })}
            <div class="acoes">
                <button type="submit" class="forte" aria-busy=move || c.ocupado.get().to_string()>"Create task"</button>
                <button type="button" on:click=move |_| e.virando.set(false)>"Cancel"</button>
            </div>
        </form>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-28";

    fn captura(texto: &str, titulo: &str) -> Captura {
        let sugestao = Sugestao { titulo: titulo.into(), prazo: Some("2027-01-04".into()), ..Default::default() };
        Captura { texto: texto.into(), sugestao, ..Default::default() }
    }

    #[test]
    fn formulario_ja_preenchido() {
        let c = captura("Ligar para o contador !30/12 @tomorrow #musica\nsobre a guia", "Ligar para o contador !30/12 @tomorrow");
        let f = Form::de(&c, HOJE);
        assert_eq!(
            (f.titulo.as_str(), f.area.as_str(), f.dia.as_str(), f.prazo.as_str()),
            ("Ligar para o contador", "musica", "2026-12-29", "2026-12-30")
        );
        let f = Form::de(&captura("comprar pão", "comprar pão"), HOJE);
        assert_eq!((f.area.as_str(), f.prazo.as_str(), f.data_minha), ("", "2027-01-04", true));
        assert_eq!(f.falta(), Some("Choose the area."));
    }

    #[test]
    fn texto_de_email_nao_vira_atalho() {
        let mut c = captura("Responder: oferta #musica !30/12 (Loja)", "Responder: oferta #musica !30/12 (Loja)");
        c.origem = "email".into();
        let f = Form::de(&c, HOJE).com_rapida(HOJE);
        assert_eq!((f.titulo.as_str(), f.area.as_str(), f.prazo.as_str()), ("Responder: oferta #musica !30/12 (Loja)", "", "2027-01-04"));
    }

    #[test]
    fn corpo_da_tarefa() {
        let f = Form { titulo: " t #pessoal ~30m ".into(), prazo: "2027-01-04".into(), data_minha: true, ..Default::default() }
            .com_rapida(HOJE);
        assert_eq!(f.falta(), None);
        assert_eq!(f.corpo("original"), json!({"tarefa": {"title": "t", "workspace": "pessoal", "description": "original",
            "deadline": "2027-01-04", "estimateMin": 30, "foco": {"prazoTipo": "meta"}}}));
        let f = Form { dia: "2027-01-05".into(), data_minha: false, passo: " abrir ".into(), ..f };
        assert_eq!(f.falta(), Some("The day is after the due date."));
        assert_eq!(f.corpo("o")["tarefa"]["foco"], json!({"prazoTipo": "real", "proximoPasso": "abrir"}));
    }

    #[test]
    fn semana_que_vem_e_a_segunda() {
        assert_eq!(semana_que_vem(HOJE), "2027-01-04");
        assert_eq!(semana_que_vem("2027-01-03"), "2027-01-04");
    }
}
