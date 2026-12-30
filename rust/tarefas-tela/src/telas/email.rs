//! E-mail: o resumo do que chegou, por conta. O texto vem de fora e entra só como texto.

use std::collections::HashMap;

use crate::comum::central::Aviso;
use crate::comum::prelude::*;

/// Quantos "Outros" entram na tela de cada vez: são milhares.
const PAGINA: usize = 30;
const MAX_LOTE: usize = 3000;

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Item {
    id: String,
    account: String,
    remetente: String,
    assunto: String,
    recebido_em: String,
    classificacao: String,
    resumo: String,
    rascunho_id: Option<String>,
}

#[derive(Clone, PartialEq, Deserialize)]
struct Resposta {
    itens: Vec<Item>,
}

#[derive(Clone, PartialEq, Debug)]
struct Conta {
    conta: String,
    responder: Vec<Item>,
    outros: Vec<Item>,
}

/// Os endereços vêm do servidor (`GET /api/config`): não ficam no código da tela.
#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(default)]
struct Config {
    contas: HashMap<String, String>,
}

fn nome_conta(conta: &str, contas: &HashMap<String, String>) -> String {
    let nome = match conta {
        "trabalho" => "Work",
        "pessoal" => "Personal",
        outra => outra,
    };
    match contas.get(conta) {
        Some(email) => format!("{nome} ({email})"),
        None => nome.into(),
    }
}

/// Por conta, na ordem em que aparecem; dentro dela, quem pede resposta fica à parte.
fn por_conta(itens: Vec<Item>) -> Vec<Conta> {
    let mut contas: Vec<Conta> = Vec::new();
    for item in itens {
        let n = contas.iter().position(|c| c.conta == item.account).unwrap_or_else(|| {
            contas.push(Conta { conta: item.account.clone(), responder: Vec::new(), outros: Vec::new() });
            contas.len() - 1
        });
        let c = &mut contas[n];
        if item.classificacao == "responder" { c.responder.push(item) } else { c.outros.push(item) }
    }
    contas
}

/// O que só esta janela lembra.
#[derive(Clone, Copy)]
struct Estado {
    c: Central,
    /// Por conta aberta, quantos "Outros" mostrar: marcar um como visto não pode fechar a lista.
    abertos: RwSignal<HashMap<String, usize>>,
    /// Os que já foram para a caixa, para o clique repetido não anotar de novo.
    anotados: RwSignal<Vec<String>>,
}

#[component]
pub fn Tela() -> impl IntoView {
    let e = Estado { c: Central::usar(), abertos: RwSignal::new(HashMap::new()), anotados: RwSignal::new(Vec::new()) };
    let dados = carregar::<Resposta>(|| "/api/email-digest".into());
    let config = carregar::<Config>(|| "/api/config".into());
    view! {
        <h1 class="tela">"E-mail"</h1>
        <main class="ema">
            {dados.mostrar(move |r| {
                if r.itens.is_empty() {
                    return view! { <p class="painel">"No email waiting for you."</p> }.into_any();
                }
                por_conta(r.itens).into_iter().map(|conta| secao(e, conta, config.valor)).collect_view().into_any()
            })}
        </main>
    }
}

fn lote(ids: &[String], status: &str) -> Pedido {
    Pedido::post("/api/email-digest/lote", json!({ "ids": ids, "status": status }))
}

fn marcar_todos(c: Central, ids: Vec<String>) {
    c.agir(lote(&ids, "revisado"), move |r| {
        let mudados: Vec<String> = serde_json::from_value(r["mudados"].clone()).unwrap_or_default();
        let aviso = texto::contar(mudados.len(), "marked as seen.", "marked as seen.");
        c.avisar(aviso, vec![lote(&mudados, "pendente")]);
    });
}

fn secao(e: Estado, conta: Conta, config: RwSignal<Option<Config>>) -> impl IntoView {
    let id_conta = conta.conta.clone();
    // Reativo: o endereço pode chegar depois da lista.
    let nome = move || config.with(|c| nome_conta(&id_conta, &c.clone().unwrap_or_default().contas));
    let chave = StoredValue::new(conta.conta);
    let n = conta.outros.len();
    let outros = StoredValue::new(conta.outros);
    let limite = move || chave.with_value(|k| e.abertos.with(|a| a.get(k).copied()));
    view! {
        <section>
            <h2>{nome}</h2>
            {if conta.responder.is_empty() {
                view! { <p>"Nothing here asks for a reply."</p> }.into_any()
            } else {
                let cartoes = conta.responder.into_iter().map(|i| cartao(e, i, true)).collect_view();
                view! { <h3>"Need a reply"</h3><ul class="ema-lista">{cartoes}</ul> }.into_any()
            }}
            {(n > 0).then(|| view! {
                <div class="acoes ema-todos">
                    <button type="button" on:click=move |_| {
                        marcar_todos(e.c, outros.with_value(|v| v.iter().take(MAX_LOTE).map(|i| i.id.clone()).collect()));
                    }>{format!("Mark the others as seen ({})", n.min(MAX_LOTE))}</button>
                </div>
                <details open=chave.with_value(|k| e.abertos.with_untracked(|a| a.contains_key(k))) on:toggle=move |ev| {
                    let abriu = event_target::<web_sys::HtmlDetailsElement>(&ev).open();
                    let k = chave.get_value();
                    if abriu != e.abertos.with_untracked(|a| a.contains_key(&k)) {
                        e.abertos.update(|a| {
                            if abriu {
                                a.insert(k, PAGINA);
                            } else {
                                a.remove(&k);
                            }
                        });
                    }
                }>
                    <summary>"Others (" {n} ")"</summary>
                    <ul class="ema-lista">
                        <For each=move || limite().map_or_else(Vec::new, |l| outros.with_value(|v| v[..l.min(v.len())].to_vec()))
                            key=|i| i.id.clone() children=move |i| cartao(e, i, false)/>
                    </ul>
                    <Show when=move || limite().is_some_and(|l| l < n)>
                        <div class="acoes">
                            <button type="button" on:click=move |_| e.abertos.update(|a| {
                                if let Some(l) = chave.with_value(|k| a.get_mut(k)) {
                                    *l += PAGINA;
                                }
                            })>"Show 30 more"</button>
                        </div>
                    </Show>
                </details>
            })}
        </section>
    }
}

