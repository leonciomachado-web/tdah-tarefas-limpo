//! today, bucket, recurrence, prazoFatal.

use super::datas::{self, add_days, fields, parse_local, ymd_local};
use super::dynv::{self, J, get, is_nullish, kind, lt, to_num, to_str, truthy, utf16_cmp};
use super::pinned;
use crate::js;
use serde_json::{Value, json};

const MS_DIA: f64 = 86_400_000.0;

// ---- today ----

pub fn today_civil_date(now: &Value) -> Result<String, String> {
    let ms = if matches!(kind(now), J::Undef) {
        pinned::now_ms()
    } else {
        datas::time_clip(to_num(now))
    };
    datas::ymd_in_sao_paulo(ms).ok_or_else(|| "RangeError: Invalid time value".to_string())
}

fn hoje(today: Option<String>) -> Result<String, String> {
    match today {
        Some(t) => Ok(t),
        None => today_civil_date(&js::undefined()),
    }
}

pub fn is_overdue(due: &str, today: Option<String>) -> Result<bool, String> {
    Ok(utf16_cmp(due, &hoje(today)?).is_lt())
}

pub fn is_due_today(due: &str, today: Option<String>) -> Result<bool, String> {
    Ok(due == hoje(today)?)
}

fn data_civil_valida(d: &Value) -> bool {
    let J::Str(s) = kind(d) else { return false };
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let num = |a: usize, z: usize| s[a..z].parse::<i64>().unwrap_or(0);
    let (y, m, day) = (num(0, 4), num(5, 7), num(8, 10));
    (1..=12).contains(&m) && (1..=datas::days_in_month(y, m)).contains(&day)
}

pub fn validar_janela_agenda(from: &Value, to: &Value) -> Result<Value, String> {
    if !data_civil_valida(from) || !data_civil_valida(to) {
        return Err("Error: from e to devem ser datas validas no formato AAAA-MM-DD".into());
    }
    if lt(to, from) {
        return Err("Error: to nao pode ser anterior a from".into());
    }
    let utc = |v: &Value| {
        datas::parse(
            &to_str(v)
                .encode_utf16()
                .chain("T00:00:00Z".encode_utf16())
                .collect::<Vec<_>>(),
        )
    };
    let dias = (utc(to) - utc(from)) / MS_DIA + 1.0;
    if dias > 366.0 {
        return Err("Error: janela da agenda limitada a 366 dias".into());
    }
    Ok(json!({ "from": from, "to": to }))
}

pub fn proximo_dia_civil(d: &str) -> String {
    ymd_local(add_days(parse_local(&format!("{d}T00:00:00")), 1.0))
}

pub fn belongs_in_hoje(task: &Value, today: Option<String>) -> Result<bool, String> {
    let planned = get(task, "plannedFor")?;
    if truthy(&planned) {
        let t = hoje(today)?;
        let p = to_str(&planned);
        return Ok(matches!(kind(&planned), J::Str(_)) && p == t || lt(&planned, &Value::String(t)));
    }
    Ok(dynv::is_str(&get(task, "status")?, "doing"))
}

// ---- bucket ----

fn end_of_week(today: &str) -> String {
    let d = parse_local(&format!("{today}T00:00:00"));
    let Some(f) = fields(d) else {
        return datas::nan_ymd();
    };
    let dias = if f.weekday == 0 { 0 } else { 7 - f.weekday };
    ymd_local(add_days(d, dias as f64))
}

pub fn bucket_of(task: &Value, today: &str) -> Result<&'static str, String> {
    let planned = get(task, "plannedFor")?;
    let referencia = if is_nullish(&planned) {
        get(task, "deadline")?
    } else {
        planned
    };
    if !truthy(&referencia) {
        return Ok("sem_data");
    }
    let t = Value::String(today.to_string());
    if lt(&referencia, &t) {
        return Ok("atrasado");
    }
    if matches!(kind(&referencia), J::Str(ref s) if s == today) {
        return Ok("hoje");
    }
    let fim = Value::String(end_of_week(today));
    Ok(if lt(&fim, &referencia) {
        "depois"
    } else {
        "esta_semana"
    })
}

// ---- recurrence ----

fn para_date(d: &str) -> f64 {
    parse_local(&format!("{d}T00:00:00"))
}

fn diff_dias(a: &str, b: &str) -> f64 {
    js::math_round((para_date(b) - para_date(a)) / MS_DIA)
}

