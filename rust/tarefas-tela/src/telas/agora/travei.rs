//! "Travei": a pessoa diz o que está pegando, recebe um passo pequeno e começa por 5 minutos.
//!
//! Só abre por clique; nunca aparece sozinho. O motivo não é gravado em lugar nenhum. O passo fica
//! neste computador (`tarefas:travei`), e não como subtarefa: uma subtarefa faria a tarefa virar
//! "caso" em Métricas e sobraria na lista depois do Feito.

use leptos::html::Input;

use super::{Estado, Item, nome};
use crate::comum::moldura::{guardado, guardar};
use crate::comum::prelude::*;

const CHAVE: &str = "tarefas:travei";
const CINCO_MIN: i64 = 5 * 60 * 1000;

#[derive(Clone, Copy, PartialEq)]
enum Extra {
    Nada,
    Claude,
    Curta,
}

struct Motivo {
    nome: &'static str,
    conselho: &'static str,
    passo: &'static str,
    extra: Extra,
}

const MOTIVOS: [Motivo; 6] = [
    Motivo { nome: "It's too much", conselho: "Pick just one piece. The rest can wait.", passo: "Do only the first line", extra: Extra::Nada },
    Motivo { nome: "I don't know where to start", conselho: "The first move is enough, even if it feels silly.", passo: "Open the file and read only the title", extra: Extra::Claude },
    Motivo { nome: "I'm afraid of getting it wrong", conselho: "Make a bad draft. Nobody will see it.", passo: "Write a draft without fixing anything", extra: Extra::Nada },
    Motivo { nome: "I have no energy", conselho: "Take the easiest part, or a shorter task.", passo: "Open the file and leave it on the screen", extra: Extra::Curta },
    Motivo { nome: "It's boring", conselho: "Do just one part, with music, and stop.", passo: "Do one part with music", extra: Extra::Nada },
    Motivo { nome: "I can't say", conselho: "It's fine not to know. Look at it for a few minutes and see.", passo: "Open the folder and just look", extra: Extra::Nada },
];

/// O passo escolhido para a tarefa. Só existe um por vez, como o contador.
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct Passo {
    pub tarefa: String,
    pub texto: String,
    /// Hora da pergunta dos 5 minutos, em ms; 0 = já respondida.
    pub perguntar_em: i64,
}

impl Passo {
    fn em_texto(&self) -> String {
        json!({ "tarefa": self.tarefa, "texto": self.texto, "perguntar_em": self.perguntar_em }).to_string()
    }

    pub fn hora_de_perguntar(&self, tarefa: &str, agora: i64) -> bool {
        self.tarefa == tarefa && self.perguntar_em > 0 && agora >= self.perguntar_em
    }
}

pub fn ler() -> Option<Passo> {
    guardado(CHAVE).and_then(|s| serde_json::from_str(&s).ok())
}

pub fn agora_ms() -> i64 {
    js_sys::Date::now() as i64
}

/// A tarefa de menor duração, desde que seja menor que a da atual (ou que a atual não tenha).
fn mais_curta(lista: &[(String, Option<i64>)], atual: &str) -> Option<String> {
    let duracao = |m: &Option<i64>| m.filter(|m| *m > 0);
    let teto = lista.iter().find(|(id, _)| id == atual).and_then(|(_, m)| duracao(m));
    lista
        .iter()
        .filter(|(id, _)| id != atual)
        .filter_map(|(id, m)| duracao(m).map(|m| (m, id)))
        .filter(|(m, _)| teto.is_none_or(|t| *m < t))
        .min_by_key(|(m, _)| *m)
        .map(|(_, id)| id.clone())
}

impl Estado {
    fn trocar_trava(self, para: Option<(String, Option<usize>)>) {
        if !self.c.ocupado.get_untracked() {
            self.c.aviso.set(None);
            self.trava.set(para);
        }
    }