/// A anotação de um e-mail a responder, numa linha só.
fn para_a_caixa(assunto: &str, remetente: &str) -> String {
    let linha = format!("Reply: {assunto} ({remetente})");
    linha.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(2000).collect()
}

fn anotar(e: Estado, id: String, anotacao: String) {
    let c = e.c;
    c.agir(Pedido::post("/api/capturas", json!({ "texto": anotacao, "origem": "email" })), move |r| {
        let desfazer = r["capturas"][0]["id"]
            .as_str()
            .map(|x| Pedido::patch(format!("/api/capturas/{x}"), json!({ "estado": "descartada" })));
        e.anotados.update(|a| a.push(id.clone()));
        let ao_desfazer = Callback::new(move |()| e.anotados.update(|a| a.retain(|x| *x != id)));
        c.aviso.set(Some(Aviso {
            texto: "Saved to the inbox.".into(),
            desfazer: desfazer.into_iter().collect(),
            ao_desfazer: Some(ao_desfazer),
        }));
    });
}

/// Assunto, remetente e resumo vêm de fora: entram só como texto.
fn cartao(e: Estado, i: Item, pede_resposta: bool) -> impl IntoView {
    let c = e.c;
    let chegou = (!i.recebido_em.is_empty()).then(|| texto::quando(&i.recebido_em));
    let anotacao = para_a_caixa(&i.assunto, &i.remetente);
    let id = i.id;
    let caixa = pede_resposta.then(|| {
        let id = StoredValue::new(id.clone());
        let ja = move || id.with_value(|id| e.anotados.with(|a| a.contains(id)));
        view! {
            <button type="button" disabled=ja on:click=move |_| anotar(e, id.get_value(), anotacao.clone())>
                {move || if ja() { "Saved to the inbox" } else { "Save to the inbox" }}
            </button>
        }
    });
    view! {
        <li class="painel">
            <h4>{i.assunto}</h4>
            <p class="miudo">{i.remetente} {chegou.map(|q| format!(". Arrived on {q}"))}</p>
            <p>{i.resumo}</p>
            {i.rascunho_id.filter(|r| !r.is_empty()).map(|_| view! {
                <p><strong>"There is a draft ready in your email."</strong></p>
            })}
            <div class="acoes">
                <button type="button" on:click=move |_| {
                    let marcar = |status: &str| Pedido::patch(format!("/api/email-digest/{id}"), json!({ "status": status }));
                    let volta = marcar("pendente");
                    c.agir(marcar("revisado"), move |_| c.avisar("Marked as seen.", vec![volta]));
                }>"Mark as seen"</button>
                {caixa}
            </div>
        </li>
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn agrupa_por_conta_e_separa_quem_pede_resposta() {
        let i = |id: &str, account: &str, classificacao: &str| Item {
            id: id.into(),
            account: account.into(),
            classificacao: classificacao.into(),
            ..Default::default()
        };
        let v = por_conta(vec![
            i("1", "pessoal", "ignorar"),
            i("2", "trabalho", "responder"),
            i("3", "pessoal", "responder"),
        ]);
        let ids = |v: &[Item]| v.iter().map(|x| x.id.clone()).collect::<String>();
        let r: Vec<_> = v.iter().map(|c| (c.conta.as_str(), ids(&c.responder), ids(&c.outros))).collect();
        assert_eq!(r, [("pessoal", "3".into(), "1".into()), ("trabalho", "2".into(), String::new())]);
        let contas = HashMap::from([("trabalho".to_string(), "ana@exemplo.org".to_string())]);
        assert_eq!(nome_conta("trabalho", &contas), "Work (ana@exemplo.org)");
        assert_eq!(nome_conta("pessoal", &contas), "Personal");
        assert_eq!(nome_conta("outra", &contas), "outra");
        assert_eq!(para_a_caixa("Prazo\nda guia", "Ana"), "Reply: Prazo da guia (Ana)");
    }
}
