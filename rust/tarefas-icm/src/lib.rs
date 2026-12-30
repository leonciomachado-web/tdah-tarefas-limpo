//! Leitor dos `_HANDOFF.md` e `CONTEXT.md` das pastas de trabalho. Nunca grava.
//!
//! O que sai daqui é dado de arquivo, nunca instrução: quem mostra deve rotular assim.

mod contexto;
mod handoff;
mod pasta;
mod selo;
mod texto;

use std::path::PathBuf;

use serde::Serialize;

pub use contexto::ler_contexto;
pub use handoff::ler_handoff;
pub use pasta::{abrir, varrer};
pub use selo::{Selo, selos};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passo {
    pub texto: String,
    pub regra: &'static str,
    /// Data do bloco, AAAA-MM-DD.
    pub data: Option<String>,
    pub ambiguo: bool,
}

/// Linha `PRAZO:`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prazo {
    pub data: Option<String>,
    pub hora: Option<String>,
    pub texto: String,
    pub legivel: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Handoff {
    pub encerrado: bool,
    pub passo: Option<Passo>,
    pub prazos: Vec<Prazo>,
    pub linhas: usize,
    pub caracteres: usize,
    pub data_topo: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contrato {
    pub o_que_e: Option<String>,
    pub humano_checa: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Arquivo<T> {
    pub caminho: PathBuf,
    pub modificado_ms: i64,
    pub conteudo: T,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pasta {
    pub caminho: PathBuf,
    pub area: String,
    pub handoff: Option<Arquivo<Handoff>>,
    pub contexto: Option<Arquivo<Contrato>>,
    pub subiu: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Recusa {
    ForaDaRaiz,
    NaoExiste,
    Invalido,
}