    pub fn travar(self, id: String) {
        self.trocar_trava(Some((id, None)));
    }

    fn guardar_passo(self, p: Option<Passo>) {
        guardar(CHAVE, &p.as_ref().map(Passo::em_texto).unwrap_or_default());
        self.passo.set(p);
    }

    /// A tarefa foi concluída, adiada ou parada: o passo dela perde o sentido.
    pub fn esquecer_passo(self, id: &str) {
        if self.passo.with_untracked(|p| p.as_ref().is_some_and(|p| p.tarefa == id)) {
            self.guardar_passo(None);
        }
    }

    fn comecar_cinco(self, id: String, texto: String) {
        self.agir(Pedido::post("/api/agora/comecar", json!({ "taskId": id })), move |e| {
            let agora = agora_ms();
            e.relogio.set(agora);
            e.guardar_passo(Some(Passo { tarefa: id, texto, perguntar_em: agora + CINCO_MIN }));
            e.trava.set(None);
        });
    }

    fn seguir(self) {
        let p = self.passo.get_untracked();
        self.guardar_passo(p.map(|p| Passo { perguntar_em: 0, ..p }));
    }

    fn parar(self, t: Item) {
        let corpo = json!({ "taskId": t.id });
        self.agir(Pedido::post("/api/agora/parar", corpo.clone()), move |e| {
            e.esquecer_passo(&t.id);
            e.pulos.update(|p| texto::pular(p, &t.id));
            e.soltar(&t.id);
            let frase = format!("You stopped on: {}. The time was recorded and it went to the end of the list.", nome(&t));
            e.avisar(frase, &t.id, vec![Pedido::post("/api/agora/comecar", corpo)]);
        });
    }

    fn uma_mais_curta(self, lista: &[(String, Option<i64>)], atual: &str) {
        match mais_curta(lista, atual) {
            Some(id) => {
                self.trocar_trava(None);
                self.puxar(id);
            }
            None => self.c.avisar("No other task for today has a shorter duration set.", vec![]),
        }
    }
}

/// O cartão no lugar da tarefa: primeiro os motivos, depois o passo.
pub fn cartao(e: Estado, t: Item, motivo: Option<usize>, lista: Memo<Vec<Item>>) -> AnyView {
    let (_, acao) = texto::dividir(&t.title);
    match motivo.and_then(|i| MOTIVOS.get(i)) {
        None => motivos(e, t.id, acao).into_any(),
        Some(m) => passo(e, t, acao, m, lista).into_any(),
    }
}

fn motivos(e: Estado, id: String, acao: String) -> impl IntoView {
    let id = StoredValue::new(id);
    let botoes = MOTIVOS.iter().enumerate().map(|(i, m)| view! {
        <button type="button" on:click=move |_| e.trocar_trava(Some((id.get_value(), Some(i))))>{m.nome}</button>
    }).collect_view();
    view! {
        <section class="cartao trava" aria-label="I'm stuck">
            <p class="de-que">{acao}</p>
            <h1 class="t2" tabindex="-1" node_ref=e.titulo>"What is in the way?"</h1>
            <p class="dica">"Pick the closest one."</p>
            <div class="motivos">{botoes}</div>
            <div class="botoes">
                <button type="button" class="leve" on:click=move |_| e.trocar_trava(None)>"Back to the task"</button>
            </div>
        </section>
    }
}

