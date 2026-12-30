//! Limpeza de texto, datas e a divisão do Markdown em blocos.

use std::sync::LazyLock;

use chrono::NaiveDate;
use regex_lite::Regex;

/// Expressão fixa do código, compilada uma vez.
macro_rules! re {
    ($s:expr) => {{
        static R: std::sync::LazyLock<regex_lite::Regex> =
            std::sync::LazyLock::new(|| regex_lite::Regex::new(&$s).expect("expressão fixa"));
        &*R
    }};
}
pub(crate) use re;

/// Tira BOM e `\r`.
pub(crate) fn normalizar(texto: &str) -> String {
    texto.trim_start_matches('\u{feff}').replace('\r', "")
}

/// Marcas que não aparecem na tela mas mudam o que se lê.
fn invisivel(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}')
}

/// Texto puro, em uma linha, no máximo `max` caracteres.
pub(crate) fn limpar(s: &str, max: usize) -> String {
    let s: String = s
        .chars()
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .filter(|&c| !c.is_control() && !invisivel(c))
        .collect();
    let s = re!(r"!?\[\[(?:[^\]|]*\|)?([^\]]*)\]\]").replace_all(&s, "$1");
    let s = re!(r"!?\[([^\]]*)\]\([^()]*(?:\([^()]*\))?[^()]*\)").replace_all(&s, "$1");
    let s = s.replace("**", "").replace("__", "").replace("~~", "").replace('`', "");
    let s = re!(r"(^|[\s(])\*([^*\s][^*]*)\*").replace_all(&s, "$1$2");
    let s = re!(r"^\s*(?:\[[ xX]?\]\s*)?").replace(&s, "");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    cortar(&s, max)
}

fn cortar(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let ini: String = s.chars().take(max.saturating_sub(3) + 1).collect();
    let fim = ini.rfind(' ').filter(|&i| i > 0).unwrap_or_else(|| ini.char_indices().last().map_or(0, |(i, _)| i));
    format!("{}...", ini[..fim].trim_end_matches([' ', ',', ';', ':']))
}

pub(crate) fn data_iso(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// Maior data já passada citada no trecho. Data futura é prazo, não data do bloco.
pub(crate) fn data_em(s: &str, hoje: &str) -> Option<String> {
    use chrono::Datelike;
    static R: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(\d{4})-(\d{2})-(\d{2})|\b(\d{1,2})/(\d{1,2})(?:/(\d{4}|\d{2}))?\b").expect("expressão fixa")
    });
    let hoje = data_iso(hoje)?;
    R.captures_iter(s)
        .filter(|c| {
            // Data dentro de nome de pasta ou de arquivo não data o bloco.
            let m = c.get(0).map_or((0, 0), |m| (m.start(), m.end()));
            !s[..m.0].ends_with(['-', '_', '.']) && !re!(r"^[-_]\w").is_match(&s[m.1..])
        })
        .filter_map(|c| {
            let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok());
            if let Some(a) = n(1) {
                return NaiveDate::from_ymd_opt(a as i32, n(2)?, n(3)?);
            }
            let (d, m) = (n(4)?, n(5)?);
            match n(6) {
                Some(a) => NaiveDate::from_ymd_opt(if a < 100 { 2000 + a as i32 } else { a as i32 }, m, d),
                None => NaiveDate::from_ymd_opt(hoje.year(), m, d).filter(|x| *x <= hoje).or_else(|| {
                    NaiveDate::from_ymd_opt(hoje.year() - 1, m, d).filter(|x| (hoje - *x).num_days() <= 180)
                }),
            }
        })
        .filter(|d| *d <= hoje)
        .max()
        .map(|d| d.format("%Y-%m-%d").to_string())
}

/// Linhas que contam: sem citação, comentário, bloco de código e tabela (viram linha vazia).
pub(crate) fn linhas_uteis(texto: &str) -> Vec<String> {
    let mut cerca: Option<&str> = None;
    let mut comentario = false;
    texto
        .lines()
        .map(|l| {
            let t = l.trim_start();
            if let Some(c) = cerca {
                if t.starts_with(c) {
                    cerca = None;
                }
                return String::new();
            }
            let mut resto = l;
            let mut fora = String::new();
            loop {
                if comentario {
                    let Some(i) = resto.find("-->") else { break };
                    comentario = false;
                    resto = &resto[i + 3..];
                } else if let Some(i) = resto.find("<!--") {
                    fora.push_str(&resto[..i]);
                    comentario = true;
                    resto = &resto[i + 4..];
                } else {
                    fora.push_str(resto);
                    break;
                }
            }
            let t = fora.trim_start();
            if let Some(c) = ["```", "~~~~"].into_iter().find(|c| t.starts_with(c)) {
                cerca = Some(c);
                return String::new();
            }
            if t.starts_with('>') || t.starts_with('|') { String::new() } else { fora }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tipo {
    Titulo(usize),
    Item,
    Paragrafo,
}

/// Título, item de lista ou parágrafo, já com as linhas de continuação.
pub(crate) struct Bloco {
    pub tipo: Tipo,
    pub recuo: usize,
    /// Conteúdo sem o marcador de título ou de lista.
    pub texto: String,
}

/// Linha que abre outro bloco mesmo sem linha em branco antes.
fn abre_bloco(t: &str, anterior: &str) -> bool {
    re!(r"^(?:PRAZO:|PR[ÓO]XIMO:|(?:\*\*)?\s*(?:(?:PR[ÓO]|Pr[óo])XIMOS?|Pr[óo]ximos?|PR[ÓO]XIMAS?|Pr[óo]ximas?)\s+(?i:passo|a[çÇc])[^:]{0,40}:)").is_match(t)
        // Registros de uma linha não têm continuação.
        || anterior.starts_with("PRAZO:") || anterior.starts_with("PRÓXIMO:")
        || re!(r"^\*\*(?:Estado|Status|ESTADO|STATUS|\d{1,2}/\d{1,2}(?:/\d{2,4})?[^*]{0,50}?(?::[\s*]|\())").is_match(t)
        // Outro negrito no começo da linha só abre bloco se a frase anterior acabou.
        || (t.starts_with("**") && anterior.ends_with(['.', ':', '!', '?', ')', '*', '`']))
}

pub(crate) fn blocos(linhas: &[String]) -> Vec<Bloco> {
    let mut v: Vec<Bloco> = Vec::new();
    let mut aberto = false;
    for l in linhas {
        let t = l.trim();
        if t.is_empty() || re!(r"^(?:-{3,}|\*{3,}|_{3,})$").is_match(t) {
            aberto = false;
            continue;
        }
        let recuo = l.chars().take_while(|c| c.is_whitespace()).count();
        if let Some(c) = re!(r"^(#{1,6})\s+(.*)$").captures(t) {
            v.push(Bloco { tipo: Tipo::Titulo(c[1].len()), recuo: 0, texto: c[2].to_string() });
            aberto = false;
        } else if let Some(c) = re!(r"^(?:[-*+]|\d{1,3}[.)])\s+(.*)$").captures(t) {
            v.push(Bloco { tipo: Tipo::Item, recuo, texto: c[1].to_string() });
            aberto = true;
        } else if aberto && v.last().is_some_and(|b| !abre_bloco(t, &b.texto)) {
            if let Some(b) = v.last_mut() {
                b.texto.push(' ');
                b.texto.push_str(t);
            }
        } else {
            v.push(Bloco { tipo: Tipo::Paragrafo, recuo, texto: t.to_string() });
            aberto = true;
        }
    }
    v
}
