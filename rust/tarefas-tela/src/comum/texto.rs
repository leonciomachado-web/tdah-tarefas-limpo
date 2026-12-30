//! O que a tela escreve e em que ordem mostra: funções puras, testadas fora do navegador.

/// Assunto e ação, no primeiro `": "`; separada, a ação ganha inicial maiúscula (só na tela).
/// Sem os dois lados preenchidos, o título fica inteiro.
pub fn dividir(titulo: &str) -> (Option<String>, String) {
    match titulo.split_once(": ") {
        Some((a, b)) if !a.trim().is_empty() && !b.trim().is_empty() => (Some(a.trim().into()), maiuscula(b.trim())),
        _ => (None, titulo.trim().into()),
    }
}

fn maiuscula(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |p| p.to_uppercase().chain(c).collect())
}

/// `18:00` vira `18h`; `18:30` vira `18h30`. Fora da forma, sai como veio.
pub fn hora(hhmm: &str) -> String {
    match hhmm.split_once(':') {
        Some((h, m)) if h.len() == 2 && m.len() == 2 => {
            let h = h.strip_prefix('0').unwrap_or(h);
            format!("{h}:{m}")
        }
        _ => hhmm.into(),
    }
}

/// `2026-12-28` vira `28/12`.
pub fn dia(data: &str) -> String {
    let mut p = data.split('-');
    match (p.next(), p.next(), p.next(), p.next()) {
        (Some(_), Some(m), Some(d), None) => {
            const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
            let month = m.parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1)));
            month.map_or_else(|| data.into(), |n| format!("{n} {}", d.trim_start_matches('0')))
        }
        _ => data.into(),
    }
}

pub fn prazo(data: Option<&str>, as_horas: Option<&str>, hoje: &str) -> String {
    let Some(data) = data.filter(|d| !d.is_empty()) else { return "No due date".into() };
    let quando = as_horas.filter(|h| !h.is_empty()).map_or(String::new(), |h| format!(", {}", hora(h)));
    if data < hoje {
        format!("Due {}{quando} (overdue)", dia(data))
    } else if data == hoje {
        format!("Due today{quando}")
    } else {
        format!("Due {}{quando}", dia(data))
    }
}

/// O prazo dito pelo que ele é: fatal, data de fora ou data própria (sem cobrança quando ela passa).
pub fn prazo_com_tipo(data: Option<&str>, as_horas: Option<&str>, hoje: &str, tipo: Option<&str>, fatal: bool) -> String {
    let base = prazo(data, as_horas, hoje);
    let Some(d) = data.filter(|d| !d.is_empty()) else { return base };
    if fatal {
        return base.replacen("Due", "Hard deadline", 1);
    }
    match tipo {
        Some("meta") if d == hoje => format!("Your date: {}", base.trim_start_matches("Due ")),
        Some("meta") if d < hoje => format!("Your date: was {}", dia(d)),
        Some("meta") => format!("Your date: {}", base.trim_start_matches("Due ")),
        Some("real") => format!("{base}. Set by others"),
        _ => base,
    }
}

/// Caminho colado do Explorer vem entre aspas ("Copiar como caminho").
pub fn caminho_colado(s: &str) -> String {
    s.trim().trim_matches('"').trim().into()
}

/// A descrição sem a linha `#fatal`: na tela quem diz isso é o prazo.
pub fn sem_marca_fatal(descricao: &str) -> String {
    let linhas: Vec<&str> = descricao.lines().filter(|l| !l.trim().eq_ignore_ascii_case("#fatal")).collect();
    linhas.join("\n").trim().to_string()
}

const RESUMO: usize = 260;

/// O começo da descrição e se sobrou texto. Corta entre palavras.
pub fn resumo(descricao: &str) -> (String, bool) {
    let d = descricao.trim();
    let Some((fim, _)) = d.char_indices().nth(RESUMO) else { return (d.into(), false) };
    let corte = d[..fim].rfind(char::is_whitespace).unwrap_or(fim);
    (format!("{}...", d[..corte].trim_end()), true)
}

/// `25 min`, `1h`, `1h30`.
pub fn duracao(min: i64) -> String {
    match (min / 60, min % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m:02}m"),
    }
}

/// O dia civil em São Paulo (UTC-3, sem horário de verão) de um instante em milissegundos.
pub fn dia_sp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms - 3 * 3_600_000).unwrap_or_default().format("%Y-%m-%d").to_string()
}

