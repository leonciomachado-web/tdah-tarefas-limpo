//! paginacaoTarefas: stable order and opaque cursors.

use super::dynv::{self, J, get, get_time, is_nullish, is_str, kind};
use crate::js;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use icu_collator::options::CollatorOptions;
use icu_collator::{Collator, CollatorPreferences};
use icu_locale::locale;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;

const SEM_DATA: &str = "9999-99-99";

thread_local! {
    static COLLATOR: Option<Collator> = Collator::try_new(
        CollatorPreferences::from(locale!("en-US")),
        CollatorOptions::default(),
    ).ok().map(|c| c.static_to_owned());
}

/// `a.localeCompare(b)` with the default collation.
fn locale_compare(a: &str, b: &str) -> f64 {
    let ord = COLLATOR.with(|c| {
        c.as_ref()
            .map_or_else(|| a.cmp(b), |c| c.as_borrowed().compare(a, b))
    });
    match ord {
        Ordering::Less => -1.0,
        Ordering::Equal => 0.0,
        Ordering::Greater => 1.0,
    }
}

fn data_ou_padrao(v: &Value) -> String {
    if is_nullish(v) {
        SEM_DATA.into()
    } else {
        dynv::to_str(v)
    }
}

pub fn comparar(a: &Value, b: &Value) -> Result<f64, String> {
    let done = |v: &Value| Ok::<_, String>(f64::from(u8::from(is_str(&get(v, "status")?, "done"))));
    let (da, db) = (done(a)?, done(b)?);
    if da - db != 0.0 {
        return Ok(da - db);
    }
    for key in ["plannedFor", "deadline"] {
        let (x, y) = (get(a, key)?, get(b, key)?);
        let r = locale_compare(&data_ou_padrao(&x), &data_ou_padrao(&y));
        if r != 0.0 {
            return Ok(r);
        }
    }
    let (oa, ob) = (get(a, "order")?, get(b, "order")?);
    if !dynv::strict_eq(&oa, &ob) {
        return Ok(dynv::to_num(&oa) - dynv::to_num(&ob));
    }
    let c = get_time(&get(a, "createdAt")?)? - get_time(&get(b, "createdAt")?)?;
    if c != 0.0 {
        return Ok(c);
    }
    let (ia, ib) = (get(a, "id")?, get(b, "id")?);
    Ok(if dynv::lt(&ia, &ib) {
        -1.0
    } else if dynv::lt(&ib, &ia) {
        1.0
    } else {
        0.0
    })
}

pub fn ordenar(lista: &Value) -> Result<Vec<Value>, String> {
    let mut items: Vec<Value> = match kind(lista) {
        J::Arr(a) => a.to_vec(),
        J::Str(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
        _ => return Err("TypeError: lista is not iterable".into()),
    };
    let erro: RefCell<Option<String>> = RefCell::new(None);
    let parou = Cell::new(false);
    js::sort(&mut items, |a, b| {
        if parou.get() {
            return 0.0;
        }
        let ordem = comparar(a, b).unwrap_or_else(|e| {
            parou.set(true);
            *erro.borrow_mut() = Some(e);
            0.0
        });
        // V8 reads a NaN answer from the comparator as 0.
        if ordem.is_nan() { 0.0 } else { ordem }
    });
    match erro.into_inner() {
        Some(e) => Err(e),
        None => Ok(items),
    }
}

pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

/// `JSON.stringify` of a value inside an array (`undefined` becomes `null`).
pub fn stringify(v: &Value) -> String {
    match kind(v) {
        J::Undef | J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) if n.is_finite() => js::number_to_string(n),
        J::Num(_) => "null".into(),
        J::Str(s) => quote(&s),
        J::Date(ms) if ms.is_nan() => "null".into(),
        J::Date(ms) => quote(&super::datas::to_iso(ms)),
        J::Arr(a) => format!(
            "[{}]",
            a.iter().map(stringify).collect::<Vec<_>>().join(",")
        ),
        J::Obj(o) => {
            let fields: Vec<String> = o
                .iter()
                .filter(|(_, v)| !matches!(kind(v), J::Undef))
                .map(|(k, v)| format!("{}:{}", quote(k), stringify(v)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
    }
}

pub fn codificar_cursor(c: &Value) -> Result<String, String> {
    let feito = f64::from(u8::from(is_str(&get(c, "status")?, "done")));
    let planned = get(c, "plannedFor")?;
    let deadline = get(c, "deadline")?;
    let order = get(c, "order")?;
    let criada = get_time(&get(c, "createdAt")?)?;
    let id = get(c, "id")?;
    let dados = [
        js::number_to_string(feito),
        stringify(&planned),
        stringify(&deadline),
        stringify(&order),
        stringify(&js::number(criada)),
        stringify(&id),
    ];
    Ok(URL_SAFE_NO_PAD.encode(format!("[{}]", dados.join(",")).as_bytes()))
}

/// Node's lenient `Buffer.from(text, "base64url")`: skips foreign characters, stops at `=`.
fn base64_leniente(text: &str) -> Vec<u8> {
    let mut out = vec![];
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.chars() {
        let v = match c {
            'A'..='Z' => c as u32 - 65,
            'a'..='z' => c as u32 - 97 + 26,
            '0'..='9' => c as u32 - 48 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            '=' => break,
            _ => continue,
        };
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xff) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn data_ou_nulo(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => {
            let b = s.as_bytes();
            b.len() == 10
                && b.iter().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        *c == b'-'
                    } else {
                        c.is_ascii_digit()
                    }
                })
        }
        _ => false,
    }
}

fn invalido() -> String {
    "CursorInvalidoError: Cursor inválido.".into()
}

pub fn decodificar_cursor(cursor: &str) -> Result<Value, String> {
    let bytes = base64_leniente(cursor);
    let d: Value =
        serde_json::from_str(&String::from_utf8_lossy(&bytes)).map_err(|_| invalido())?;
    let Value::Array(d) = d else {
        return Err(invalido());
    };
    let [feito, planned, deadline, order, criada, id] = d.as_slice() else {
        return Err(invalido());
    };
    let num = |v: &Value| v.as_f64().filter(|n| n.is_finite());
    let feito = num(feito)
        .filter(|n| *n == 0.0 || *n == 1.0)
        .ok_or_else(invalido)?;
    if !data_ou_nulo(planned) || !data_ou_nulo(deadline) {
        return Err(invalido());
    }
    let (order, criada) = (
        num(order).ok_or_else(invalido)?,
        num(criada).ok_or_else(invalido)?,
    );
    let Value::String(id_s) = id else {
        return Err(invalido());
    };
    let len = id_s.encode_utf16().count();
    if !(1..=64).contains(&len) {
        return Err(invalido());
    }
    Ok(json!({
        "id": id,
        "status": if feito == 1.0 { "done" } else { "todo" },
        "plannedFor": planned,
        "deadline": deadline,
        "order": js::number(order),
        "createdAt": dynv::date_value(super::datas::time_clip(criada)),
    }))
}

pub fn limite_efetivo(limite: Option<f64>) -> f64 {
    match limite {
        Some(l) if l.is_finite() && l.fract() == 0.0 && l >= 1.0 => l.min(200.0),
        _ => 50.0,
    }
}
