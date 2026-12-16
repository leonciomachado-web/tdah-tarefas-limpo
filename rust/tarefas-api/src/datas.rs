//! Cópia de `tarefas-nucleo/src/port/datas.rs` (F1, provada contra o JS), pelo mesmo motivo de
//! `sanitizar.rs`: o núcleo liga o `napi`. Só mudam as duas referências a outros módulos do núcleo.
//!
#![allow(dead_code)]
//! JS `Date` in local time: V8's date-string parser and the machine's time zone.
//!
//! Dates are epoch milliseconds in `f64` (NaN is an invalid date). The local zone is `TZ` when
//! it names an IANA zone (the recorder pins UTC), else America/Sao_Paulo, where the app runs.

use chrono::{DateTime, Offset, TimeZone};
use chrono_tz::Tz;

const MS_DAY: f64 = 86_400_000.0;
const MAX_MS: f64 = 8.64e15;

fn local_zone() -> Tz {
    std::env::var("TZ")
        .ok()
        .and_then(|v| v.parse::<Tz>().ok())
        .unwrap_or(chrono_tz::America::Sao_Paulo)
}

pub fn time_clip(x: f64) -> f64 {
    if x.is_finite() && x.abs() <= MAX_MS {
        x.trunc() + 0.0
    } else {
        f64::NAN
    }
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// JS `MakeDay(year, month0, day)`, in days since the epoch.
pub fn make_day(year: f64, month: f64, day: f64) -> f64 {
    if !(year.is_finite() && month.is_finite() && day.is_finite()) {
        return f64::NAN;
    }
    let (y, m, d) = (year.trunc(), month.trunc(), day.trunc());
    let ym = y + (m / 12.0).floor();
    if ym.abs() > 400_000.0 {
        return f64::NAN;
    }
    let mn = m.rem_euclid(12.0);
    days_from_civil(ym as i64, mn as i64 + 1, 1) as f64 + d - 1.0
}

/// Local-time offset in seconds at a UTC instant.
fn offset_at(utc_ms: f64) -> i64 {
    DateTime::from_timestamp_millis(utc_ms as i64).map_or(0, |dt| {
        i64::from(
            local_zone()
                .offset_from_utc_datetime(&dt.naive_utc())
                .fix()
                .local_minus_utc(),
        )
    })
}

/// A local time value (milliseconds as if UTC) to a UTC instant, as V8 does: a time inside a
/// gap moves forward by the gap, an ambiguous one takes the earlier instant.
pub fn local_to_utc(local_ms: f64) -> f64 {
    let Some(dt) = DateTime::from_timestamp_millis(local_ms as i64) else {
        return f64::NAN;
    };
    let naive = dt.naive_utc();
    let ms = match local_zone().from_local_datetime(&naive) {
        chrono::LocalResult::Single(t) => t.timestamp_millis() as f64,
        chrono::LocalResult::Ambiguous(first, _) => first.timestamp_millis() as f64,
        chrono::LocalResult::None => local_ms - 1000.0 * offset_at(local_ms - MS_DAY) as f64,
    };
    time_clip(ms)
}

/// Local calendar fields: (year, month0, day, weekday, time of day in ms).
pub struct Fields {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub weekday: i64,
    pub tod: f64,
}

pub fn fields(ms: f64) -> Option<Fields> {
    if ms.is_nan() {
        return None;
    }
    let local = ms + 1000.0 * offset_at(ms) as f64;
    let days = (local / MS_DAY).floor();
    let (year, month, day) = civil_from_days(days as i64);
    Some(Fields {
        year,
        month: month - 1,
        day,
        weekday: (days as i64 + 4).rem_euclid(7),
        tod: local - days * MS_DAY,
    })
}

/// `setDate(getDate() + n)` in local time.
pub fn add_days(ms: f64, n: f64) -> f64 {
    match fields(ms) {
        None => f64::NAN,
        Some(f) => {
            let day = make_day(f.year as f64, f.month as f64, f.day as f64 + n);
            local_to_utc(day * MS_DAY + f.tod)
        }
    }
}

pub fn nan_ymd() -> String {
    "NaN-NaN-NaN".to_string()
}

/// The civil date in America/Sao_Paulo, as `Intl.DateTimeFormat("en-CA")` prints it.
pub fn ymd_in_sao_paulo(ms: f64) -> Option<String> {
    if ms.is_nan() {
        return None;
    }
    let probe = ms.clamp(-8.0e15, 8.0e15) as i64;
    let off = DateTime::from_timestamp_millis(probe).map_or(0, |dt| {
        i64::from(
            chrono_tz::America::Sao_Paulo
                .offset_from_utc_datetime(&dt.naive_utc())
                .fix()
                .local_minus_utc(),
        )
    });
    let days = ((ms + 1000.0 * off as f64) / MS_DAY).floor();
    let (y, m, d) = civil_from_days(days as i64);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// `HH:MM` in America/Sao_Paulo, as `Intl.DateTimeFormat` prints the 24-hour clock.
pub fn hhmm_in_sao_paulo(ms: f64) -> Option<String> {
    if ms.is_nan() {
        return None;
    }
    let probe = ms.clamp(-8.0e15, 8.0e15) as i64;
    let off = DateTime::from_timestamp_millis(probe).map_or(0, |dt| {
        i64::from(
            chrono_tz::America::Sao_Paulo
                .offset_from_utc_datetime(&dt.naive_utc())
                .fix()
                .local_minus_utc(),
        )
    });
    let local = ms + 1000.0 * off as f64;
    let tod = local - (local / MS_DAY).floor() * MS_DAY;
    Some(format!(
        "{:02}:{:02}",
        (tod / 3_600_000.0) as i64,
        (tod / 60_000.0) as i64 % 60
    ))
}

/// `YYYY-MM-DD` from local getters, with the same unpadded year and `NaN` parts as the TS.
pub fn ymd_local(ms: f64) -> String {
    match fields(ms) {
        None => nan_ymd(),
        Some(f) => format!("{}-{:02}-{:02}", f.year, f.month + 1, f.day),
    }
}

/// `new Date(`${d}T00:00:00`)` and the like.
pub fn parse_local(s: &str) -> f64 {
    parse(&s.encode_utf16().collect::<Vec<_>>())
}

pub fn to_iso(ms: f64) -> String {
    if ms.is_nan() {
        return "Invalid".into();
    }
    let days = (ms / MS_DAY).floor();
    let (y, m, d) = civil_from_days(days as i64);
    let rest = (ms - days * MS_DAY) as i64;
    let year = if (0..=9999).contains(&y) {
        format!("{y:04}")
    } else {
        format!("{}{:06}", if y < 0 { '-' } else { '+' }, y.abs())
    };
    format!(
        "{year}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

pub fn from_iso(s: &str) -> f64 {
    DateTime::parse_from_rfc3339(s).map_or(f64::NAN, |d| d.timestamp_millis() as f64)
}

// ---- V8's DateParser (ES5 date-time strings plus the legacy fallback) ----

#[derive(Clone, Copy, PartialEq)]
enum Kw {
    Garbage,
    Month,
    AmPm,
    Zone,
    TimeSep,
}

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    End,
    Invalid,
    Num { n: i64, len: usize },
    Sym(u16),
    Space,
    Unknown,
    Word { kw: Kw, val: i32, len: usize },
}

impl Tok {
    fn fixed(self, len: usize) -> Option<i64> {
        match self {
            Tok::Num { n, len: l } if l == len => Some(n),
            _ => None,
        }
    }
    fn is_sign(self) -> bool {
        matches!(self, Tok::Sym(c) if c == u16::from(b'+') || c == u16::from(b'-'))
    }
    fn is_z(self) -> bool {
        matches!(
            self,
            Tok::Word {
                kw: Kw::Zone,
                len: 1,
                ..
            }
        )
    }
}

const WORDS: [(&[u8; 3], Kw, i32); 28] = [
    (b"jan", Kw::Month, 1),
    (b"feb", Kw::Month, 2),
    (b"mar", Kw::Month, 3),
    (b"apr", Kw::Month, 4),
    (b"may", Kw::Month, 5),
    (b"jun", Kw::Month, 6),
    (b"jul", Kw::Month, 7),
    (b"aug", Kw::Month, 8),
    (b"sep", Kw::Month, 9),
    (b"oct", Kw::Month, 10),
    (b"nov", Kw::Month, 11),
    (b"dec", Kw::Month, 12),
    (b"am\0", Kw::AmPm, 0),
    (b"pm\0", Kw::AmPm, 12),
    (b"ut\0", Kw::Zone, 0),
    (b"utc", Kw::Zone, 0),
    (b"z\0\0", Kw::Zone, 0),
    (b"gmt", Kw::Zone, 0),
    (b"cdt", Kw::Zone, -5),
    (b"cst", Kw::Zone, -6),
    (b"edt", Kw::Zone, -4),
    (b"est", Kw::Zone, -5),
    (b"mdt", Kw::Zone, -6),
    (b"mst", Kw::Zone, -7),
    (b"pdt", Kw::Zone, -7),
    (b"pst", Kw::Zone, -8),
    (b"t\0\0", Kw::TimeSep, 0),
    (b"\0\0\0", Kw::Garbage, 0),
];

fn is_space(u: u16) -> bool {
    char::from_u32(u32::from(u)).is_some_and(|c| crate::tasks_get::js_trim(c.encode_utf8(&mut [0; 4])).is_empty())
}

struct Scanner<'a> {
    u: &'a [u16],
    pos: usize,
    next: Tok,
}

impl<'a> Scanner<'a> {
    fn new(u: &'a [u16]) -> Self {
        let mut s = Scanner {
            u,
            pos: 0,
            next: Tok::End,
        };
        s.next = s.scan();
        s
    }
    fn cur(&self) -> Option<u16> {
        self.u.get(self.pos).copied()
    }
    fn scan(&mut self) -> Tok {
        let start = self.pos;
        let Some(c) = self.cur() else { return Tok::End };
        if (u16::from(b'0')..=u16::from(b'9')).contains(&c) {
            while self.cur() == Some(u16::from(b'0')) {
                self.pos += 1;
            }
            let (mut n, mut i) = (0i64, 0);
            while let Some(d @ 0x30..=0x39) = self.cur() {
                if i < 9 {
                    n = n * 10 + i64::from(d - 0x30);
                }
                i += 1;
                self.pos += 1;
            }
            return Tok::Num {
                n,
                len: self.pos - start,
            };
        }
        if c < 128 && b":-+.)".contains(&(c as u8)) {
            self.pos += 1;
            return Tok::Sym(c);
        }
        if c >= u16::from(b'A') && !is_space(c) {
            let mut pre = [0u32; 3];
            let mut len = 0;
            while let Some(ch) = self
                .cur()
                .filter(|&ch| ch >= u16::from(b'A') && !is_space(ch))
            {
                if len < 3 {
                    pre[len] = u32::from(ch) | 0x20;
                }
                len += 1;
                self.pos += 1;
            }
            let (kw, val) = WORDS
                .iter()
                .find(|(p, kind, _)| {
                    *kind != Kw::Garbage
                        && p.iter().zip(pre).all(|(a, b)| u32::from(*a) == b)
                        && (len <= 3 || *kind == Kw::Month)
                })
                .map_or((Kw::Garbage, 0), |(_, kind, v)| (*kind, *v));
            return Tok::Word { kw, val, len };
        }
        if is_space(c) {
            self.pos += 1;
            return Tok::Space;
        }
        if c == u16::from(b'(') {
            let mut balance = 0;
            loop {
                match self.cur() {
                    Some(0x29) => balance -= 1,
                    Some(0x28) => balance += 1,
                    _ => {}
                }
                self.pos += 1;
                if balance <= 0 || self.cur().is_none() {
                    break;
                }
            }
            return Tok::Unknown;
        }
        self.pos += 1;
        Tok::Unknown
    }
    fn take(&mut self) -> Tok {
        let t = self.next;
        self.next = self.scan();
        t
    }
    fn skip(&mut self, c: u8) -> bool {
        let hit = self.next == Tok::Sym(u16::from(c));
        if hit {
            self.next = self.scan();
        }
        hit
    }
}

const NONE: i64 = i64::MAX;

struct Comp {
    day: Vec<i64>,
    named_month: i64,
    iso: bool,
    time: Vec<i64>,
    hour_offset: i64,
    tz_sign: i64,
    tz_hour: i64,
    tz_min: i64,
}

fn between(x: i64, a: i64, b: i64) -> bool {
    (a..=b).contains(&x)
}

impl Comp {
    fn time_expecting(&self, n: i64) -> bool {
        match self.time.len() {
            1 => between(n, 0, 59),
            2 => between(n, 0, 59),
            3 => between(n, 0, 999),
            _ => false,
        }
    }
    fn time_add(&mut self, n: i64) -> bool {
        self.time.push(n);
        self.time.len() <= 4
    }
    fn time_final(&mut self, n: i64) -> bool {
        if !self.time_add(n) {
            return false;
        }
        while self.time.len() < 4 {
            self.time.push(0);
        }
        true
    }
    fn tz_expecting(&self, n: i64) -> bool {
        self.tz_hour != NONE && self.tz_min == NONE && between(n, 0, 59)
    }
    fn tz_set(&mut self, hours: i64) {
        self.tz_sign = if hours < 0 { -1 } else { 1 };
        self.tz_hour = hours.abs();
        self.tz_min = 0;
    }
    fn day_add(&mut self, n: i64) -> bool {
        self.day.push(n);
        self.day.len() <= 3
    }
}

fn read_millis(n: i64, len: usize) -> i64 {
    match len {
        1 => n * 100,
        2 => n * 10,
        0..=3 => n,
        _ => n / 10i64.pow(len.min(9) as u32 - 3),
    }
}

fn es5(s: &mut Scanner, c: &mut Comp) -> Tok {
    let peek = s.next;
    if peek.is_sign() {
        let sign_tok = s.take();
        let Some(year) = s.next.fixed(6) else {
            return sign_tok;
        };
        s.take();
        let sign = if sign_tok == Tok::Sym(u16::from(b'-')) {
            -1
        } else {
            1
        };
        if sign < 0 && year == 0 {
            return sign_tok;
        }
        c.day_add(sign * year);
    } else if let Some(y) = peek.fixed(4) {
        s.take();
        c.day_add(y);
    } else {
        return s.take();
    }
    if s.skip(b'-') {
        match s.next.fixed(2) {
            Some(m) if between(m, 1, 12) => {
                s.take();
                c.day_add(m);
            }
            _ => return s.take(),
        }
        if s.skip(b'-') {
            match s.next.fixed(2) {
                Some(d) if between(d, 1, 31) => {
                    s.take();
                    c.day_add(d);
                }
                _ => return s.take(),
            }
        }
    }
    if !matches!(
        s.next,
        Tok::Word {
            kw: Kw::TimeSep,
            ..
        }
    ) {
        if s.next != Tok::End {
            return s.take();
        }
    } else {
        s.take();
        let Some(h) = s.next.fixed(2).filter(|h| between(*h, 0, 24)) else {
            return Tok::Invalid;
        };
        s.take();
        c.time_add(h);
        let h24 = h == 24;
        if !s.skip(b':') {
            return Tok::Invalid;
        }
        let Some(mi) = s
            .next
            .fixed(2)
            .filter(|m| between(*m, 0, 59) && !(h24 && *m > 0))
        else {
            return Tok::Invalid;
        };
        s.take();
        c.time_add(mi);
        if s.skip(b':') {
            let Some(se) = s
                .next
                .fixed(2)
                .filter(|x| between(*x, 0, 59) && !(h24 && *x > 0))
            else {
                return Tok::Invalid;
            };
            s.take();
            c.time_add(se);
            if s.skip(b'.') {
                match s.next {
                    Tok::Num { n, len } if !(h24 && n > 0) => {
                        s.take();
                        let ms = read_millis(n, len);
                        c.time_add(ms);
                    }
                    _ => return Tok::Invalid,
                }
            }
        }
        if s.next.is_z() {
            s.take();
            c.tz_set(0);
        } else if s.next.is_sign() {
            c.tz_sign = if s.take() == Tok::Sym(u16::from(b'+')) {
                1
            } else {
                -1
            };
            if let Some(hm) = s.next.fixed(4) {
                s.take();
                if !(between(hm / 100, 0, 23) && between(hm % 100, 0, 59)) {
                    return Tok::Invalid;
                }
                c.tz_hour = hm / 100;
                c.tz_min = hm % 100;
            } else {
                let Some(h) = s.next.fixed(2).filter(|h| between(*h, 0, 23)) else {
                    return Tok::Invalid;
                };
                s.take();
                c.tz_hour = h;
                if !s.skip(b':') {
                    return Tok::Invalid;
                }
                let Some(m) = s.next.fixed(2).filter(|m| between(*m, 0, 59)) else {
                    return Tok::Invalid;
                };
                s.take();
                c.tz_min = m;
            }
        }
        if s.next != Tok::End {
            return Tok::Invalid;
        }
    }
    if c.tz_hour == NONE && c.time.is_empty() {
        c.tz_set(0);
    }
    c.iso = true;
    Tok::End
}

/// `Date.parse` / `new Date(string)` over UTF-16 units, like V8.
pub fn parse(units: &[u16]) -> f64 {
    parse_inner(units).unwrap_or(f64::NAN)
}

fn parse_inner(units: &[u16]) -> Option<f64> {
    let mut s = Scanner::new(units);
    let mut c = Comp {
        day: vec![],
        named_month: NONE,
        iso: false,
        time: vec![],
        hour_offset: NONE,
        tz_sign: NONE,
        tz_hour: NONE,
        tz_min: NONE,
    };
    let mut token = es5(&mut s, &mut c);
    if token == Tok::Invalid {
        return None;
    }
    let mut has_number = !c.day.is_empty();
    while token != Tok::End {
        match token {
            Tok::Num { n, .. } => {
                has_number = true;
                if s.skip(b':') {
                    if s.skip(b':') {
                        if !c.time.is_empty() {
                            return None;
                        }
                        c.time_add(n);
                        c.time_add(0);
                    } else {
                        if !c.time_add(n) {
                            return None;
                        }
                        if s.next == Tok::Sym(u16::from(b'.')) {
                            s.take();
                        }
                    }
                } else if s.skip(b'.') && c.time_expecting(n) {
                    c.time_add(n);
                    let Tok::Num { n: m, len } = s.next else {
                        return None;
                    };
                    s.take();
                    c.time_final(read_millis(m, len));
                } else if c.tz_expecting(n) {
                    c.tz_min = n;
                } else if c.time_expecting(n) {
                    c.time_final(n);
                    let p = s.next;
                    if !(p == Tok::End || p == Tok::Space || p.is_z() || p.is_sign()) {
                        return None;
                    }
                } else {
                    if !c.day_add(n) {
                        return None;
                    }
                    s.skip(b'-');
                }
            }
            Tok::Word { kw, val, .. } => {
                if kw == Kw::AmPm && !c.time.is_empty() {
                    c.hour_offset = i64::from(val);
                } else if kw == Kw::Month {
                    c.named_month = i64::from(val);
                    s.skip(b'-');
                } else if kw == Kw::Zone && has_number {
                    c.tz_set(i64::from(val));
                } else {
                    if has_number || matches!(s.next, Tok::Num { .. }) {
                        return None;
                    }
                }
            }
            t if t.is_sign() && ((c.tz_hour == 0 && c.tz_min == 0) || !c.time.is_empty()) => {
                c.tz_sign = if t == Tok::Sym(u16::from(b'+')) {
                    1
                } else {
                    -1
                };
                let (mut n, mut len) = (0, 0);
                if let Tok::Num { n: v, len: l } = s.next {
                    s.take();
                    n = v;
                    len = l;
                }
                has_number = true;
                if s.next == Tok::Sym(u16::from(b':')) {
                    c.tz_hour = n;
                    c.tz_min = NONE;
                } else if len == 1 || len == 2 {
                    c.tz_hour = n;
                    c.tz_min = 0;
                } else if len == 3 || len == 4 {
                    c.tz_hour = n / 100;
                    c.tz_min = n % 100;
                } else {
                    return None;
                }
            }
            t if (t.is_sign() || t == Tok::Sym(u16::from(b')'))) && has_number => return None,
            _ => {}
        }
        token = s.take();
    }
    finish(c)
}

fn finish(mut c: Comp) -> Option<f64> {
    // DayComposer
    if c.day.is_empty() {
        return None;
    }
    while c.day.len() < 3 {
        c.day.push(1);
    }
    let (mut year, month, day);
    let is_day = |x: i64| between(x, 1, 31);
    if c.named_month == NONE {
        if c.iso || !is_day(c.day[0]) {
            (year, month, day) = (c.day[0], c.day[1], c.day[2]);
        } else {
            (month, day, year) = (c.day[0], c.day[1], c.day[2]);
        }
    } else {
        month = c.named_month;
        if !is_day(c.day[0]) {
            (year, day) = (c.day[0], c.day[1]);
        } else {
            (day, year) = (c.day[0], c.day[1]);
        }
    }
    if !c.iso {
        if between(year, 0, 49) {
            year += 2000;
        } else if between(year, 50, 99) {
            year += 1900;
        }
    }
    if !between(month, 1, 12) || !is_day(day) {
        return None;
    }
    // TimeComposer
    while c.time.len() < 4 {
        c.time.push(0);
    }
    if c.hour_offset != NONE {
        if !between(c.time[0], 0, 12) {
            return None;
        }
        c.time[0] = c.time[0] % 12 + c.hour_offset;
    }
    let (h, mi, se, ms) = (c.time[0], c.time[1], c.time[2], c.time[3]);
    let ok = between(h, 0, 23) && between(mi, 0, 59) && between(se, 0, 59) && between(ms, 0, 999);
    if !ok && !(h == 24 && mi == 0 && se == 0 && ms == 0) {
        return None;
    }
    // TimeZoneComposer
    let offset = if c.tz_sign == NONE {
        None
    } else {
        let hour = if c.tz_hour == NONE { 0 } else { c.tz_hour };
        let min = if c.tz_min == NONE { 0 } else { c.tz_min };
        let total = hour * 3600 + min * 60;
        if total > (1 << 30) - 1 {
            return None;
        }
        Some(total * c.tz_sign)
    };
    let date = make_day(year as f64, (month - 1) as f64, day as f64) * MS_DAY
        + (h * 3_600_000 + mi * 60_000 + se * 1000 + ms) as f64;
    Some(match offset {
        None if date.abs() <= MAX_MS + MS_DAY => local_to_utc(date),
        None => f64::NAN,
        Some(off) => time_clip(date - off as f64 * 1000.0),
    })
}

/// Days in a month of the proleptic Gregorian calendar.
pub fn days_in_month(year: i64, month: i64) -> i64 {
    days_from_civil(year + i64::from(month == 12), month % 12 + 1, 1)
        - days_from_civil(year, month, 1)
}
