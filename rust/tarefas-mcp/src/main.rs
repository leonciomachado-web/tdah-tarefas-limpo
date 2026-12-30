//! `tarefas-mcp`: o servidor MCP local (stdio) do `mcp-server/` em Rust (F5).
//!
//! `initialize` é tipado pelo `rmcp`; `tools/list` e o resultado das tools saem
//! como JSON cru (`CustomResult`), porque o contrato capturado do TS tem campos
//! que o tipo `Tool` do SDK não carrega. Nada além de JSON-RPC vai ao stdout.

use std::borrow::Cow;

use rmcp::model::{
    ClientNotification, ClientRequest, CustomResult, Implementation, InitializeResult,
    ProtocolVersion, ServerCapabilities, ServerResult,
};
use rmcp::service::{NotificationContext, RequestContext};
use rmcp::{ErrorData, RoleServer, Service, ServiceExt};
use serde_json::{Value, json};
use tarefas_dados::SqlitePool;

mod contrato;
mod diario;
mod entrada;
mod escritas;
mod leituras;
mod rotinas;

struct Servidor {
    pool: SqlitePool,
    so_caixa: bool,
}

fn versao(v: &str) -> ProtocolVersion {
    serde_json::from_value(Value::from(v)).expect("versão de protocolo")
}

/// `{ content: [{ type: "text", text }], isError? }`, como o `ok`/`fail` do TS.
fn resultado(r: Result<String, String>) -> ServerResult {
    let (texto, erro) = match r {
        Ok(t) => (t, false),
        Err(t) => (t, true),
    };
    let mut corpo = json!({ "content": [{ "type": "text", "text": texto }] });
    if erro {
        corpo["isError"] = Value::Bool(true);
    }
    ServerResult::CustomResult(CustomResult(corpo))
}

impl Servidor {
    /// Na rotina da caixa, só as quatro dela.
    fn tools(&self) -> Value {
        let mut v = contrato::tools().clone();
        if self.so_caixa && let Some(a) = v.as_array_mut() {
            a.retain(|t| t["name"].as_str().is_some_and(|n| rotinas::SO_CAIXA.contains(&n)));
        }
        v
    }

    async fn chamar(&self, nome: &str, args: Option<Value>) -> Result<String, String> {
        if self.so_caixa && !rotinas::SO_CAIXA.contains(&nome) {
            return Err(format!("MCP error -32602: Tool {nome} not found"));
        }
        let args = contrato::validar(nome, args)?;
        escritas::chamar(&self.pool, nome, args).await
    }
}

impl Service<RoleServer> for Servidor {
    async fn handle_request(
        &self,
        request: ClientRequest,
        _context: RequestContext<RoleServer>,
    ) -> Result<ServerResult, ErrorData> {
        match request {
            ClientRequest::InitializeRequest(_) => Ok(ServerResult::InitializeResult(self.get_info())),
            ClientRequest::PingRequest(_) => Ok(ServerResult::empty(())),
            ClientRequest::ListToolsRequest(_) => Ok(ServerResult::CustomResult(CustomResult(
                json!({ "tools": self.tools() }),
            ))),
            ClientRequest::CallToolRequest(r) => {
                let args = r.params.arguments.map(Value::Object);
                Ok(resultado(self.chamar(&r.params.name, args).await))
            }
            _ => Err(ErrorData::new(
                rmcp::model::ErrorCode::METHOD_NOT_FOUND,
                "Method not found",
                None,
            )),
        }
    }

    async fn handle_notification(
        &self,
        _notification: ClientNotification,
        _context: NotificationContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        Ok(())
    }

    fn get_info(&self) -> InitializeResult {
        let capacidades = ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .build();
        // A versão aqui é a resposta para uma versão pedida que não está na lista.
        InitializeResult::new(capacidades)
            .with_server_info(Implementation::new("tarefas", "0.1.0"))
            .with_protocol_version(versao("2025-11-25"))
    }

    /// As versões que o SDK do TS (1.29.0) devolve como foram pedidas.
    fn supported_protocol_versions(&self) -> Cow<'static, [ProtocolVersion]> {
        ["2024-10-07", "2024-11-05", "2025-03-26", "2025-06-18", "2025-11-25"]
            .map(versao)
            .to_vec()
            .into()
    }
}

// Uma thread só, como o Node: as chamadas se intercalam nos `await`, sem paralelismo.
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Sem padrão de propósito: nunca adivinhar o banco.
    let url = std::env::var("DATABASE_URL").map_err(|_| "DATABASE_URL ausente")?;
    let pool = tarefas_dados::conectar(&url).await?;
    let servico = Servidor { pool, so_caixa: rotinas::so_caixa() }.serve((entrada::stdin_filtrado(), tokio::io::stdout())).await?;
    servico.waiting().await?;
    Ok(())
}