fn passo(e: Estado, t: Item, acao: String, m: &'static Motivo, lista: Memo<Vec<Item>>) -> impl IntoView {
    let campo = NodeRef::<Input>::new();
    let id = StoredValue::new(t.id);
    let comecar = move || {
        let texto = campo.get_untracked().map(|c| c.value().trim().to_string()).unwrap_or_default();
        e.comecar_cinco(id.get_value(), texto);
    };
    let curta = move |_| {
        let l: Vec<_> = lista.with_untracked(|l| l.iter().map(|t| (t.id.clone(), t.estimate_min)).collect());
        e.uma_mais_curta(&l, &id.get_value());
    };
    view! {
        <section class="cartao trava" aria-label="I'm stuck">
            <p class="de-que">{acao}</p>
            <h1 class="t3" tabindex="-1" node_ref=e.titulo>{m.conselho}</h1>
            <label for="passo">"Your first step"</label>
            <input id="passo" type="text" autocomplete="off" maxlength="200" value=m.passo node_ref=campo
                on:keydown=move |ev| if ev.key() == "Enter" && !ev.is_composing() { comecar() }/>
            <p class="dica">"Change the text if you like."</p>
            <div class="botoes" aria-busy=move || e.c.ocupado.get().to_string()>
                <button type="button" class="principal" on:click=move |_| comecar()>"Start for just 5 minutes"</button>
                {(m.extra == Extra::Claude && t.pasta != "sumiu").then(|| view! {
                    <button type="button" class="segundo" on:click=move |_| e.c.agir(Pedido::abrir_claude(&id.get_value()), |_| ())>
                        "Continue in Claude"
                    </button>
                })}
                {(m.extra == Extra::Curta).then(|| view! {
                    <button type="button" class="segundo" on:click=curta>"Show me a shorter one"</button>
                })}
                <button type="button" class="leve" on:click=move |_| e.trocar_trava(Some((id.get_value(), None)))>"It's not that"</button>
            </div>
        </section>
    }
}

/// A pergunta dos 5 minutos, no lugar dos botões do cartão.
pub fn pergunta(e: Estado, t: Item, hoje: String) -> impl IntoView {
    let parada = t.clone();
    view! {
        <div class="passo" role="status"><strong>"5 minutes have passed. Want to go on?"</strong>
            <span>"Stopping now counts too: you already started."</span></div>
        <div class="botoes" aria-busy=move || e.c.ocupado.get().to_string()>
            <button type="button" class="principal" on:click=move |_| e.seguir()>"Go on"</button>
            <button type="button" class="segundo" on:click=move |_| e.parar(parada.clone())>"Stop here"</button>
            <button type="button" class="leve" on:click=move |_| e.feito(t.clone(), hoje.clone(), true)>"I already finished"</button>
        </div>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lista(v: &[(&str, Option<i64>)]) -> Vec<(String, Option<i64>)> {
        v.iter().map(|(id, m)| (id.to_string(), *m)).collect()
    }

    #[test]
    fn escolhe_a_mais_curta_so_se_for_menor() {
        let l = lista(&[("a", Some(40)), ("b", Some(25)), ("c", Some(10)), ("d", None), ("e", Some(0))]);
        assert_eq!(mais_curta(&l, "a").as_deref(), Some("c"));
        assert_eq!(mais_curta(&l, "c"), None, "nenhuma menor que 10");
        assert_eq!(mais_curta(&l, "d").as_deref(), Some("c"), "a atual sem duração aceita qualquer uma");
        assert_eq!(mais_curta(&lista(&[("a", Some(40)), ("d", None)]), "a"), None);
    }

    #[test]
    fn pergunta_so_na_hora_e_so_na_tarefa_certa() {
        let p = Passo { tarefa: "a".into(), texto: "x".into(), perguntar_em: 1000 };
        assert!(!p.hora_de_perguntar("a", 999) && p.hora_de_perguntar("a", 1000));
        assert!(!p.hora_de_perguntar("b", 5000), "outra tarefa");
        assert!(!Passo { perguntar_em: 0, ..p }.hora_de_perguntar("a", 5000), "já respondida");
    }

    #[test]
    fn o_passo_guardado_volta_igual() {
        let p = Passo { tarefa: "a".into(), texto: "Ler \"só\" o título".into(), perguntar_em: 7 };
        assert_eq!(serde_json::from_str::<Passo>(&p.em_texto()).unwrap(), p);
    }
}
