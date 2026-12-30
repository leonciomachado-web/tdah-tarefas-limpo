//! Contrato da pasta (`CONTEXT.md`): o que ela é e o que o humano checa.

use crate::Contrato;
use crate::texto::{Bloco, Tipo, blocos, limpar, linhas_uteis, normalizar, re};

/// Blocos sob o primeiro título que casa, até o próximo do mesmo nível.
fn secao<'a>(b: &'a [Bloco], casa: &regex_lite::Regex) -> &'a [Bloco] {
    let Some((i, n)) = b.iter().enumerate().find_map(|(i, x)| match x.tipo {
        Tipo::Titulo(n) if casa.is_match(&limpar(&x.texto, 200)) => Some((i, n)),
        _ => None,
    }) else {
        return &[];
    };
    let resto = &b[i + 1..];
    let fim = resto.iter().position(|x| matches!(x.tipo, Tipo::Titulo(m) if m <= n)).unwrap_or(resto.len());
    &resto[..fim]
}

pub fn ler_contexto(texto: &str) -> Contrato {
    let b = blocos(&linhas_uteis(&normalizar(texto)));
    let o_que_e = secao(&b, re!(r"(?i)o que (?:(?:est[ae]) (?:pasta|caso|projeto) )?(?:é|É)(?:$|[^\wÀ-ÿ])|what this folder is"))
        .iter()
        .map(|x| x.texto.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let o_que_e = Some(limpar(&o_que_e, 600)).filter(|s| !s.is_empty());
    let humano_checa = secao(&b, re!(r"(?i)o que o humano checa|what the human checks"))
        .iter()
        .filter(|x| !matches!(x.tipo, Tipo::Titulo(_)))
        .map(|x| limpar(&x.texto, 280))
        .filter(|s| !s.is_empty())
        .take(20)
        .collect();
    Contrato { o_que_e, humano_checa }
}
