//! `parseIcsEventos` de `lib/icsCache.ts` (node-ical) em Rust, só o que a agenda usa: VEVENT.
//! Repetições pela crate `rrule`. Diferenças de propósito (D5, ok do usuário em 05/12/2026):
//! `EXDATE` exclui a data, `RECURRENCE-ID` mostra o horário novo e o título é sempre texto.
//! Evento, série ou ocorrência com `STATUS:CANCELLED` não aparece (14/12/2026).
//! Referência e casos: `rust/f3/ics/`.

use std::collections::HashMap;
use std::sync::OnceLock;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::{America::Sao_Paulo, Tz};
use rrule::{RRule, Unvalidated};
use serde::Serialize;

#[derive(Serialize, Debug, PartialEq)]
pub struct EventoLido {
    pub inicio: String,
    pub fim: String,
    pub titulo: String,
}

#[derive(Clone, Copy)]
struct Momento {
    utc: DateTime<Utc>,
    zona: Tz,
    /// `VALUE=DATE`: `utc` é a meia-noite local; as repetições são contadas em dias.
    dia: Option<NaiveDate>,
}

#[derive(Default)]
struct Bruto {
    uid: String,
    titulo: Option<String>,
    inicio: Option<Momento>,
    fim: Option<Momento>,
    duracao: Option<Duration>,
    regra: Option<String>,
    excluidas: Vec<DateTime<Utc>>,
    substitui: Option<DateTime<Utc>>,
    sequencia: i64,
    cancelado: bool,
}

fn zona(tzid: &str) -> Tz {
    static WINDOWS: OnceLock<serde_json::Value> = OnceLock::new();
    let nome = tzid.trim_matches('"');
    if let Ok(z) = nome.parse::<Tz>() {
        return z;
    }
    let mapa = WINDOWS.get_or_init(|| serde_json::from_str(include_str!("windowsZones.json")).unwrap_or_default());
    // Nome do Windows; sem correspondência, o fuso da máquina (São Paulo).
    mapa[nome]["iana"][0].as_str().and_then(|n| n.parse().ok()).unwrap_or(Sao_Paulo)
}

/// Hora de parede no fuso. Na lacuna do horário de verão, uma hora adiante.
fn no_fuso(z: Tz, n: NaiveDateTime) -> Option<DateTime<Utc>> {
    z.from_local_datetime(&n)
        .earliest()
        .or_else(|| z.from_local_datetime(&(n + Duration::hours(1))).earliest())
        .map(|d| d.with_timezone(&Utc))
}

fn momento(valor: &str, tzid: Option<&str>) -> Result<Momento, String> {
    let erro = || format!("data inválida no calendário: {valor}");
    let v = valor.trim();
    if v.len() == 8 {
        let dia = NaiveDate::parse_from_str(v, "%Y%m%d").map_err(|_| erro())?;
        let utc = no_fuso(Sao_Paulo, dia.and_hms_opt(0, 0, 0).ok_or_else(erro)?).ok_or_else(erro)?;
        return Ok(Momento { utc, zona: Sao_Paulo, dia: Some(dia) });
    }
    let (texto, zona) = match v.strip_suffix('Z') {
        Some(s) => (s, Tz::UTC),
        None => (v, tzid.map_or(Sao_Paulo, zona)),
    };
    let n = NaiveDateTime::parse_from_str(texto, "%Y%m%dT%H%M%S").map_err(|_| erro())?;
    Ok(Momento { utc: no_fuso(zona, n).ok_or_else(erro)?, zona, dia: None })
}

/// `P1W`, `P2DT3H4M5S`. Duração negativa ou fora da forma vale como ausente.
fn duracao(v: &str) -> Option<Duration> {
    let resto = v.trim().trim_start_matches('+').strip_prefix('P')?;
    let (mut total, mut numero) = (0i64, 0i64);
    for c in resto.chars() {
        let peso = match c {
            '0'..='9' => {
                numero = numero.checked_mul(10)?.checked_add(i64::from(c as u8 - b'0'))?;
                continue;
            }
            'W' => 604_800,
            'D' => 86_400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            'T' => continue,
            _ => return None,
        };
        total = total.checked_add(numero.checked_mul(peso)?)?;
        numero = 0;
    }
    Duration::try_seconds(total)
}

fn texto(v: &str) -> String {
    let mut saida = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            saida.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => saida.push('\n'),
            Some(o) => saida.push(o),
            None => saida.push('\\'),
        }
    }
    saida
}

