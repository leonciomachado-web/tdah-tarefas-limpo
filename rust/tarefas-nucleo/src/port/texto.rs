//! sanitizar, checkinManha, digest, icsFeed, coresAureas, capacity.

use super::dynv::{self, J, get, is_str, js_trim, kind, to_num, to_str, truthy};
use crate::{js, utf16};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

// ---- sanitizar ----

fn is_control(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}'
        | '\u{fff9}'..='\u{fffb}')
}

pub fn limpar_linha(s: &str) -> String {
    let mut out = String::new();
    let mut prev_space = false;
    for c in s.nfc() {
        let c = if matches!(c, '\r' | '\n' | '\t') || is_control(c) {
            ' '
        } else {
            c
        };
        if c == ' ' && prev_space {
            continue;
        }
        prev_space = c == ' ';
        out.push(c);
    }
    js_trim(&out).to_string()
}

pub fn limpar_texto(s: &str) -> String {
    let unified = s
        .nfc()
        .collect::<String>()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    js_trim(
        &unified
            .chars()
            .filter(|c| !is_control(*c))
            .collect::<String>(),
    )
    .to_string()
}

const LIMITE_CAMINHO: usize = 500;

pub fn validar_source_path(p: &str) -> Result<String, String> {
    let proibido = |c: char| {
        matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
            || "\"<>|*?`$;{}".contains(c)
    };
    if p.chars().any(proibido) {
        return Err("Error: sourcePath tem caractere inválido (controle, aspas, < > | * ? ` $ ; { } ou marca invisível)".into());
    }
    let t = js_trim(p);
    if t.encode_utf16().count() > LIMITE_CAMINHO {
        return Err(format!(
            "Error: sourcePath longo demais (máximo {LIMITE_CAMINHO} caracteres)"
        ));
    }
    let b = t.as_bytes();
    let sem_drive = if b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && matches!(b[2], b'\\' | b'/')
    {
        &t[2..]
    } else {
        t
    };
    if sem_drive.contains(':') {
        return Err("Error: sourcePath tem ':' fora da letra do drive".into());
    }
    if b.len() >= 2 && matches!(b[0], b'\\' | b'/') && matches!(b[1], b'\\' | b'/') {
        return Err("Error: sourcePath não pode ser caminho UNC nem de dispositivo".into());
    }
    Ok(t.to_string())
}

// ---- checkinManha ----

pub fn interpretar_resposta_checkin_manha(texto: &str) -> Option<String> {
    let n: String = js_trim(texto)
        .to_lowercase()
        .nfd()
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    matches!(n.as_str(), "normal" | "disfuncao").then_some(n)
}

// ---- digest ----

pub fn montar_digest(input: &Value) -> Result<Option<String>, String> {
    let mut partes = vec![];
    let mut add = |key: &str, label: &str, needs_truthy: bool| -> Result<(), String> {
        let v = get(input, key)?;
        if (!needs_truthy || truthy(&v)) && to_num(&v) > 0.0 {
            partes.push(format!("{label}: {}", to_str(&v)));
        }
        Ok(())
    };
    add("atrasadas", "Atrasadas", false)?;
    add("hoje", "Hoje", false)?;
    add("recorrenciasDevidasHoje", "Recorrentes hoje", false)?;
    add("sugestoesPendentes", "Sugestões esperando", false)?;
    add("tarefasEstagnadasCount", "Estagnadas 30+ dias", true)?;
    add("emailDigestPendentes", "E-mails no digest", true)?;
    Ok((!partes.is_empty()).then(|| partes.join(". ") + "."))
}

// ---- icsFeed ----

fn escapar_ics(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            _ => out.push(c),
        }
    }
    out
}

fn formatar_data_ics(data: &Value, hhmm: Option<&Value>) -> Result<String, String> {
    let J::Str(d) = kind(data) else {
        return Err("TypeError: data.replace is not a function".into());
    };
    let sem_traco = d.replace('-', "");
    let Some(hhmm) = hhmm else {
        return Ok(sem_traco);
    };
    let J::Str(h) = kind(hhmm) else {
        return Err("TypeError: hhmm.split is not a function".into());
    };
    let mut parts = h.split(':');
    let hh = parts.next().unwrap_or_default();
    let mm = parts.next().unwrap_or("undefined");
    Ok(format!("{sem_traco}T{hh}{mm}00"))
}

