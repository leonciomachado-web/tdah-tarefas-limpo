//! JS value semantics over `serde_json::Value`: property reads, coercions and comparisons.

use crate::js;
use serde_json::{Map, Value};

/// A JS value seen through its JSON transport (markers for `undefined`, numbers and dates).
pub enum J<'a> {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(&'a [Value]),
    Obj(&'a Map<String, Value>),
    /// A `Date`, as epoch milliseconds (NaN when invalid).
    Date(f64),
}

pub fn kind(v: &Value) -> J<'_> {
    match v {
        Value::Null => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Number(n) => J::Num(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => J::Str(s.clone()),
        Value::Array(a) => J::Arr(a),
        Value::Object(o) => {
            if js::is_undefined(v) {
                return J::Undef;
            }
            if o.len() == 1 {
                if let Some(n) = js::as_number(v) {
                    return J::Num(n);
                }
                if let Some(Value::String(d)) = o.get("$date") {
                    return J::Date(super::datas::from_iso(d));
                }
                if let Some(units) = js::string_units(v) {
                    return J::Str(String::from_utf16_lossy(&units));
                }
            }
            J::Obj(o)
        }
    }
}

pub fn is_nullish(v: &Value) -> bool {
    matches!(kind(v), J::Undef | J::Null)
}

fn type_error(prop: &str, v: &Value) -> String {
    let what = if matches!(kind(v), J::Null) {
        "null"
    } else {
        "undefined"
    };
    format!("TypeError: Cannot read properties of {what} (reading '{prop}')")
}

/// `v.key`: `TypeError` on `null` and `undefined`, `undefined` on a missing property.
pub fn get(v: &Value, key: &str) -> Result<Value, String> {
    Ok(match kind(v) {
        J::Undef | J::Null => return Err(type_error(key, v)),
        J::Obj(o) => o.get(key).cloned().unwrap_or_else(js::undefined),
        J::Arr(a) => match key.parse::<usize>() {
            Ok(i) if i.to_string() == key => a.get(i).cloned().unwrap_or_else(js::undefined),
            _ if key == "length" => js::number(a.len() as f64),
            _ => js::undefined(),
        },
        J::Str(s) if key == "length" => js::number(s.encode_utf16().count() as f64),
        _ => js::undefined(),
    })
}

pub fn truthy(v: &Value) -> bool {
    match kind(v) {
        J::Undef | J::Null => false,
        J::Bool(b) => b,
        J::Num(n) => n != 0.0 && !n.is_nan(),
        J::Str(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS `String.prototype.trim` whitespace.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn str_to_num(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return if rest.is_empty() {
                f64::NAN
            } else {
                rest.chars()
                    .try_fold(0.0, |acc, c| {
                        c.to_digit(radix)
                            .map(|d| acc * f64::from(radix) + f64::from(d))
                    })
                    .unwrap_or(f64::NAN)
            };
        }
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    let b = body.as_bytes();
    let digits = |from: usize| b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int = digits(0);
    let mut i = int;
    let mut frac = 0;
    if b.get(i) == Some(&b'.') {
        frac = digits(i + 1);
        i += 1 + frac;
    }
    if int + frac == 0 {
        return f64::NAN;
    }
    if matches!(b.get(i), Some(b'e' | b'E')) {
        let mut j = i + 1;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let e = digits(j);
        if e == 0 {
            return f64::NAN;
        }
        i = j + e;
    }
    if i != b.len() {
        return f64::NAN;
    }
    body.parse::<f64>().map_or(f64::NAN, |n| sign * n)
}

/// JS `String(v)` / template-literal conversion.
pub fn to_str(v: &Value) -> String {
    match kind(v) {
        J::Undef => "undefined".into(),
        J::Null => "null".into(),
        J::Bool(b) => b.to_string(),
        J::Num(n) => js::number_to_string(n),
        J::Str(s) => s,
        J::Arr(a) => a
            .iter()
            .map(|e| {
                if is_nullish(e) {
                    String::new()
                } else {
                    to_str(e)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        J::Obj(_) => "[object Object]".into(),
        J::Date(_) => "Invalid Date".into(),
    }
}

/// JS `Number(v)`.
pub fn to_num(v: &Value) -> f64 {
    match kind(v) {
        J::Undef | J::Obj(_) => f64::NAN,
        J::Null => 0.0,
        J::Bool(b) => f64::from(u8::from(b)),
        J::Num(n) | J::Date(n) => n,
        J::Str(s) => str_to_num(&s),
        J::Arr(_) => str_to_num(&to_str(v)),
    }
}

pub fn utf16_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// JS `a < b` (abstract relational comparison) for loosely typed values.
pub fn lt(a: &Value, b: &Value) -> bool {
    let prim = |v: &Value| match kind(v) {
        J::Arr(_) | J::Obj(_) => Value::String(to_str(v)),
        _ => v.clone(),
    };
    let (a, b) = (prim(a), prim(b));
    match (kind(&a), kind(&b)) {
        (J::Str(x), J::Str(y)) => utf16_cmp(&x, &y).is_lt(),
        _ => to_num(&a) < to_num(&b),
    }
}

/// JS `a === "text"`.
pub fn is_str(v: &Value, text: &str) -> bool {
    matches!(kind(v), J::Str(s) if s == text)
}

/// `Math.min` of two numbers: NaN wins and `-0` is below `0`.
pub fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == 0.0 && b == 0.0 {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}

/// `x.getTime()`: only a `Date` has it.
pub fn get_time(v: &Value) -> Result<f64, String> {
    match kind(v) {
        J::Date(ms) => Ok(ms),
        J::Undef | J::Null => Err(type_error("getTime", v)),
        _ => Err("TypeError: getTime is not a function".into()),
    }
}

/// A JS `Date` value for the output (`NaN` is an invalid date).
pub fn date_value(ms: f64) -> Value {
    serde_json::json!({ "$date": super::datas::to_iso(ms) })
}

/// JS `a === b` for loosely typed values (objects never compare equal here).
pub fn strict_eq(a: &Value, b: &Value) -> bool {
    match (kind(a), kind(b)) {
        (J::Undef, J::Undef) | (J::Null, J::Null) => true,
        (J::Bool(x), J::Bool(y)) => x == y,
        (J::Num(x), J::Num(y)) => x == y,
        (J::Str(x), J::Str(y)) => x == y,
        _ => false,
    }
}
