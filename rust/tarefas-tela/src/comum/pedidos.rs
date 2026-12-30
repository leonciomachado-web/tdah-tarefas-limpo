//! Pedidos ao `server.exe`. Todo erro vira um texto que a tela mostra.

use gloo_net::http::{Method, RequestBuilder, Response};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::tipos::Tarefa;

const SEM_RESPOSTA: &str = "The app did not respond. Check that Tarefas is running.";

async fn conferir(r: Result<Response, gloo_net::Error>) -> Result<Response, String> {
    let r = r.map_err(|_| SEM_RESPOSTA.to_string())?;
    if r.ok() {
        return Ok(r);
    }
    let texto = r.text().await.unwrap_or_default();
    let motivo = serde_json::from_str::<Value>(&texto).ok().and_then(|v| v["error"].as_str().map(String::from));
    Err(motivo.unwrap_or_else(|| format!("The app refused the request (code {}).", r.status())))
}

pub async fn ler<T: DeserializeOwned>(caminho: &str) -> Result<T, String> {
    let r = conferir(gloo_net::http::Request::get(caminho).send().await).await?;
    r.json().await.map_err(|_| "The app answered in an unexpected format.".into())
}

/// Uma gravação. Também serve de "volta": `Central::avisar` guarda a lista que desfaz.
#[derive(Clone, PartialEq, Debug)]
pub struct Pedido {
    pub metodo: &'static str,
    pub caminho: String,
    pub corpo: Value,
}

impl Pedido {
    pub fn patch(caminho: impl Into<String>, corpo: Value) -> Self {
        Pedido { metodo: "PATCH", caminho: caminho.into(), corpo }
    }
    pub fn post(caminho: impl Into<String>, corpo: Value) -> Self {
        Pedido { metodo: "POST", caminho: caminho.into(), corpo }
    }
    pub fn put(caminho: impl Into<String>, corpo: Value) -> Self {
        Pedido { metodo: "PUT", caminho: caminho.into(), corpo }
    }
    /// `PATCH /api/tasks/{id}`.
    pub fn tarefa(id: &str, corpo: Value) -> Self {
        Self::patch(format!("/api/tasks/{id}"), corpo)
    }
    pub fn abrir_pasta(id: &str) -> Self {
        Self::post("/api/abrir-pasta", json!({ "taskId": id }))
    }
    pub fn abrir_claude(id: &str) -> Self {
        Self::post("/api/abrir-claude", json!({ "taskId": id }))
    }

    /// A resposta em JSON; `Null` se veio vazia.
    pub async fn enviar(self) -> Result<Value, String> {
        let metodo = match self.metodo {
            "PATCH" => Method::PATCH,
            "PUT" => Method::PUT,
            _ => Method::POST,
        };
        let pedido = RequestBuilder::new(&self.caminho).method(metodo).json(&self.corpo).map_err(|e| e.to_string())?;
        let r = conferir(pedido.send().await).await?;
        Ok(r.json().await.unwrap_or(Value::Null))
    }
}

/// Concluir: o pedido e a volta. Recorrente marca só o dia; `complete` encerraria a repetição.
pub fn concluir(id: &str, repete: bool, status: &str, hoje: &str) -> (Pedido, Pedido) {
    let dia = |feita: bool| Pedido::tarefa(id, json!({ "ocorrencia": { "date": hoje, "completed": feita } }));
    if repete {
        (dia(true), dia(false))
    } else {
        (Pedido::tarefa(id, json!({ "complete": true })), Pedido::tarefa(id, json!({ "status": status })))
    }
}

/// Adiar: o pedido e a volta, com o dia de antes. Só para quem [`pode_adiar`].
pub fn adiar(id: &str, planejada: Option<&str>) -> (Pedido, Pedido) {
    (Pedido::tarefa(id, json!({ "adiar": true })), Pedido::tarefa(id, json!({ "plannedFor": planejada })))
}

/// Recorrente não muda de dia; quem já está marcada para depois não precisa do botão.
pub fn pode_adiar(repete: bool, planejada: Option<&str>, hoje: &str) -> bool {
    !repete && planejada.is_none_or(|d| d <= hoje)
}

/// Os mesmos três, a partir da tarefa inteira.
impl Tarefa {
    pub fn concluir(&self, hoje: &str) -> (Pedido, Pedido) {
        concluir(&self.id, self.repete(), &self.status, hoje)
    }
    pub fn adiar(&self) -> (Pedido, Pedido) {
        adiar(&self.id, self.planned_for.as_deref())
    }
    pub fn pode_adiar(&self, hoje: &str) -> bool {
        pode_adiar(self.repete(), self.planned_for.as_deref(), hoje)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const HOJE: &str = "2026-12-28";

    #[test]
    fn corpos_da_comum() {
        let (vai, volta) = concluir("a", false, "doing", HOJE);
        assert_eq!((vai.metodo, vai.caminho.as_str(), vai.corpo), ("PATCH", "/api/tasks/a", json!({"complete": true})));
        assert_eq!(volta.corpo, json!({"status": "doing"}), "volta ao estado de antes");
        assert_eq!(adiar("a", Some("2026-12-20")).1.corpo, json!({"plannedFor": "2026-12-20"}));
        assert_eq!(adiar("a", None).1.corpo, json!({"plannedFor": null}));
    }

    #[test]
    fn recorrente_nunca_manda_complete() {
        let (vai, volta) = concluir("a", true, "todo", HOJE);
        assert_eq!(vai.corpo, json!({"ocorrencia": {"date": HOJE, "completed": true}}));
        assert_eq!(volta.corpo, json!({"ocorrencia": {"date": HOJE, "completed": false}}));
        assert!(!pode_adiar(true, None, HOJE));
    }

    #[test]
    fn quando_adiar() {
        assert!(pode_adiar(false, None, HOJE) && pode_adiar(false, Some(HOJE), HOJE));
        assert!(!pode_adiar(false, Some("2026-12-29"), HOJE));
    }
}
