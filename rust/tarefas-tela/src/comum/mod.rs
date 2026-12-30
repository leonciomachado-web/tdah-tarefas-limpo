//! O que todas as telas usam.

pub mod ajuda;
pub mod anotar;
pub mod area;
pub mod central;
pub mod dados;
pub mod escolher;
pub mod ficha;
pub mod foco;
pub mod icone;
pub mod moldura;
pub mod nova;
pub mod pedidos;
pub mod rapida;
pub mod texto;
pub mod tipos;

/// O que quase toda tela importa.
pub mod prelude {
    pub use super::ajuda;
    pub use super::area;
    pub use super::central::Central;
    pub use super::dados::{Dados, carregar, carregar_a_cada};
    pub use super::foco::{DoHandoff, Foco};
    pub use super::icone::{ICONE_CLAUDE, ICONE_PASTA, icone};
    pub use super::pedidos::{self, Pedido};
    pub use super::texto;
    pub use super::tipos::Tarefa;
    pub use leptos::prelude::*;
    pub use serde::Deserialize;
    pub use serde_json::{Value, json};
}
