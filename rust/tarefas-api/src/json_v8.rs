//! A mensagem de erro do `JSON.parse` do V8 (Node 24), para o `catch` das rotas que devolvem
//! `e.message`. Só valida: o valor continua vindo do `serde_json`. Segue o `JsonParser` do V8:
//! posições e recortes em unidades UTF-16, linha e coluna com `\r\n`, `\r` e `\n` como quebra,
//! recorte de 10 unidades em volta do caractere inesperado e as fontes especiais (`NaN` etc.).
//! Provado contra o Node por `rust/f3/json-v8-casos.json` (teste `json_v8_igual_ao_node`).

const CONTEXTO: usize = 10;
const ESPECIAIS: [&str; 4] = ["[object Object]", "undefined", "Infinity", "NaN"];

#[derive(Clone, Copy)]
enum Msg {
    FimInesperado,
    Numero,
    Texto,
    Token,
    NomeOuChave,
    NomeEntreAspas,
    DoisPontos,
    VirgulaOuChave,
    VirgulaOuColchete,
    TextoAberto,
    Controle,
    UnicodeRuim,
    EscapeRuim,
    SemNumeroAposMenos,
    ExpoenteSemNumero,
    FracaoAberta,
    SobraDepois,
}

struct Falha {
    msg: Msg,
    pos: usize,
}

struct Leitor<'a> {
    u: &'a [u16],
    i: usize,
}

fn falha<T>(msg: Msg, pos: usize) -> Result<T, Falha> {
    Err(Falha { msg, pos })
}

/// `one_char_json_tokens` do V8, para o caractere achado onde o literal divergiu.
fn tipo_token(c: u16) -> Msg {
    match c {
        0x22 => Msg::Texto,
        0x2D | 0x30..=0x39 => Msg::Numero,
        _ => Msg::Token,
    }
}

impl Leitor<'_> {
    fn olhar(&self) -> Option<u16> {
        self.u.get(self.i).copied()
    }

    fn pular_espaco(&mut self) {
        while matches!(self.olhar(), Some(0x20 | 0x09 | 0x0A | 0x0D)) {
            self.i += 1;
        }
    }

    fn valor(&mut self) -> Result<(), Falha> {
        self.pular_espaco();
        let Some(c) = self.olhar() else { return falha(Msg::FimInesperado, self.i) };
        match c {
            0x22 => self.texto(),
            0x2D | 0x30..=0x39 => self.numero(),
            0x7B => self.objeto(),
            0x5B => self.lista(),
            0x74 => self.literal("true"),
            0x66 => self.literal("false"),
            0x6E => self.literal("null"),
            _ => falha(Msg::Token, self.i),
        }
    }

    fn literal(&mut self, s: &str) -> Result<(), Falha> {
        for b in s.bytes().skip(1) {
            self.i += 1;
            match self.olhar() {
                None => return falha(Msg::FimInesperado, self.i),
                Some(c) if c != u16::from(b) => return falha(tipo_token(c), self.i),
                Some(_) => {}
            }
        }
        self.i += 1;
        Ok(())
    }

    fn texto(&mut self) -> Result<(), Falha> {
        self.i += 1;
        loop {
            let Some(c) = self.olhar() else { return falha(Msg::TextoAberto, self.i) };
            match c {
                0x22 => {
                    self.i += 1;
                    return Ok(());
                }
                0x5C => {
                    self.i += 1;
                    match self.olhar() {
                        None => return falha(Msg::FimInesperado, self.i),
                        Some(0x22 | 0x5C | 0x2F | 0x62 | 0x66 | 0x6E | 0x72 | 0x74) => self.i += 1,
                        Some(0x75) => {
                            self.i += 1;
                            for _ in 0..4 {
                                match self.olhar() {
                                    Some(h) if char::from_u32(u32::from(h)).is_some_and(|c| c.is_ascii_hexdigit()) => self.i += 1,
                                    _ => return falha(Msg::UnicodeRuim, self.i),
                                }
                            }
                        }
                        Some(_) => return falha(Msg::EscapeRuim, self.i),
                    }
                }
                0x00..=0x1F => return falha(Msg::Controle, self.i),
                _ => self.i += 1,
            }
        }
    }

    fn digitos(&mut self) {
        while matches!(self.olhar(), Some(0x30..=0x39)) {
            self.i += 1;
        }
    }

    fn numero(&mut self) -> Result<(), Falha> {
        if self.olhar() == Some(0x2D) {
            self.i += 1;
        }
        match self.olhar() {
            Some(0x30) => {
                self.i += 1;
                if matches!(self.olhar(), Some(0x30..=0x39)) {
                    return falha(Msg::Numero, self.i);
                }
            }
            Some(0x31..=0x39) => self.digitos(),
            _ => return falha(Msg::SemNumeroAposMenos, self.i),
        }
        if self.olhar() == Some(0x2E) {
            self.i += 1;
            if !matches!(self.olhar(), Some(0x30..=0x39)) {
                return falha(Msg::FracaoAberta, self.i);
            }
            self.digitos();
        }
        if matches!(self.olhar(), Some(0x65 | 0x45)) {
            self.i += 1;
            if matches!(self.olhar(), Some(0x2B | 0x2D)) {
                self.i += 1;
            }
            if !matches!(self.olhar(), Some(0x30..=0x39)) {
                return falha(Msg::ExpoenteSemNumero, self.i);
            }
            self.digitos();
        }
        Ok(())
    }

    fn objeto(&mut self) -> Result<(), Falha> {
        self.i += 1;
        self.pular_espaco();
        if self.olhar() == Some(0x7D) {
            self.i += 1;
            return Ok(());
        }
        let mut sem_nome = Msg::NomeOuChave;
        loop {
            if self.olhar() != Some(0x22) {
                return falha(sem_nome, self.i);
            }
            self.texto()?;
            self.pular_espaco();
            if self.olhar() != Some(0x3A) {
                return falha(Msg::DoisPontos, self.i);
            }
            self.i += 1;
            self.valor()?;
            self.pular_espaco();
            match self.olhar() {
                Some(0x2C) => {
                    self.i += 1;
                    self.pular_espaco();
                    sem_nome = Msg::NomeEntreAspas;
                }
                Some(0x7D) => {
                    self.i += 1;
                    return Ok(());
                }
                _ => return falha(Msg::VirgulaOuChave, self.i),
            }
        }
    }

    fn lista(&mut self) -> Result<(), Falha> {
        self.i += 1;
        self.pular_espaco();
        if self.olhar() == Some(0x5D) {
            self.i += 1;
            return Ok(());
        }
        loop {
            self.valor()?;
            self.pular_espaco();
            match self.olhar() {
                Some(0x2C) => self.i += 1,
                Some(0x5D) => {
                    self.i += 1;
                    return Ok(());
                }
                _ => return falha(Msg::VirgulaOuColchete, self.i),
            }
        }
    }
}