pub fn gerar_feed_ics(tasks: &Value) -> Result<String, String> {
    let items: Vec<Value> = match kind(tasks) {
        J::Arr(a) => a.to_vec(),
        J::Str(s) => s.chars().map(|c| Value::String(c.to_string())).collect(),
        _ => return Err("TypeError: tasks is not iterable".into()),
    };
    let mut linhas: Vec<String> = [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//tarefas//feed-saida//PT",
        "CALSCALE:GREGORIAN",
    ]
    .map(String::from)
    .into();
    for t in &items {
        let deadline = get(t, "deadline")?;
        if !truthy(&deadline) {
            continue;
        }
        linhas.push("BEGIN:VEVENT".into());
        linhas.push(format!("UID:{}@tarefas.local", to_str(&get(t, "id")?)));
        let resumo = format!(
            "[{}] {}",
            to_str(&get(t, "workspace")?),
            to_str(&get(t, "title")?)
        );
        linhas.push(format!("SUMMARY:{}", escapar_ics(&resumo)));
        let hora = get(t, "deadlineTime")?;
        if truthy(&hora) {
            linhas.push(format!(
                "DTSTART:{}",
                formatar_data_ics(&deadline, Some(&hora))?
            ));
        } else {
            linhas.push(format!(
                "DTSTART;VALUE=DATE:{}",
                formatar_data_ics(&deadline, None)?
            ));
        }
        linhas.push("END:VEVENT".into());
    }
    linhas.push("END:VCALENDAR".into());
    Ok(linhas.join("\r\n") + "\r\n")
}

// ---- capacity ----

fn tem_hora(t: &Value) -> Result<bool, String> {
    Ok(!dynv::is_nullish(&get(t, "plannedTime")?))
}

pub fn carga_min(tasks: &[Value]) -> Result<f64, String> {
    let mut soma = 0.0;
    for t in tasks {
        if tem_hora(t)? || is_str(&get(t, "status")?, "waiting") {
            continue;
        }
        // Evento de dia inteiro do calendário externo: só informa.
        if get(t, "externo")? == Value::Bool(true) {
            continue;
        }
        let est = get(t, "estimateMin")?;
        soma += if dynv::is_nullish(&est) {
            30.0
        } else {
            to_num(&est)
        };
    }
    Ok(soma)
}

/// `minutosDoDia`: `hhmm.split(":").map(Number)` then `h * 60 + m`. Only a string has `split`;
/// a missing second part is `undefined`, so `m` is NaN.
fn minutos_do_dia(hhmm: &Value) -> Result<f64, String> {
    match kind(hhmm) {
        J::Str(s) => {
            let mut partes = s.split(':').map(|p| to_num(&Value::String(p.into())));
            let h = partes.next().unwrap_or(f64::NAN);
            let m = partes.next().unwrap_or(f64::NAN);
            Ok(h * 60.0 + m)
        }
        J::Undef | J::Null => Err("TypeError: Cannot read properties of undefined (reading 'split')".into()),
        _ => Err("TypeError: hhmm.split is not a function".into()),
    }
}

/// The running sum of `reduce((soma, t) => soma + (t.estimateMin ?? 30), 0)`: JS `+` turns into
/// string concatenation as soon as an operand is a string, array or object.
enum Soma {
    Num(f64),
    Txt(String),
}

fn somar(soma: Soma, x: &Value) -> Soma {
    let numerico = match kind(x) {
        J::Num(n) | J::Date(n) => Some(n),
        J::Bool(b) => Some(f64::from(u8::from(b))),
        J::Null => Some(0.0),
        J::Undef => Some(f64::NAN),
        _ => None,
    };
    match (soma, numerico) {
        (Soma::Num(a), Some(n)) => Soma::Num(a + n),
        (Soma::Num(a), None) => Soma::Txt(js::number_to_string(a) + &to_str(x)),
        (Soma::Txt(a), _) => Soma::Txt(a + &to_str(x)),
    }
}

/// `HH:MM` em minutos; `None` para qualquer outra forma.
fn hora_certa(hora: &Value) -> Option<f64> {
    let b = hora.as_str()?.as_bytes();
    let d = |i: usize| b[i].is_ascii_digit().then(|| f64::from(b[i] - b'0'));
    if b.len() != 5 || b[2] != b':' {
        return None;
    }
    Some((d(0)? * 10.0 + d(1)?) * 60.0 + d(3)? * 10.0 + d(4)?)
}

/// Port of `minutosRepetidos`: o que a soma conta mais de uma vez quando há sobreposição.
fn minutos_repetidos(mut faixas: Vec<(f64, f64)>) -> f64 {
    faixas.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut repetidos = 0.0;
    let mut ocupado_ate = f64::NEG_INFINITY;
    for (inicio, fim) in faixas {
        if inicio < ocupado_ate {
            repetidos += fim.min(ocupado_ate) - inicio;
        }
        ocupado_ate = ocupado_ate.max(fim);
    }
    repetidos
}

