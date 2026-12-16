//! Escritor de JSON que imprime como o `JSON.stringify` do JS, para as rotas cujo corpo tem
//! números fracionários ou texto UTF-16 (`GET /api/sessoes`).
//!
//! Por que não o serde: o `serde_json` imprime `3e-6` onde o JS imprime `0.000003`, e um
//! `String` do Rust não guarda um surrogate solitário (o JS imprime `"\udxxx"`).

use tarefas_transcripts::datas;

/// `Number.prototype.toString` (ECMA-262, Number::toString), que o `JSON.stringify` usa para
/// número finito. Não finito vira `null`. Os dígitos mais curtos vêm do `{:e}` do Rust.
pub fn numero(v: f64) -> String {
    if !v.is_finite() {
        return "null".to_string();
    }
    if v == 0.0 {
        return "0".to_string(); // -0 também
    }
    let e = format!("{:e}", v.abs());
    let (mantissa, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let digitos: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digitos.len() as i32;
    let n = exp.parse::<i32>().unwrap_or(0) + 1;
    let mut s = String::new();
    if v < 0.0 {
        s.push('-');
    }
    if k <= n && n <= 21 {
        s.push_str(&digitos);
        s.extend(std::iter::repeat_n('0', (n - k) as usize));
    } else if 0 < n && n <= 21 {
        s.push_str(&digitos[..n as usize]);
        s.push('.');
        s.push_str(&digitos[n as usize..]);
    } else if -6 < n && n <= 0 {
        s.push_str("0.");
        s.extend(std::iter::repeat_n('0', (-n) as usize));
        s.push_str(&digitos);
    } else {
        s.push_str(&digitos[..1]);
        if k > 1 {
            s.push('.');
            s.push_str(&digitos[1..]);
        }
        s.push('e');
        s.push(if n > 0 { '+' } else { '-' });
        s.push_str(&(n - 1).abs().to_string());
    }
    s
}

fn escapar_unidade(saida: &mut String, u: u16) {
    match u {
        0x22 => saida.push_str("\\\""),
        0x5c => saida.push_str("\\\\"),
        0x08 => saida.push_str("\\b"),
        0x0c => saida.push_str("\\f"),
        0x0a => saida.push_str("\\n"),
        0x0d => saida.push_str("\\r"),
        0x09 => saida.push_str("\\t"),
        _ => saida.push_str(&format!("\\u{u:04x}")),
    }
}

/// Texto UTF-16 como o `JSON.stringify`: `"` e `\`, controles (`\b \t \n \f \r` curtos, o resto
/// `\u00xx`), surrogate solitário `\udxxx` em minúsculas; o resto sai literal.
pub fn texto16(saida: &mut String, unidades: &[u16]) {
    saida.push('"');
    for r in char::decode_utf16(unidades.iter().copied()) {
        match r {
            Ok(c) if (c as u32) < 0x20 || c == '"' || c == '\\' => escapar_unidade(saida, c as u16),
            Ok(c) => saida.push(c),
            Err(e) => saida.push_str(&format!("\\u{:04x}", e.unpaired_surrogate())),
        }
    }
    saida.push('"');
}

pub fn texto(saida: &mut String, s: &str) {
    saida.push('"');
    for c in s.chars() {
        if (c as u32) < 0x20 || c == '"' || c == '\\' {
            escapar_unidade(saida, c as u16);
        } else {
            saida.push(c);
        }
    }
    saida.push('"');
}

/// `Date.prototype.toJSON`: instante em ms já passado pelo `TimeClip`; inválido vira `null`.
pub fn data(saida: &mut String, ms: Option<f64>) {
    match ms.map(datas::time_clip) {
        Some(m) if !m.is_nan() => texto(saida, &datas::to_iso(m)),
        _ => saida.push_str("null"),
    }
}

/// Objeto JSON com as chaves na ordem em que são escritas.
pub struct Objeto<'a> {
    saida: &'a mut String,
    vazio: bool,
}

impl<'a> Objeto<'a> {
    pub fn novo(saida: &'a mut String) -> Self {
        saida.push('{');
        Objeto { saida, vazio: true }
    }

    /// Escreve `"chave":` e devolve o buffer para o valor.
    pub fn chave(&mut self, k: &str) -> &mut String {
        if !self.vazio {
            self.saida.push(',');
        }
        self.vazio = false;
        texto(self.saida, k);
        self.saida.push(':');
        self.saida
    }

    pub fn chave16(&mut self, k: &[u16]) -> &mut String {
        if !self.vazio {
            self.saida.push(',');
        }
        self.vazio = false;
        texto16(self.saida, k);
        self.saida.push(':');
        self.saida
    }

    pub fn num(&mut self, k: &str, v: f64) {
        let n = numero(v);
        self.chave(k).push_str(&n);
    }

    pub fn num_ou_null(&mut self, k: &str, v: Option<f64>) {
        let n = v.map_or_else(|| "null".to_string(), numero);
        self.chave(k).push_str(&n);
    }

    pub fn booleano(&mut self, k: &str, v: bool) {
        self.chave(k).push_str(if v { "true" } else { "false" });
    }

    pub fn texto(&mut self, k: &str, v: Option<&str>) {
        let s = self.chave(k);
        match v {
            Some(t) => texto(s, t),
            None => s.push_str("null"),
        }
    }

    pub fn texto16(&mut self, k: &str, v: Option<&[u16]>) {
        let s = self.chave(k);
        match v {
            Some(t) => texto16(s, t),
            None => s.push_str("null"),
        }
    }

    pub fn data(&mut self, k: &str, ms: Option<f64>) {
        let s = self.chave(k);
        data(s, ms);
    }

    pub fn fim(self) {
        self.saida.push('}');
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn numero_como_o_js() {
        for (v, js) in [
            (5.0, "5"),
            (-0.0, "0"),
            (0.1, "0.1"),
            (3e-6, "0.000003"),
            (1e-7, "1e-7"),
            (1.5e-7, "1.5e-7"),
            (123.456, "123.456"),
            (1e21, "1e+21"),
            (1.2e21, "1.2e+21"),
            (1e20, "100000000000000000000"),
            (-2.5, "-2.5"),
            (0.000001, "0.000001"),
            (12345678.9, "12345678.9"),
            (f64::NAN, "null"),
            (f64::INFINITY, "null"),
            (0.1 + 0.2, "0.30000000000000004"),
        ] {
            assert_eq!(numero(v), js, "{v}");
        }
    }

    #[test]
    fn texto_como_o_js() {
        let mut s = String::new();
        let mut u: Vec<u16> = "a\"\\\u{1}\n\u{7f}é😀".encode_utf16().collect();
        u.push(0xd800);
        texto16(&mut s, &u);
        assert_eq!(s, "\"a\\\"\\\\\\u0001\\n\u{7f}é😀\\ud800\"");
    }
}
