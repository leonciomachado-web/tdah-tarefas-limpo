//! O que ajuda a começar e a voltar numa tarefa (`TaskFoco` no banco), como o servidor escreve.

use serde::Deserialize;
use serde_json::Value;

use super::pedidos::Pedido;

#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Foco {
    pub proximo_passo: Option<String>,
    pub onde_parei: Option<String>,
    /// Instante ISO.
    pub onde_parei_em: Option<String>,
    /// `eu`, `claude` ou `terceiro`; vazio = não disse.
    pub quem_faz: Option<String>,
    /// `real` (de fora) ou `meta` (data própria); vazio = não disse.
    pub prazo_tipo: Option<String>,
    pub fatal: bool,
}

/// O próximo passo lido do `_HANDOFF.md` da pasta da tarefa. Nunca é gravado no banco.
#[derive(Clone, PartialEq, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DoHandoff {
    pub passo: Option<String>,
    /// `AAAA-MM-DD` do bloco de onde o passo saiu.
    pub data: Option<String>,
    pub ambiguo: bool,
    /// O selo mais grave da pasta, já em frase; vazio = em dia.
    pub selo: Option<String>,
}

pub fn quem(id: &str) -> &'static str {
    match id {
        "eu" => "Me",
        "claude" => "Claude",
        "terceiro" => "Someone else",
        _ => "Not set",
    }
}

impl Pedido {
    /// `PATCH /api/foco/{id}`; a resposta traz `antes`, que serve de corpo para desfazer.
    pub fn foco(id: &str, corpo: Value) -> Self {
        Self::patch(format!("/api/foco/{id}"), corpo)
    }
}