fn segunda_da_semana(d: &str) -> String {
    let data = para_date(d);
    let Some(f) = fields(data) else {
        return datas::nan_ymd();
    };
    let delta = if f.weekday == 0 { -6 } else { 1 - f.weekday };
    ymd_local(add_days(data, delta as f64))
}

pub fn should_do(data: &str, regra: &Value) -> Result<Value, String> {
    let start = get(regra, "startDate")?;
    if lt(&Value::String(data.to_string()), &start) {
        return Ok(json!(false));
    }
    let start_s = to_str(&start);
    let every = to_num(&get(regra, "everyX")?);
    let zero = |x: f64| json!(x % every == 0.0);
    let freq = get(regra, "frequency")?;
    let J::Str(freq) = kind(&freq) else {
        return Ok(js::undefined());
    };
    Ok(match freq.as_str() {
        "daily" => zero(diff_dias(&start_s, data)),
        "weekly" => {
            let dias = get(regra, "repeatDays")?;
            let tem = match kind(&dias) {
                J::Arr(a) => !a.is_empty(),
                J::Str(s) => !s.is_empty(),
                J::Undef | J::Null => false,
                J::Bool(b) => b,
                J::Num(n) => n != 0.0 && !n.is_nan(),
                _ => return Err("TypeError: regra.repeatDays.includes is not a function".into()),
            };
            if !tem {
                return Ok(json!(false));
            }
            let dow = fields(para_date(data))
                .map(|f| ["dom", "seg", "ter", "qua", "qui", "sex", "sab"][f.weekday as usize]);
            let incluso = match (kind(&dias), dow) {
                (J::Arr(a), Some(d)) => a.iter().any(|e| dynv::is_str(e, d)),
                (J::Str(s), d) => s.contains(d.unwrap_or("undefined")),
                _ => false,
            };
            if !incluso {
                return Ok(json!(false));
            }
            zero(diff_dias(&segunda_da_semana(&start_s), &segunda_da_semana(data)) / 7.0)
        }
        "monthly" | "yearly" => {
            let (a, b) = (fields(para_date(&start_s)), fields(para_date(data)));
            let (Some(a), Some(b)) = (a, b) else {
                return Ok(json!(false));
            };
            let anual = freq == "yearly";
            if b.day != a.day || (anual && b.month != a.month) {
                return Ok(json!(false));
            }
            let n = if anual {
                (b.year - a.year) as f64
            } else {
                ((b.year - a.year) * 12 + (b.month - a.month)) as f64
            };
            zero(n)
        }
        _ => js::undefined(),
    })
}

pub fn proximas_ocorrencias(
    regra: &Value,
    a_partir_de: &str,
    n: Option<f64>,
) -> Result<Vec<String>, String> {
    let n = n.unwrap_or(6.0);
    let start = get(regra, "startDate")?;
    let mut d = if lt(&Value::String(a_partir_de.to_string()), &start) {
        to_str(&start)
    } else {
        a_partir_de.to_string()
    };
    let mut resultado = vec![];
    let mut tentativas = 0;
    while (resultado.len() as f64) < n && tentativas < 400 {
        if truthy(&should_do(&d, regra)?) {
            resultado.push(d.clone());
        }
        d = proximo_dia_civil(&d);
        tentativas += 1;
    }
    Ok(resultado)
}

pub fn regra_de_task(task: &Value) -> Result<Option<Value>, String> {
    let (f, e, s) = (
        get(task, "frequency")?,
        get(task, "everyX")?,
        get(task, "startDate")?,
    );
    if !truthy(&f) || !truthy(&e) || !truthy(&s) {
        return Ok(None);
    }
    let dias = get(task, "repeatDays")?;
    let repeat = if truthy(&dias) {
        let parsed: Value =
            serde_json::from_str(&to_str(&dias)).map_err(|e| format!("SyntaxError: {e}"))?;
        js_object_order(parsed)
    } else {
        js::undefined()
    };
    Ok(Some(
        json!({ "frequency": f, "everyX": e, "startDate": s, "repeatDays": repeat }),
    ))
}

/// JS objects list integer-like keys first, in ascending order.
fn js_object_order(v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(js_object_order).collect()),
        Value::Object(o) => {
            let is_index = |k: &str| {
                k.parse::<u32>()
                    .is_ok_and(|n| n.to_string() == k && n != u32::MAX)
            };
            let (mut ints, rest): (Vec<_>, Vec<_>) = o.into_iter().partition(|(k, _)| is_index(k));
            ints.sort_by_key(|(k, _)| k.parse::<u32>().unwrap_or(0));
            Value::Object(
                ints.into_iter()
                    .chain(rest)
                    .map(|(k, v)| (k, js_object_order(v)))
                    .collect(),
            )
        }
        other => other,
    }
}