/// `HH:MM` em São Paulo de um instante em milissegundos.
pub fn hora_sp(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms - 3 * 3_600_000).unwrap_or_default().format("%H:%M").to_string()
}

/// Milissegundos de um instante ISO (`2026-12-28T22:11:50.708Z`).
pub fn ms_iso(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp_millis())
}

/// `28/12, 19h11` a partir de um instante ISO.
pub fn quando(iso: &str) -> String {
    ms_iso(iso).map_or_else(|| iso.into(), |ms| format!("{}, {}", dia(&dia_sp(ms)), hora(&hora_sp(ms))))
}

fn data(d: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()
}

/// O dia `n` depois (ou antes, se negativo). Data inválida volta como veio.
pub fn somar_dias(d: &str, n: i64) -> String {
    data(d).map_or_else(|| d.into(), |x| (x + chrono::Duration::days(n)).format("%Y-%m-%d").to_string())
}

pub fn dias_entre(de: &str, ate: &str) -> Option<i64> {
    Some((data(ate)? - data(de)?).num_days())
}

pub const SEMANA: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// 0 = segunda.
pub fn dia_da_semana(d: &str) -> Option<usize> {
    use chrono::Datelike;
    data(d).map(|x| x.weekday().num_days_from_monday() as usize)
}

/// `Hoje`, `Amanhã`, `Ontem` ou `Terça, 29/12`.
pub fn dia_falado(d: &str, hoje: &str) -> String {
    match dias_entre(hoje, d) {
        Some(0) => "Today".into(),
        Some(1) => "Tomorrow".into(),
        Some(-1) => "Yesterday".into(),
        _ => dia_da_semana(d).map_or_else(|| d.into(), |n| format!("{}, {}", SEMANA[n], dia(d))),
    }
}

/// `1 tarefa`, `3 tarefas`.
pub fn contar(n: usize, um: &str, varios: &str) -> String {
    format!("{n} {}", if n == 1 { um } else { varios })
}

/// Classe do tamanho da letra: título longo encolhe, nunca é cortado.
pub fn tamanho(acao: &str) -> &'static str {
    match acao.chars().count() {
        0..=45 => "t1",
        46..=90 => "t2",
        91..=160 => "t3",
        _ => "t4",
    }
}

/// A ordem desta janela: a puxada na frente, as puladas no fim (na ordem dos pulos).
/// Devolve posições em `ids`.
pub fn ordenar(ids: &[&str], pulos: &[String], puxada: Option<&str>) -> Vec<usize> {
    let mut v: Vec<usize> = (0..ids.len()).collect();
    v.sort_by_key(|i| {
        if puxada == Some(ids[*i]) {
            return (0, 0);
        }
        pulos.iter().position(|p| p == ids[*i]).map_or((1, *i), |n| (2, n))
    });
    v
}

