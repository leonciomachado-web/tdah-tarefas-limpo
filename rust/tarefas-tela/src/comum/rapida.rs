//! Escrita rápida no título: `#área`, `!dd/mm` (prazo), `@dia` (dia planejado) e `~30m`.
//! Sucede `lib/quickAdd.ts`. Só tira do título o que entendeu; o resto fica à vista.

use super::area::AREAS;
use super::texto::{SEMANA, dia_da_semana, somar_dias};

#[derive(Debug, Default, PartialEq, Clone)]
pub struct Rapida {
    pub titulo: String,
    pub area: Option<&'static str>,
    pub dia: Option<String>,
    pub prazo: Option<String>,
    pub minutos: Option<i64>,
}

fn sem_acento(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// `dd/mm` neste ano ou, se já passou, no próximo.
fn dia_mes(s: &str, hoje: &str) -> Option<String> {
    let (d, m) = s.split_once('/')?;
    let (d, m): (u32, u32) = (d.parse().ok()?, m.parse().ok()?);
    let ano: i32 = hoje.get(..4)?.parse().ok()?;
    let em = |ano| chrono::NaiveDate::from_ymd_opt(ano, m, d).map(|x| x.format("%Y-%m-%d").to_string());
    em(ano).filter(|x| x.as_str() >= hoje).or_else(|| em(ano + 1))
}

/// `hoje`, `amanhã`, `depois-de-amanhã`, dia da semana (o próximo; hoje mesmo vira +7) ou `dd/mm`.
fn quando(s: &str, hoje: &str) -> Option<String> {
    let s = sem_acento(s);
    match s.as_str() {
        "today" => return Some(hoje.into()),
        "tomorrow" => return Some(somar_dias(hoje, 1)),
        "day-after" | "day-after-tomorrow" => return Some(somar_dias(hoje, 2)),
        _ => {}
    }
    let alvo = s.strip_suffix("-").unwrap_or(&s);
    if alvo.len() >= 3
        && let Some(n) = SEMANA.iter().position(|d| sem_acento(d).starts_with(alvo))
    {
        let faltam = (n + 7 - dia_da_semana(hoje)?) % 7;
        return Some(somar_dias(hoje, if faltam == 0 { 7 } else { faltam as i64 }));
    }
    dia_mes(&s, hoje)
}

fn minutos(s: &str) -> Option<i64> {
    let corte = s.find(|c: char| !c.is_ascii_digit())?;
    let n: i64 = s[..corte].parse().ok().filter(|n| (1..=99_999).contains(n))?;
    match &s[corte..] {
        "m" | "min" => Some(n),
        "h" => Some(n * 60),
        _ => None,
    }
}

pub fn ler(texto: &str, hoje: &str) -> Rapida {
    let mut r = Rapida::default();
    let mut sobra = Vec::new();
    for palavra in texto.split_whitespace() {
        let mut letras = palavra.chars();
        let entendeu = match (letras.next(), letras.as_str()) {
            (Some('#'), a) if r.area.is_none() => {
                r.area = AREAS.iter().find(|(id, name)| *id == sem_acento(a) || sem_acento(name) == sem_acento(a)).map(|(id, _)| *id);
                r.area.is_some()
            }
            (Some('!'), d) if r.prazo.is_none() => {
                r.prazo = quando(d, hoje);
                r.prazo.is_some()
            }
            (Some('@'), d) if r.dia.is_none() => {
                r.dia = quando(d, hoje);
                r.dia.is_some()
            }
            (Some('~'), m) if r.minutos.is_none() => {
                r.minutos = minutos(m);
                r.minutos.is_some()
            }
            _ => false,
        };
        if !entendeu {
            sobra.push(palavra);
        }
    }
    r.titulo = sobra.join(" ");
    r
}

#[cfg(test)]
mod testes {
    use super::*;

    const SEG: &str = "2026-12-28";

    #[test]
    fn tudo_junto() {
        let r = ler("Ligar  para o contador #financas !30/12 @tomorrow ~1h", SEG);
        assert_eq!(r, Rapida {
            titulo: "Ligar para o contador".into(),
            area: Some("financas"),
            dia: Some("2026-12-29".into()),
            prazo: Some("2026-12-30".into()),
            minutos: Some(60),
        });
    }

    #[test]
    fn o_que_nao_entende_fica_no_titulo() {
        let t = "Ver #casa @natal !31/02 ~muito e-mail a@b";
        assert_eq!(ler(t, SEG), Rapida { titulo: t.into(), ..Default::default() });
    }

    #[test]
    fn dias() {
        let q = |s: &str| quando(s, SEG);
        assert_eq!(q("friday"), Some("2027-01-01".into()));
        assert_eq!(q("fri"), Some("2027-01-01".into()));
        assert_eq!(q("tuesday"), Some("2026-12-29".into()));
        assert_eq!(q("monday"), Some("2027-01-04".into()), "o próximo, não hoje");
        assert_eq!(q("05/01"), Some("2027-01-05".into()), "já passou neste ano");
        assert_eq!(q("28/12"), Some(SEG.into()));
        assert_eq!(q("s"), None);
        assert_eq!((minutos("30m"), minutos("2h"), minutos("30"), minutos("0m")), (Some(30), Some(120), None, None));
    }
}
