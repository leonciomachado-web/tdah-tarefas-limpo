//! Limite de tentativas por IP, em janela fixa (o `limitePorIp` e o `express-rate-limit` do TS).

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::Request;

/// Teto de IPs acompanhados. Acima dele, os IPs novos dividem um balde só.
const TETO_DE_CHAVES: usize = 10_000;
const BALDE_COMUM: &str = "*";
const INTERVALO_DE_LIMPEZA: Duration = Duration::from_secs(60);

pub struct Limite {
    max: u32,
    janela: Duration,
    contagem: Mutex<Contagem>,
}

struct Contagem {
    /// chave -> (tentativas, fim da janela)
    mapa: HashMap<String, (u32, Instant)>,
    limpeza: Instant,
}

impl Limite {
    pub fn novo(max: u32, janela: Duration) -> Self {
        let contagem = Contagem { mapa: HashMap::new(), limpeza: Instant::now() };
        Self { max, janela, contagem: Mutex::new(contagem) }
    }

    /// Conta a tentativa e diz se ela passa.
    pub fn permite(&self, chave: &str) -> bool {
        self.permite_em(chave, Instant::now())
    }

    fn permite_em(&self, chave: &str, t: Instant) -> bool {
        let mut c = self.contagem.lock().unwrap_or_else(|e| e.into_inner());
        // A varredura é O(n) sob o mutex: no máximo uma por minuto.
        if t.saturating_duration_since(c.limpeza) >= INTERVALO_DE_LIMPEZA {
            c.mapa.retain(|_, v| v.1 >= t);
            c.limpeza = t;
        }
        let m = &mut c.mapa;
        let chave = if m.len() >= TETO_DE_CHAVES && !m.contains_key(chave) { BALDE_COMUM } else { chave };
        match m.get_mut(chave) {
            Some(v) if v.1 >= t => {
                v.0 = v.0.saturating_add(1);
                v.0 <= self.max
            }
            _ => {
                m.insert(chave.to_string(), (1, t + self.janela));
                true
            }
        }
    }
}

/// IPv6 conta por /64: um só assinante tem o bloco inteiro.
fn agrupar(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => {
            let s = v6.segments();
            Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0).to_string()
        }
    }
}

/// `CF-Connecting-IP` só vale quando o par TCP é loopback (o `cloudflared` local). Sem
/// `ConnectInfo`, todos caem no mesmo balde.
pub fn chave_ip(req: &Request<Body>) -> String {
    let Some(par) = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip()) else {
        return "?".into();
    };
    if par.to_canonical().is_loopback() {
        let mut valores = req.headers().get_all("cf-connecting-ip").iter();
        if let (Some(v), None) = (valores.next(), valores.next())
            && let Some(ip) = v.to_str().ok().and_then(|s| s.trim().parse::<IpAddr>().ok())
        {
            return agrupar(ip);
        }
    }
    agrupar(par)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pedido(par: Option<&str>, cf: &[&str]) -> Request<Body> {
        let mut b = Request::builder().uri("/");
        for v in cf {
            b = b.header("cf-connecting-ip", *v);
        }
        let mut r = b.body(Body::empty()).unwrap();
        if let Some(p) = par {
            r.extensions_mut().insert(ConnectInfo(p.parse::<SocketAddr>().unwrap()));
        }
        r
    }

    #[test]
    fn cabecalho_da_cloudflare_so_vale_vindo_de_loopback() {
        assert_eq!(chave_ip(&pedido(Some("127.0.0.1:1"), &["203.0.113.7"])), "203.0.113.7");
        assert_eq!(chave_ip(&pedido(Some("[::1]:1"), &["203.0.113.7"])), "203.0.113.7");
        assert_eq!(chave_ip(&pedido(Some("198.51.100.1:1"), &["203.0.113.7"])), "198.51.100.1");
        assert_eq!(chave_ip(&pedido(Some("127.0.0.1:1"), &["lixo"])), "127.0.0.1");
        assert_eq!(chave_ip(&pedido(Some("127.0.0.1:1"), &["203.0.113.7", "203.0.113.8"])), "127.0.0.1");
        assert_eq!(chave_ip(&pedido(None, &["203.0.113.7"])), "?");
        assert_eq!(chave_ip(&pedido(Some("127.0.0.1:1"), &["2001:db8:1:2:aaaa::1"])), "2001:db8:1:2::");
    }

    fn tamanho(l: &Limite) -> usize {
        l.contagem.lock().unwrap().mapa.len()
    }

    #[test]
    fn mapa_tem_teto_e_os_novos_dividem_um_balde() {
        let l = Limite::novo(2, Duration::from_secs(900));
        for i in 0..TETO_DE_CHAVES {
            assert!(l.permite(&format!("ip{i}")));
        }
        assert!(l.permite("novo-1") && l.permite("novo-2"));
        assert!(!l.permite("novo-3"), "terceiro IP novo cai no balde comum, já cheio");
        assert!(l.permite("ip0"), "quem já estava no mapa segue com a própria contagem");
        for i in 0..1000 {
            l.permite(&format!("mais{i}"));
        }
        assert_eq!(tamanho(&l), TETO_DE_CHAVES + 1);
    }

    #[test]
    fn limpeza_no_maximo_uma_vez_por_minuto() {
        let l = Limite::novo(2, Duration::from_secs(1));
        let t0 = Instant::now();
        for i in 0..1500 {
            l.permite_em(&format!("ip{i}"), t0);
        }
        l.permite_em("a", t0 + Duration::from_secs(30));
        assert_eq!(tamanho(&l), 1501, "antes de 1 min não varre, mesmo com vencidos");
        l.permite_em("b", t0 + Duration::from_secs(61));
        assert_eq!(tamanho(&l), 1, "depois de 1 min os vencidos saem");
    }

    #[test]
    fn janela_conta_por_chave_e_reabre() {
        let l = Limite::novo(2, Duration::from_millis(30));
        assert!(l.permite("a") && l.permite("a") && !l.permite("a"));
        assert!(l.permite("b"));
        std::thread::sleep(Duration::from_millis(50));
        assert!(l.permite("a"));
    }
}
