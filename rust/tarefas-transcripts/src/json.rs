//! `JSON.parse` do V8, só o necessário para ler uma linha de transcript.
//!
//! Por que não `serde_json`: ele recusa o que o V8 aceita (`1e999` vira `Infinity` no JS,
//! escape de surrogate solitário, aninhamento acima de 128) e a linha mudaria de "válida" para
//! "descartada". Aqui as strings ficam em UTF-16 (`Vec<u16>`), como no JS, e chave repetida
//! vale a última. Iterativo: aninhamento fundo não estoura a pilha.
//!
//! Arrays não guardam o conteúdo (validado e jogado fora): nenhum campo lido mora num array, e
//! assim o `message.content` não fica na memória.

pub type Utf16 = Vec<u16>;

#[derive(Debug, Clone)]
pub enum Jv {
    Null,
    Bool(bool),
    Num(f64),
    Str(Utf16),
    /// Array, ou qualquer valor que ficou fora do que é guardado.
    Outro,
    Obj(Vec<(Utf16, Jv)>),
}

impl Jv {
    /// `valor.chave` do JS para um objeto; `None` faz o papel de `undefined`.
    pub fn get(&self, chave: &str) -> Option<&Jv> {
        match self {
            Jv::Obj(pares) => pares
                .iter()
                .rev()
                .find(|(k, _)| igual(k, chave))
                .map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&Utf16> {
        match self {
            Jv::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn num(&self) -> Option<f64> {
        match self {
            Jv::Num(n) => Some(*n),
            _ => None,
        }
    }
    /// `!!valor` do JS.
    pub fn verdadeiro(&self) -> bool {
        match self {
            Jv::Null => false,
            Jv::Bool(b) => *b,
            Jv::Num(n) => !(*n == 0.0 || n.is_nan()),
            Jv::Str(s) => !s.is_empty(),
            Jv::Outro | Jv::Obj(_) => true,
        }
    }
}

pub fn igual(a: &[u16], b: &str) -> bool {
    a.iter().copied().eq(b.encode_utf16())
}

pub fn utf16(s: &str) -> Utf16 {
    s.encode_utf16().collect()
}

enum Quadro {
    Arr,
    Obj {
        guardar: bool,
        pares: Vec<(Utf16, Jv)>,
        chave: Utf16,
    },
}

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.b.get(self.i) {
            self.i += 1;
        }
    }
    fn cur(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn hex4(&mut self) -> Option<u16> {
        let s = self.b.get(self.i..self.i + 4)?;
        let mut v = 0u16;
        for &c in s {
            v = v * 16 + (c as char).to_digit(16)? as u16;
        }
        self.i += 4;
        Some(v)
    }
    /// Lê uma string a partir da aspa de abertura. Sem `guardar`, só valida.
    fn string(&mut self, guardar: bool) -> Option<Utf16> {
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = self.cur()?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Some(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.cur()?;
                    self.i += 1;
                    let u = match e {
                        b'"' => 0x22,
                        b'\\' => 0x5c,
                        b'/' => 0x2f,
                        b'b' => 0x08,
                        b'f' => 0x0c,
                        b'n' => 0x0a,
                        b'r' => 0x0d,
                        b't' => 0x09,
                        b'u' => self.hex4()?,
                        _ => return None,
                    };
                    if guardar {
                        out.push(u);
                    }
                }
                0x00..=0x1f => return None,
                0x20..=0x7f => {
                    if guardar {
                        out.push(u16::from(c));
                    }
                    self.i += 1;
                }
                _ => {
                    // Texto já é UTF-8 válido (veio de `from_utf8_lossy`).
                    let largura = match c {
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let pedaco = self.b.get(self.i..self.i + largura)?;
                    let ch = std::str::from_utf8(pedaco).ok()?.chars().next()?;
                    if guardar {
                        let mut buf = [0u16; 2];
                        out.extend_from_slice(ch.encode_utf16(&mut buf));
                    }
                    self.i += ch.len_utf8();
                }
            }
        }
    }
    fn numero(&mut self, guardar: bool) -> Option<Jv> {
        let ini = self.i;
        if self.cur() == Some(b'-') {
            self.i += 1;
        }
        match self.cur()? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                while let Some(b'0'..=b'9') = self.cur() {
                    self.i += 1;
                }
            }
            _ => return None,
        }
        if self.cur() == Some(b'.') {
            self.i += 1;
            if !matches!(self.cur(), Some(b'0'..=b'9')) {
                return None;
            }
            while let Some(b'0'..=b'9') = self.cur() {
                self.i += 1;
            }
        }
        if let Some(b'e' | b'E') = self.cur() {
            self.i += 1;
            if let Some(b'+' | b'-') = self.cur() {
                self.i += 1;
            }
            if !matches!(self.cur(), Some(b'0'..=b'9')) {
                return None;
            }
            while let Some(b'0'..=b'9') = self.cur() {
                self.i += 1;
            }
        }
        if !guardar {
            return Some(Jv::Outro);
        }
        // O `parse` do Rust arredonda certo e dá infinito no estouro, como o JS.
        let txt = std::str::from_utf8(&self.b[ini..self.i]).ok()?;
        txt.parse::<f64>().ok().map(Jv::Num)
    }
    fn literal(&mut self, txt: &[u8], v: Jv) -> Option<Jv> {
        if self.b.get(self.i..self.i + txt.len())? == txt {
            self.i += txt.len();
            Some(v)
        } else {
            None
        }
    }
    /// Chave de objeto e o `:` depois dela; o cursor fica no início do valor.
    fn chave(&mut self, guardar: bool) -> Option<Utf16> {
        if self.cur() != Some(b'"') {
            return None;
        }
        let k = self.string(guardar)?;
        self.ws();
        if self.cur() != Some(b':') {
            return None;
        }
        self.i += 1;
        self.ws();
        Some(k)
    }
}