/// Port of `capacidadeMin` (`lib/capacity.ts`).
pub fn capacidade_min(settings: &Value, tasks: &[Value]) -> Result<f64, String> {
    let fim = minutos_do_dia(&get(settings, "workEnd")?)?;
    let inicio = minutos_do_dia(&get(settings, "workStart")?)?;
    let jornada = fim - inicio - to_num(&get(settings, "lunchMin")?);
    let mut soma = Soma::Num(0.0);
    let mut faixas = Vec::new();
    for t in tasks {
        if !tem_hora(t)? || is_str(&get(t, "status")?, "waiting") {
            continue;
        }
        let est = get(t, "estimateMin")?;
        let est = if dynv::is_nullish(&est) { js::number(30.0) } else { est };
        if let (Some(inicio), J::Num(min)) = (hora_certa(&get(t, "plannedTime")?), kind(&est)) {
            if min.is_finite() && min > 0.0 {
                faixas.push((inicio, inicio + min));
            }
        }
        soma = somar(soma, &est);
    }
    let compromissos = match soma {
        Soma::Num(n) => n,
        Soma::Txt(s) => to_num(&Value::String(s)),
    };
    Ok(jornada - (compromissos - minutos_repetidos(faixas)))
}

pub fn percentual_carga(carga: f64, capacidade: f64) -> f64 {
    if capacidade <= 0.0 {
        100.0
    } else {
        js::math_round(carga / capacidade * 100.0)
    }
}

pub fn cor_da_carga(p: f64) -> &'static str {
    if p > 95.0 {
        "vermelho"
    } else if p >= 80.0 {
        "ambar"
    } else {
        "verde"
    }
}

// ---- coresAureas ----

const ANGULO_AUREO: f64 = 137.507_764_050_037_85;

pub fn matiz_aureo(indice: f64, base: Option<f64>) -> f64 {
    (((base.unwrap_or(250.0) + indice * ANGULO_AUREO) % 360.0) + 360.0) % 360.0
}

/// JS `Number.prototype.toString(16)` (V8's DoubleToRadixCString).
fn radix16(value: f64) -> String {
    if !value.is_finite() {
        return js::number_to_string(value);
    }
    if value == 0.0 {
        return "0".into();
    }
    const DIGITS: &[u8] = b"0123456789abcdef";
    let negative = value < 0.0;
    let value = value.abs();
    let mut integer = value.floor();
    let mut fraction = value - integer;
    let next = f64::from_bits(value.to_bits() + 1);
    let mut delta = (0.5 * (next - value)).max(f64::from_bits(1));
    let mut frac_digits: Vec<u8> = vec![];
    if fraction >= delta {
        loop {
            fraction *= 16.0;
            delta *= 16.0;
            let digit = fraction as usize;
            frac_digits.push(DIGITS[digit]);
            fraction -= digit as f64;
            if (fraction > 0.5 || (fraction == 0.5 && digit & 1 == 1)) && fraction + delta > 1.0 {
                loop {
                    let Some(c) = frac_digits.pop() else {
                        integer += 1.0;
                        break;
                    };
                    let d = (c as char).to_digit(16).unwrap_or(0) as usize;
                    if d + 1 < 16 {
                        frac_digits.push(DIGITS[d + 1]);
                        break;
                    }
                }
                break;
            }
            if fraction < delta {
                break;
            }
        }
    }
    let mut int_digits: Vec<u8> = vec![];
    while integer >= 2f64.powi(53) {
        integer /= 16.0;
        int_digits.push(b'0');
    }
    loop {
        let rem = integer % 16.0;
        int_digits.push(DIGITS[rem as usize]);
        integer = (integer - rem) / 16.0;
        if integer <= 0.0 {
            break;
        }
    }
    int_digits.reverse();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&String::from_utf8_lossy(&int_digits));
    if !frac_digits.is_empty() {
        out.push('.');
        out.push_str(&String::from_utf8_lossy(&frac_digits));
    }
    out
}

/// `[r, g, b]` array destructuring: the first three values of an iterable.
fn tres(v: &Value) -> Result<Vec<Value>, String> {
    let mut items: Vec<Value> = match kind(v) {
        J::Arr(a) => a.iter().take(3).cloned().collect(),
        J::Str(s) => s
            .chars()
            .take(3)
            .map(|c| Value::String(c.to_string()))
            .collect(),
        J::Null => return Err("TypeError: object null is not iterable".into()),
        _ => return Err("TypeError: object is not iterable".into()),
    };
    items.resize(3, js::undefined());
    Ok(items)
}