/// `NOME;P=V;Q="a:b":valor` em (nome, parâmetros, valor).
fn partes(linha: &str) -> Option<(&str, &str, &str)> {
    let mut aspas = false;
    let corte = linha.char_indices().find(|&(_, c)| {
        aspas ^= c == '"';
        c == ':' && !aspas
    })?;
    let (cabeca, valor) = (&linha[..corte.0], &linha[corte.0 + 1..]);
    let (nome, parametros) = cabeca.split_once(';').unwrap_or((cabeca, ""));
    Some((nome, parametros, valor))
}

fn ler(ics: &str) -> Vec<Bruto> {
    let mut linhas: Vec<String> = Vec::new();
    for l in ics.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        match (l.strip_prefix([' ', '\t']), linhas.last_mut()) {
            (Some(continua), Some(anterior)) => anterior.push_str(continua),
            _ => linhas.push(l.to_string()),
        }
    }
    let mut pilha: Vec<String> = Vec::new();
    let mut atual = Bruto::default();
    let mut eventos = Vec::new();
    for linha in &linhas {
        let Some((nome, parametros, valor)) = partes(linha) else { continue };
        match nome {
            "BEGIN" => {
                if valor == "VEVENT" {
                    atual = Bruto::default();
                }
                pilha.push(valor.to_string());
                continue;
            }
            "END" => {
                if pilha.pop().as_deref() == Some("VEVENT") {
                    eventos.push(std::mem::take(&mut atual));
                }
                continue;
            }
            _ => {}
        }
        // Propriedades de VALARM e de VTIMEZONE não são do evento.
        if pilha.last().map(String::as_str) != Some("VEVENT") {
            continue;
        }
        let tzid = parametros.split(';').find_map(|p| p.strip_prefix("TZID="));
        match nome {
            "UID" => atual.uid = valor.to_string(),
            "SUMMARY" => atual.titulo = Some(texto(valor)),
            // Data ilegível: como no TS, só o evento (ou o campo) se perde, não o calendário.
            "DTSTART" => atual.inicio = momento(valor, tzid).ok(),
            "DTEND" => atual.fim = momento(valor, tzid).ok(),
            "DURATION" => atual.duracao = duracao(valor),
            "RRULE" => atual.regra = Some(valor.to_string()),
            "EXDATE" => {
                atual.excluidas.extend(valor.split(',').filter_map(|v| momento(v, tzid).ok()).map(|m| m.utc));
            }
            "RECURRENCE-ID" => atual.substitui = momento(valor, tzid).ok().map(|m| m.utc),
            "SEQUENCE" => atual.sequencia = valor.trim().parse().unwrap_or(0),
            "STATUS" => atual.cancelado = valor.trim() == "CANCELLED",
            _ => {}
        }
    }
    eventos
}

/// Inícios das repetições de `regra` dentro de `[de, ate]`.
fn repeticoes(regra: &str, inicio: Momento, de: DateTime<Utc>, ate: DateTime<Utc>) -> Result<Vec<DateTime<Utc>>, String> {
    // Dia inteiro conta em UTC (sem horário de verão) e volta para a meia-noite local.
    let (partida, z) = match inicio.dia {
        Some(d) => (Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).ok_or("data inválida")?), Tz::UTC),
        None => (inicio.utc, inicio.zona),
    };
    // D5: repetição por segundo ou minuto não é de agenda e custa caro para expandir.
    let maiuscula = regra.to_ascii_uppercase();
    if ["FREQ=SECONDLY", "FREQ=MINUTELY"].iter().any(|f| maiuscula.contains(f)) {
        return Err(format!("repetição não suportada ({regra})"));
    }
    // A crate exige `UNTIL` em UTC.
    let mut campos = Vec::new();
    for campo in regra.trim().split(';').filter(|c| !c.is_empty()) {
        let Some(v) = campo.strip_prefix("UNTIL=").filter(|v| !v.ends_with('Z')) else {
            campos.push(campo.to_string());
            continue;
        };
        let fim = if v.len() == 8 {
            format!("{v}T235959Z")
        } else {
            let n = NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S").map_err(|e| e.to_string())?;
            no_fuso(z, n).ok_or("UNTIL inválido")?.format("%Y%m%dT%H%M%SZ").to_string()
        };
        campos.push(format!("UNTIL={fim}"));
    }
    let zr = rrule::Tz::from(z);
    let conjunto = campos
        .join(";")
        .parse::<RRule<Unvalidated>>()
        .and_then(|r| r.build(partida.with_timezone(&zr)))
        .map_err(|e| format!("repetição não suportada ({regra}): {e}"))?;
    let folga = Duration::days(2);
    let datas = conjunto.after((de - folga).with_timezone(&zr)).before((ate + folga).with_timezone(&zr)).all(1000).dates;
    Ok(datas
        .into_iter()
        .filter_map(|d| match inicio.dia {
            Some(_) => no_fuso(Sao_Paulo, d.with_timezone(&Utc).date_naive().and_hms_opt(0, 0, 0)?),
            None => Some(d.with_timezone(&Utc)),
        })
        .filter(|d| *d >= de && *d <= ate)
        .collect())
}

