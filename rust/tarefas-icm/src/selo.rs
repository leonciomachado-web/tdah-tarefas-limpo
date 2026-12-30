//! Avisos sobre a saúde de uma pasta, do mais grave ao menos grave.

use serde::{Serialize, Serializer};

use crate::Pasta;
use crate::texto::data_iso;

const DIA_MS: i64 = 24 * 60 * 60 * 1000;
/// Brasília, sem horário de verão.
const FUSO_MS: i64 = -3 * 60 * 60 * 1000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Selo {
    PrazoVencido,
    SemHandoff,
    Velho,
    SemPasso,
    AcimaDoTeto,
}

impl Selo {
    pub fn id(self) -> &'static str {
        match self {
            Selo::PrazoVencido => "prazo-vencido",
            Selo::SemHandoff => "sem-handoff",
            Selo::Velho => "velho",
            Selo::SemPasso => "sem-passo",
            Selo::AcimaDoTeto => "acima-do-teto",
        }
    }

    pub fn frase(self) -> &'static str {
        match self {
            Selo::PrazoVencido => "There is an overdue deadline.",
            Selo::SemHandoff => "This folder has no handoff.",
            Selo::Velho => "The handoff is old.",
            Selo::SemPasso => "The handoff doesn't say the next step.",
            Selo::AcimaDoTeto => "The handoff is too long.",
        }
    }
}

impl Serialize for Selo {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.id())
    }
}

fn velho(modificado_ms: i64, data_topo: Option<&str>, trabalho_ms: i64, hoje: &str) -> bool {
    if trabalho_ms.saturating_sub(modificado_ms) > DIA_MS {
        return true;
    }
    let Some(hoje) = data_iso(hoje) else { return false };
    let Some(topo) = data_topo.and_then(data_iso) else { return false };
    let trabalho = chrono::DateTime::from_timestamp_millis(trabalho_ms.saturating_add(FUSO_MS));
    (hoje - topo).num_days() > 7 && trabalho.is_some_and(|t| (hoje - t.date_naive()).num_days() <= 7)
}

pub fn selos(p: &Pasta, ultimo_trabalho_ms: Option<i64>, hoje: &str) -> Vec<Selo> {
    let Some(a) = &p.handoff else { return vec![Selo::SemHandoff] };
    let h = &a.conteudo;
    let mut v = Vec::new();
    if !h.encerrado {
        // Com um prazo ainda por vir, a linha antiga é etapa cumprida que ficou no arquivo.
        let datas = || h.prazos.iter().filter_map(|x| x.data.as_deref());
        if datas().any(|d| d < hoje) && !datas().any(|d| d >= hoje) {
            v.push(Selo::PrazoVencido);
        }
        if ultimo_trabalho_ms.is_some_and(|t| velho(a.modificado_ms, h.data_topo.as_deref(), t, hoje)) {
            v.push(Selo::Velho);
        }
        if h.passo.is_none() {
            v.push(Selo::SemPasso);
        }
    }
    if h.linhas > 150 || h.caracteres > 10_000 {
        v.push(Selo::AcimaDoTeto);
    }
    v
}
