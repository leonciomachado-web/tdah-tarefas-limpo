//! Datas como o Prisma as guarda e as devolve.
//!
//! No banco: INTEGER, milissegundos desde 1970 (UTC).
//! No JSON: o `Date.prototype.toJSON` do JS, sempre `YYYY-MM-DDTHH:MM:SS.mmmZ`.

use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Deserializer, Serializer};

/// Instante em ms UTC, o mesmo valor que vai para a coluna.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Ms(pub i64);

impl Ms {
    pub fn agora() -> Ms {
        Ms(Utc::now().timestamp_millis())
    }

    pub fn iso(self) -> String {
        let dt: DateTime<Utc> = Utc
            .timestamp_millis_opt(self.0)
            .single()
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
        dt.to_rfc3339_opts(SecondsFormat::Millis, true)
    }

    /// Lê o formato do `toJSON` (e o RFC 3339 em geral). Formato explícito (D5).
    pub fn de_iso(s: &str) -> Option<Ms> {
        DateTime::parse_from_rfc3339(s).ok().map(|d| Ms(d.timestamp_millis()))
    }
}

impl serde::Serialize for Ms {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.iso())
    }
}

impl<'de> Deserialize<'de> for Ms {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Ms, D::Error> {
        let s = String::deserialize(d)?;
        Ms::de_iso(&s).ok_or_else(|| serde::de::Error::custom(format!("data fora do formato ISO: {s}")))
    }
}