/// `JSON.parse(texto)`; `None` onde o JS lançaria `SyntaxError`.
pub fn parse(texto: &str) -> Option<Jv> {
    let mut p = P {
        b: texto.as_bytes(),
        i: 0,
    };
    let mut pilha: Vec<Quadro> = Vec::new();
    p.ws();
    loop {
        let guardar = match pilha.last() {
            None => true,
            Some(Quadro::Arr) => false,
            Some(Quadro::Obj { guardar, .. }) => *guardar,
        };
        let mut v = match p.cur()? {
            b'{' => {
                p.i += 1;
                p.ws();
                if p.cur() == Some(b'}') {
                    p.i += 1;
                    Jv::Obj(Vec::new())
                } else {
                    let chave = p.chave(guardar)?;
                    pilha.push(Quadro::Obj {
                        guardar,
                        pares: Vec::new(),
                        chave,
                    });
                    continue;
                }
            }
            b'[' => {
                p.i += 1;
                p.ws();
                if p.cur() == Some(b']') {
                    p.i += 1;
                    Jv::Outro
                } else {
                    pilha.push(Quadro::Arr);
                    continue;
                }
            }
            b'"' => {
                let s = p.string(guardar)?;
                if guardar { Jv::Str(s) } else { Jv::Outro }
            }
            b't' => p.literal(b"true", Jv::Bool(true))?,
            b'f' => p.literal(b"false", Jv::Bool(false))?,
            b'n' => p.literal(b"null", Jv::Null)?,
            b'-' | b'0'..=b'9' => p.numero(guardar)?,
            _ => return None,
        };
        // Valor completo: pendura no pai e fecha os pais que terminarem aqui.
        loop {
            p.ws();
            match pilha.last_mut() {
                None => {
                    return if p.i == p.b.len() { Some(v) } else { None };
                }
                Some(Quadro::Arr) => match p.cur()? {
                    b',' => {
                        p.i += 1;
                        p.ws();
                        break;
                    }
                    b']' => {
                        p.i += 1;
                        pilha.pop();
                        v = Jv::Outro;
                    }
                    _ => return None,
                },
                Some(Quadro::Obj {
                    guardar,
                    pares,
                    chave,
                }) => {
                    let g = *guardar;
                    if g {
                        pares.push((std::mem::take(chave), v));
                    }
                    match p.cur()? {
                        b',' => {
                            p.i += 1;
                            p.ws();
                            *chave = p.chave(g)?;
                            break;
                        }
                        b'}' => {
                            p.i += 1;
                            let Some(Quadro::Obj { pares, .. }) = pilha.pop() else {
                                unreachable!()
                            };
                            v = if g { Jv::Obj(pares) } else { Jv::Outro };
                        }
                        _ => return None,
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aceita_o_que_o_v8_aceita() {
        assert!(matches!(parse("1e999"), Some(Jv::Num(n)) if n == f64::INFINITY));
        assert!(matches!(parse(r#""\ud800""#), Some(Jv::Str(s)) if s == [0xd800]));
        let fundo = format!("{}{}", "[".repeat(200_000), "]".repeat(200_000));
        assert!(parse(&fundo).is_some());
        let v = parse(r#"{"a":1,"a":2}"#).unwrap();
        assert_eq!(v.get("a").and_then(Jv::num), Some(2.0));
        assert!(parse(" \t\r\n{} \r").is_some());
    }

    #[test]
    fn recusa_o_que_o_v8_recusa() {
        for t in [
            "", "\u{feff}{}", "01", "1.", ".5", "+1", "[1,]", "{\"a\":1,}", "'a'", "\"\t\"",
            "\"\\x\"", "\"\\u12\"", "tru", "{} x", "NaN", "{\"a\" 1}", "[", "{",
        ] {
            assert!(parse(t).is_none(), "{t:?}");
        }
    }
}