fn hex_de(v: &Value) -> Result<String, String> {
    let s = match kind(v) {
        J::Num(n) => radix16(n),
        J::Str(s) => s,
        J::Bool(b) => b.to_string(),
        J::Undef | J::Null => {
            return Err(
                "TypeError: Cannot read properties of undefined (reading 'toString')".into(),
            );
        }
        _ => to_str(v),
    };
    Ok(format!("{s:0>2}"))
}

pub fn rgb_para_hex(v: &Value) -> Result<String, String> {
    let parts: Result<Vec<String>, String> = tres(v)?.iter().map(hex_de).collect();
    Ok(format!("#{}", parts?.concat()))
}

fn parse_int16(units: &[u16]) -> f64 {
    let s = String::from_utf16_lossy(units);
    let t = js_trim(&s);
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    let digits: Vec<u32> = t.chars().map_while(|c| c.to_digit(16)).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let n = digits.iter().fold(0.0, |a, d| a * 16.0 + f64::from(*d));
    if neg { -n } else { n }
}

pub fn hex_para_rgb(hex: &str) -> Value {
    let units: Vec<u16> = hex.replacen('#', "", 1).encode_utf16().collect();
    Value::Array(
        [(0, 2), (2, 4), (4, 6)]
            .iter()
            .map(|&(a, b)| js::number(parse_int16(utf16::slice_units(&units, a, b))))
            .collect(),
    )
}

pub fn luminancia(v: &Value) -> Result<f64, String> {
    let lin = |x: &Value| {
        let c = to_num(x) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    let t = tres(v)?;
    Ok(0.2126 * lin(&t[0]) + 0.7152 * lin(&t[1]) + 0.0722 * lin(&t[2]))
}

fn lum_hex(hex: &str) -> f64 {
    luminancia(&hex_para_rgb(hex)).unwrap_or(f64::NAN)
}

pub fn contraste(a: &str, b: &str) -> f64 {
    let (la, lb) = (lum_hex(a), lum_hex(b));
    let (alto, baixo) = if la >= lb { (la, lb) } else { (lb, la) };
    (alto + 0.05) / (baixo + 0.05)
}

pub fn melhor_texto(fundo: &str) -> &'static str {
    if contraste(fundo, "#ffffff") >= contraste(fundo, "#000000") {
        "#ffffff"
    } else {
        "#000000"
    }
}

pub fn menor_separacao_de_matiz(m: &[f64]) -> f64 {
    let mut menor = 360.0;
    for i in 0..m.len() {
        for j in i + 1..m.len() {
            let d = (m[i] - m[j]).abs() % 360.0;
            menor = dynv::min(menor, if d > 180.0 { 360.0 - d } else { d });
        }
    }
    menor
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Casos gravados pelo próprio TS (`rust/f3/capacidade-casos.mjs`).
    #[test]
    fn capacidade_min_igual_ao_ts() {
        let doc: Value = serde_json::from_str(include_str!("../../../f3/capacidade-casos.json")).expect("json");
        let casos = doc["casos"].as_array().expect("casos");
        assert!(casos.len() >= 400);
        let mut falhas: Vec<String> = Vec::new();
        for c in casos {
            let tasks = c["tasks"].as_array().expect("tasks");
            let obtido = capacidade_min(&c["settings"], tasks);
            let esperado = &c["r"];
            let ok = if esperado.get("erro").is_some() {
                obtido.is_err()
            } else {
                let e = js::as_number(esperado).expect("numero");
                // Mesmos bits: NaN com NaN, e o sinal do zero conta.
                matches!(&obtido, Ok(o) if (o.is_nan() && e.is_nan()) || o.to_bits() == e.to_bits())
            };
            if !ok {
                falhas.push(format!("{} {}: obtido {obtido:?}, esperado {esperado}", c["settings"], c["tasks"]));
            }
        }
        assert!(falhas.is_empty(), "{} falhas:\n{}", falhas.len(), falhas.join("\n"));
    }

    #[test]
    fn evento_de_dia_inteiro_nao_soma_carga() {
        let evento = serde_json::json!({"plannedTime": null, "estimateMin": null, "status": "todo", "externo": true});
        let minha = serde_json::json!({"plannedTime": null, "estimateMin": null, "status": "todo"});
        assert_eq!(carga_min(&[evento.clone()]), Ok(0.0));
        assert_eq!(carga_min(&[evento, minha]), Ok(30.0));
    }
}