/// `CalculateFileLocation`: linha e coluna (a partir de 1) da posição.
fn linha_coluna(u: &[u16], pos: usize) -> (usize, usize) {
    let (mut linha, mut inicio, mut i) = (1, 0, 0);
    while i < pos {
        match u[i] {
            0x0A => {
                linha += 1;
                inicio = i + 1;
            }
            0x0D => {
                if u.get(i + 1) == Some(&0x0A) {
                    i += 1;
                }
                linha += 1;
                inicio = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    (linha, pos - inicio + 1)
}

/// `None` se o `JSON.parse` aceita o texto; senão, o `message` do `SyntaxError`.
pub fn erro_json_v8(texto: &str) -> Option<String> {
    let u: Vec<u16> = texto.encode_utf16().collect();
    let mut l = Leitor { u: &u, i: 0 };
    let resultado = l.valor().and_then(|()| {
        l.pular_espaco();
        if l.i < u.len() { falha(Msg::SobraDepois, l.i) } else { Ok(()) }
    });
    let Falha { msg, pos } = resultado.err()?;
    let (linha, coluna) = linha_coluna(&u, pos);
    let onde = format!("at position {pos} (line {linha} column {coluna})");
    let modelo = match msg {
        Msg::FimInesperado => return Some("Unexpected end of JSON input".into()),
        Msg::Token => return Some(token_inesperado(texto, &u, pos)),
        Msg::Numero => "Unexpected number",
        Msg::Texto => "Unexpected string",
        Msg::NomeOuChave => "Expected property name or '}'",
        Msg::NomeEntreAspas => "Expected double-quoted property name",
        Msg::DoisPontos => "Expected ':' after property name",
        Msg::VirgulaOuChave => "Expected ',' or '}' after property value",
        Msg::VirgulaOuColchete => "Expected ',' or ']' after array element",
        Msg::TextoAberto => "Unterminated string",
        Msg::Controle => "Bad control character in string literal",
        Msg::UnicodeRuim => "Bad Unicode escape",
        Msg::EscapeRuim => "Bad escaped character",
        Msg::SemNumeroAposMenos => "No number after minus sign",
        Msg::ExpoenteSemNumero => "Exponent part is missing a number",
        Msg::FracaoAberta => "Unterminated fractional number",
        Msg::SobraDepois => return Some(format!("Unexpected non-whitespace character after JSON {onde}")),
    };
    Some(format!("{modelo} in JSON {onde}"))
}

/// `Unexpected token`: a fonte especial inteira, ou o caractere e o recorte de contexto. Um
/// surrogate solto (caractere ou corte no meio de um par) vira U+FFFD aqui; o Node escaparia
/// `\udXXX` na resposta (D5).
fn token_inesperado(texto: &str, u: &[u16], pos: usize) -> String {
    if ESPECIAIS.contains(&texto) {
        return format!("\"{texto}\" is not valid JSON");
    }
    let c = String::from_utf16_lossy(&u[pos..=pos]);
    let n = u.len();
    let (antes, ini, fim, depois) = if n < CONTEXTO * 2 + 1 {
        ("", 0, n, "")
    } else if pos < CONTEXTO {
        ("", 0, pos + CONTEXTO, "...")
    } else if pos < n - CONTEXTO {
        ("...", pos - CONTEXTO, pos + CONTEXTO, "...")
    } else {
        ("...", pos - CONTEXTO, n, "")
    };
    let recorte = String::from_utf16_lossy(&u[ini..fim]);
    format!("Unexpected token '{c}', {antes}\"{recorte}\"{depois} is not valid JSON")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn json_v8_igual_ao_node() {
        let caminho = concat!(env!("CARGO_MANIFEST_DIR"), "/../f3/json-v8-casos.json");
        let bruto = std::fs::read_to_string(caminho).expect("rode node rust/f3/json-v8-casos.mjs");
        let v: serde_json::Value = serde_json::from_str(&bruto).unwrap();
        let mut conferidos = 0;
        let mut erros = Vec::new();
        for caso in v["casos"].as_array().unwrap() {
            let texto = caso["texto"].as_str().unwrap();
            let esperado = caso["erro"].as_str();
            if esperado == Some("D5") {
                continue;
            }
            let obtido = erro_json_v8(texto);
            if obtido.as_deref() != esperado {
                erros.push(format!("{texto:?}\n  node: {esperado:?}\n  rust: {obtido:?}"));
            }
            conferidos += 1;
        }
        assert!(erros.is_empty(), "{} de {conferidos} diferentes:\n{}", erros.len(), erros.join("\n"));
        assert!(conferidos > 200);
    }
}