/// "Agora não": o id vai para o fim, mesmo se já tinha sido pulado.
pub fn pular(pulos: &mut Vec<String>, id: &str) {
    pulos.retain(|p| p != id);
    pulos.push(id.into());
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn titulo() {
        let d = |t: &str| {
            let (a, b) = dividir(t);
            (a.unwrap_or_default(), b)
        };
        let par = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(d("Casa: marcar revisão"), par("Casa", "Marcar revisão"));
        assert_eq!(d("Sem divisão"), par("", "Sem divisão"));
        assert_eq!(d("A: b: c"), par("A", "B: c"));
        assert_eq!(d("Escola: é hoje"), par("Escola", "É hoje"));
        assert_eq!(d(": só ação"), par("", ": só ação"));
        assert_eq!(d("Só assunto: "), par("", "Só assunto:"));
        assert_eq!(d("Reunião 14:30 com João"), par("", "Reunião 14:30 com João"));
    }

    #[test]
    fn datas_e_minutos() {
        assert_eq!(prazo(Some("2026-12-28"), Some("18:00"), "2026-12-28"), "Due today, 18:00");
        assert_eq!(prazo(Some("2026-12-28"), None, "2026-12-28"), "Due today");
        assert_eq!(prazo(Some("2026-12-26"), Some("09:30"), "2026-12-28"), "Due Dec 26, 9:30 (overdue)");
        assert_eq!(prazo(Some("2027-01-02"), None, "2026-12-28"), "Due Jan 2");
        assert_eq!(prazo(None, Some("10:00"), "2026-12-28"), "No due date");
        assert_eq!([25, 60, 90, 65, 0].map(duracao), ["25 min", "1h", "1h 30m", "1h 05m", "0 min"]);
        assert_eq!(hora("00:00"), "0:00");
        assert_eq!(hora("cedo"), "cedo");
    }

    #[test]
    fn prazo_pelo_tipo() {
        let p = |d: &str, tipo, fatal| prazo_com_tipo(Some(d), Some("18:00"), "2026-12-28", tipo, fatal);
        assert_eq!(p("2026-12-28", None, true), "Hard deadline today, 18:00");
        assert_eq!(p("2026-12-26", Some("meta"), true), "Hard deadline Dec 26, 18:00 (overdue)", "fatal vence a meta");
        assert_eq!(p("2026-12-28", Some("meta"), false), "Your date: today, 18:00");
        assert_eq!(p("2026-12-30", Some("meta"), false), "Your date: Dec 30, 18:00");
        assert_eq!(p("2026-12-26", Some("meta"), false), "Your date: was Dec 26");
        assert_eq!(p("2026-12-28", Some("real"), false), "Due today, 18:00. Set by others");
        assert_eq!(prazo_com_tipo(None, None, "2026-12-28", Some("meta"), false), "No due date");
    }

    #[test]
    fn resumo_corta_entre_palavras() {
        assert_eq!(resumo("  curto "), ("curto".into(), false));
        assert_eq!(sem_marca_fatal("um\r\n#Fatal\ndois #fatal"), "um\ndois #fatal");
        assert_eq!(sem_marca_fatal("#fatal"), "");
        let (r, mais) = resumo(&"ação ".repeat(100));
        assert!(mais && r.ends_with("ação...") && r.chars().count() <= RESUMO + 3, "{r}");
        assert_eq!(resumo(&"é".repeat(300)).0.chars().count(), RESUMO + 3, "sem espaço, corta no limite");
    }

    #[test]
    fn caminho_sem_aspas() {
        assert_eq!(caminho_colado(" \"E:\\work\\x y\" "), "E:\\work\\x y");
        assert_eq!(caminho_colado("  "), "");
    }

    #[test]
    fn dias() {
        assert_eq!(dia_sp(1_798_510_310_708), "2026-12-28", "22h11 UTC ainda é 28 em Brasília");
        assert_eq!(dia_sp(1_798_510_310_708 + 5 * 3_600_000), "2026-12-29");
        assert_eq!(dia_sp(ms_iso("2026-12-29T02:59:00.000Z").unwrap()), "2026-12-28");
        assert_eq!(quando("2026-12-28T22:11:50.708Z"), "Dec 28, 19:11");
        assert_eq!(somar_dias("2026-12-31", 1), "2027-01-01");
        assert_eq!(somar_dias("lixo", 1), "lixo");
        assert_eq!(dias_entre("2026-12-28", "2027-01-02"), Some(5));
        let f = |d: &str| dia_falado(d, "2026-12-28");
        assert_eq!([f("2026-12-28"), f("2026-12-29"), f("2026-12-27"), f("2026-12-30")], ["Today", "Tomorrow", "Yesterday", "Wednesday, Dec 30"]);
        assert_eq!((contar(1, "task", "tasks"), contar(0, "task", "tasks")), ("1 task".into(), "0 tasks".into()));
    }

    #[test]
    fn letra_encolhe_com_o_titulo() {
        assert_eq!([10, 45, 46, 160, 400].map(|n| tamanho(&"é".repeat(n))), ["t1", "t1", "t2", "t3", "t4"]);
    }

    #[test]
    fn ordem_da_janela() {
        let ids = ["a", "b", "c"];
        let mut pulos = Vec::new();
        assert_eq!(ordenar(&ids, &pulos, None), [0, 1, 2]);
        pular(&mut pulos, "a");
        assert_eq!(ordenar(&ids, &pulos, None), [1, 2, 0]);
        pular(&mut pulos, "b");
        pular(&mut pulos, "c");
        assert_eq!(ordenar(&ids, &pulos, None), [0, 1, 2], "todas puladas: volta à primeira");
        pular(&mut pulos, "a");
        assert_eq!(ordenar(&ids, &pulos, None), [1, 2, 0]);
        assert_eq!(ordenar(&ids, &pulos, Some("a")), [0, 1, 2], "puxada vence o pulo");
        assert_eq!(ordenar(&ids, &["sumiu".into()], Some("outra")), [0, 1, 2]);
    }
}
