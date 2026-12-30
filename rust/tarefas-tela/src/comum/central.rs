//! O estado comum da página: ação em curso, aviso com Desfazer, erro e as janelas de ficha e de
//! tarefa nova. Toda gravação passa por [`Central::agir`], e todo [`super::dados::carregar`] recarrega
//! sozinho depois dela.

use std::time::Duration;

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde_json::Value;

use super::pedidos::Pedido;

/// Depois de uma ação a tela já é outra: o segundo clique de um clique duplo não pode valer.
const PAUSA: Duration = Duration::from_millis(500);

#[derive(Clone)]
pub struct Aviso {
    pub texto: String,
    /// Os pedidos que voltam atrás, na ordem. Vazio = sem Desfazer.
    pub desfazer: Vec<Pedido>,
    /// Roda depois de desfazer (por exemplo, trazer a tarefa de volta para o cartão).
    pub ao_desfazer: Option<Callback<()>>,
}

#[derive(Clone, Copy)]
pub struct Central {
    pub erro: RwSignal<Option<String>>,
    pub aviso: RwSignal<Option<Aviso>>,
    pub ocupado: RwSignal<bool>,
    /// Sobe a cada gravação e em "Tentar de novo": quem carrega dados lê de novo.
    pub versao: RwSignal<u32>,
    /// Id da tarefa com a ficha aberta.
    pub ficha: RwSignal<Option<String>>,
    /// A janela "Nova tarefa" está aberta?
    pub nova: RwSignal<bool>,
}

impl Central {
    pub fn criar() -> Self {
        let c = Central {
            erro: RwSignal::new(None),
            aviso: RwSignal::new(None),
            ocupado: RwSignal::new(false),
            versao: RwSignal::new(0),
            ficha: RwSignal::new(None),
            nova: RwSignal::new(false),
        };
        provide_context(c);
        c
    }

    /// Dentro de qualquer componente filho de `Moldura`.
    pub fn usar() -> Self {
        expect_context::<Central>()
    }

    pub fn recarregar(self) {
        self.versao.update(|v| *v += 1);
    }

    pub fn abrir_ficha(self, id: impl Into<String>) {
        self.ficha.set(Some(id.into()));
    }

    pub fn avisar(self, texto: impl Into<String>, desfazer: Vec<Pedido>) {
        self.aviso.set(Some(Aviso { texto: texto.into(), desfazer, ao_desfazer: None }));
    }

    /// Envia uma gravação. `deu_certo` recebe a resposta, antes de as telas recarregarem.
    pub fn agir(self, pedido: Pedido, deu_certo: impl FnOnce(Value) + 'static) {
        self.agir_varios(vec![pedido], move |mut r| deu_certo(r.pop().unwrap_or(Value::Null)));
    }

    /// Envia em ordem e para no primeiro erro (as anteriores ficam gravadas).
    pub fn agir_varios(self, pedidos: Vec<Pedido>, deu_certo: impl FnOnce(Vec<Value>) + 'static) {
        if self.ocupado.get_untracked() {
            return;
        }
        self.ocupado.set(true);
        spawn_local(async move {
            let mut respostas = Vec::new();
            let mut falha = None;
            for p in pedidos {
                match p.enviar().await {
                    Ok(v) => respostas.push(v),
                    Err(e) => {
                        falha = Some(e);
                        break;
                    }
                }
            }
            match falha {
                None => {
                    self.erro.set(None);
                    self.aviso.set(None);
                    deu_certo(respostas);
                }
                Some(e) => self.erro.set(Some(e)),
            }
            self.recarregar();
            set_timeout(move || self.ocupado.set(false), PAUSA);
        });
    }

    pub fn desfazer(self) {
        let Some(a) = self.aviso.get_untracked() else { return };
        self.agir_varios(a.desfazer, move |_| {
            if let Some(f) = a.ao_desfazer {
                f.run(());
            }
        });
    }
}