// ---- prazoFatal ----

pub fn eh_fatal(descricao: Option<&str>) -> bool {
    let Some(s) = descricao else { return false };
    let u: Vec<char> = s.chars().collect();
    u.windows(6).enumerate().any(|(i, w)| {
        w[0] == '#'
            && w[1..]
                .iter()
                .zip("fatal".chars())
                .all(|(a, b)| a.eq_ignore_ascii_case(&b))
            && !u
                .get(i + 6)
                .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_')
    })
}

fn momento_ms(t: &Value) -> Result<f64, String> {
    let dia = get(t, "deadline")?;
    let hora = get(t, "deadlineTime")?;
    let hora = if is_nullish(&hora) {
        "23:59".to_string()
    } else {
        to_str(&hora)
    };
    Ok(parse_local(&format!("{}T{hora}:00", to_str(&dia))))
}

pub fn momento_prazo(t: &Value) -> Result<f64, String> {
    momento_ms(t)
}

pub fn chave_estado(t: &Value) -> Result<String, String> {
    let id = to_str(&get(t, "id")?);
    let dl = to_str(&get(t, "deadline")?);
    let hora = get(t, "deadlineTime")?;
    let hora = if is_nullish(&hora) {
        "23:59".to_string()
    } else {
        to_str(&hora)
    };
    Ok(format!("{id}|{dl}T{hora}"))
}

const ORDEM: [&str; 3] = ["comecar", "confirmar", "ultima"];

fn horarios(t: &Value) -> Result<[f64; 3], String> {
    let prazo = momento_ms(t)?;
    let h = 3_600_000.0;
    Ok([7.0 * h, 3.0 * h, 1.5 * h].map(|d| datas::time_clip(prazo - d)))
}

pub fn horarios_degraus(t: &Value) -> Result<[f64; 3], String> {
    horarios(t)
}

pub fn liga_no_degrau(d: &str) -> bool {
    matches!(d, "confirmar" | "ultima")
}

pub fn degrau_devido(
    t: &Value,
    agora: &Value,
    enviados: &[String],
    ultimo_envio: Option<f64>,
) -> Result<Value, String> {
    let agora = dynv::get_time(agora)?;
    if agora >= momento_ms(t)? {
        return Ok(json!({ "disparar": null, "marcar": [] }));
    }
    let hs = horarios(t)?;
    let vencidos: Vec<&str> = (0..3)
        .filter(|&i| agora >= hs[i])
        .map(|i| ORDEM[i])
        .collect();
    let Some(&ultimo) = vencidos.last() else {
        return Ok(json!({ "disparar": null, "marcar": [] }));
    };
    let ja = |d: &str| enviados.iter().any(|e| e == d);
    if ja(ultimo) {
        let reenviar =
            ultimo_envio.is_some_and(|u| liga_no_degrau(ultimo) && agora - u >= 540_000.0);
        return Ok(json!({ "disparar": reenviar.then_some(ultimo), "marcar": [] }));
    }
    let marcar: Vec<&str> = vencidos.into_iter().filter(|d| !ja(d)).collect();
    Ok(json!({ "disparar": ultimo, "marcar": marcar }))
}

pub fn texto_alerta(d: &str, hora: &str, qtd: f64) -> Value {
    let plural = if qtd > 1.0 {
        format!(" ({} prazos)", js::number_to_string(qtd))
    } else {
        String::new()
    };
    let titulo = format!("PRAZO FATAL hoje {hora}{plural}");
    if d == "comecar" {
        return json!({ "titulo": titulo, "mensagem": "Hora de começar. Abra o Tarefas.", "fala": "" });
    }
    let conf = d == "confirmar";
    let mensagem = if conf {
        "Confirme que fez o envio. Abra o Tarefas."
    } else {
        "Última chamada. Abra o Tarefas agora."
    };
    let fala = format!(
        "Atenção. Você tem prazo fatal hoje às {}. {} Abra o aplicativo Tarefas e marque como concluída.",
        hora.replacen(':', " e ", 1),
        if conf {
            "Confirme que fez o envio."
        } else {
            "Esta é a última chamada."
        }
    );
    json!({ "titulo": titulo, "mensagem": mensagem, "fala": fala })
}