fn local(d: DateTime<Utc>) -> String {
    d.with_timezone(&Sao_Paulo).format("%Y-%m-%dT%H:%M").to_string()
}

/// D5: teto da soma; o limite da crate vale por regra.
const EVENTOS_MAX: usize = 5000;

/// `janela_de` e `janela_ate` em `AAAA-MM-DD`, no fuso de São Paulo.
pub fn eventos(ics: &str, janela_de: &str, janela_ate: &str) -> Result<Vec<EventoLido>, String> {
    let borda = |dia: &str, h, m, s| {
        let d = NaiveDate::parse_from_str(dia, "%Y-%m-%d").map_err(|e| e.to_string())?;
        d.and_hms_opt(h, m, s).and_then(|n| no_fuso(Sao_Paulo, n)).ok_or_else(|| "janela inválida".to_string())
    };
    let (de, ate) = (borda(janela_de, 0, 0, 0)?, borda(janela_ate, 23, 59, 59)?);

    // Como o objeto do node-ical: um evento por UID (o último vence), na ordem do primeiro; as
    // ocorrências alteradas ficam à parte, por (UID, data original), venha a ordem que vier.
    let mut bases: Vec<Bruto> = Vec::new();
    let mut posicao: HashMap<String, usize> = HashMap::new();
    let mut alteradas: HashMap<(String, DateTime<Utc>), Bruto> = HashMap::new();
    for (i, e) in ler(ics).into_iter().enumerate() {
        if let Some(original) = e.substitui {
            let chave = (e.uid.clone(), original);
            if alteradas.get(&chave).is_none_or(|a| e.sequencia >= a.sequencia) {
                alteradas.insert(chave, e);
            }
            continue;
        }
        let chave = if e.uid.is_empty() { format!("\0{i}") } else { e.uid.clone() };
        match posicao.get(&chave) {
            Some(&p) => bases[p] = e,
            None => {
                posicao.insert(chave, bases.len());
                bases.push(e);
            }
        }
    }
    // `Object.values`: chaves inteiras primeiro, em ordem numérica.
    bases.sort_by_key(|e| e.uid.parse::<u32>().map_or((1, 0), |n| (0, n)));

    let comprimento = |e: &Bruto, inicio: Momento| match (e.fim, e.duracao) {
        (Some(f), _) => f.utc - inicio.utc,
        (None, Some(d)) => d,
        (None, None) if inicio.dia.is_some() => Duration::days(1),
        (None, None) => Duration::zero(),
    };
    let saida = |e: &Bruto, inicio: DateTime<Utc>, dura: Duration| EventoLido {
        inicio: local(inicio),
        fim: local(inicio + dura),
        titulo: e.titulo.clone().unwrap_or_else(|| "(sem título)".into()),
    };

    let mut resultado = Vec::new();
    let excesso = || Err(format!("o calendário gera mais de {EVENTOS_MAX} eventos na janela"));
    // O cancelado sai aqui, depois do "o último vence": filtrar antes traria de volta a cópia
    // antiga do mesmo UID. Ocorrência alterada e não cancelada de série cancelada continua.
    for e in bases.iter().filter(|e| !e.cancelado) {
        let Some(inicio) = e.inicio else { continue };
        let dura = comprimento(e, inicio);
        match &e.regra {
            Some(regra) => {
                for d in repeticoes(regra, inicio, de, ate)? {
                    if !e.excluidas.contains(&d) && !alteradas.contains_key(&(e.uid.clone(), d)) {
                        resultado.push(saida(e, d, dura));
                    }
                }
            }
            None if inicio.utc >= de && inicio.utc <= ate => resultado.push(saida(e, inicio.utc, dura)),
            None => {}
        }
        if resultado.len() > EVENTOS_MAX {
            return excesso();
        }
    }
    let mut movidas: Vec<&Bruto> = alteradas.values().filter(|a| !a.cancelado).collect();
    movidas.sort_by_key(|a| (a.inicio.map(|i| i.utc), a.uid.clone()));
    for a in movidas {
        let Some(inicio) = a.inicio else { continue };
        if inicio.utc >= de && inicio.utc <= ate {
            resultado.push(saida(a, inicio.utc, comprimento(a, inicio)));
        }
    }
    if resultado.len() > EVENTOS_MAX {
        return excesso();
    }
    Ok(resultado)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::{Value, json};

    /// Calendário público de feriados, com rede: `ICS_URL=... cargo test -- --ignored publico`.
    #[tokio::test]
    #[ignore]
    async fn publico() {
        let url = std::env::var("ICS_URL").expect("ICS_URL");
        let texto = crate::ics::baixar(&url).await.expect("baixar");
        std::fs::write(std::env::var("ICS_SAIDA").expect("ICS_SAIDA"), &texto).expect("gravar");
        let lidos = eventos(&texto, "2026-01-01", "2026-12-31").expect("ler");
        println!("SAIDA {}", serde_json::to_string(&lidos).expect("json"));
    }

    #[test]
    fn recusa_calendario_que_multiplica_eventos() {
        let ics = |freq: &str, n: usize| {
            (0..n)
                .map(|i| format!("BEGIN:VEVENT
UID:u{i}
DTSTART:20260101T120000Z
RRULE:FREQ={freq}
END:VEVENT
"))
                .collect::<String>()
        };
        assert!(eventos(&ics("DAILY", 1), "2026-01-01", "2026-12-31").is_ok());
        assert!(eventos(&ics("DAILY", 20), "2026-01-01", "2026-12-31").is_err());
        assert!(eventos(&ics("SECONDLY", 1), "2026-01-01", "2026-01-02").is_err());
    }

    /// Cada caso dá o mesmo que o TS, menos os defeitos corrigidos, escritos aqui.
    #[test]
    fn casos_contra_a_referencia() {
        let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/../f3/ics");
        let ler_arquivo = |n: &str| std::fs::read_to_string(format!("{pasta}/{n}")).expect(n);
        let mut esperado: Value = serde_json::from_str(&ler_arquivo("referencia.json")).expect("json");
        let ev = |dia: &str, de: &str, ate: &str, t: &str| json!({"inicio": format!("2026-08-{dia}T{de}"), "fim": format!("2026-08-{dia}T{ate}"), "titulo": t});
        let base = |dia| ev(dia, "11:00", "12:00", "Base");
        esperado["exdate.ics"] = json!({"eventos": [base("03"), base("17"), base("24")]});
        for n in ["recorrencia_antes.ics", "recorrencia_depois.ics"] {
            esperado[n] = json!({"eventos": [base("03"), base("17"), base("24"), ev("11", "13:00", "14:00", "Movido")]});
        }
        esperado["summary_parametro.ics"]["eventos"][0]["titulo"] = json!("Com parametro");
        esperado["escapes.ics"]["eventos"][0]["titulo"] = json!("a, b; c\\ d\n e");
        let mut falhas = Vec::new();
        esperado["recorrencia_cancelada.ics"] = json!({"eventos": [base("03"), base("17"), base("24")]});
        // `STATUS:CANCELLED` em evento simples ou série: não aparece (o TS mostra).
        esperado["cancelado_simples.ics"] = json!({"eventos": [ev("04", "11:00", "11:00", "vivo")]});
        esperado["cancelado_serie.ics"] = json!({"eventos": []});
        esperado["cancelado_uid_repetido.ics"] = json!({"eventos": []});
        // A mensagem do erro é de outra biblioteca: só importa que os dois falhem.
        esperado["regra_quebrada.ics"] = json!({"erro": true});
        for (nome, quer) in esperado.as_object().expect("objeto") {
            let tem = match eventos(&ler_arquivo(&format!("casos/{nome}")), "2026-08-01", "2026-08-31") {
                Ok(v) => json!({"eventos": v}),
                Err(_) => json!({"erro": true}),
            };
            if &tem != quer {
                falhas.push(format!("{nome}\n  quer {quer}\n  tem  {tem}"));
            }
        }
        assert!(falhas.is_empty(), "{}", falhas.join("\n"));
    }
}
