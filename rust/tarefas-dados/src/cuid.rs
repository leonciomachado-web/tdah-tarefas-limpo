//! Ids no formato cuid (v1), o mesmo do `@default(cuid())` do Prisma:
//! `c` + carimbo (8, base36) + contador (4) + impressão (4) + aleatório (8) = 25
//! caracteres, todos em `[a-z0-9]`. Casa com a normalização da gravação
//! (`c[a-z0-9]{24}`).

use std::sync::atomic::{AtomicU32, Ordering};

const BASE: u64 = 36;
const BLOCO: usize = 4;
static CONTADOR: AtomicU32 = AtomicU32::new(0);

fn base36(mut n: u64, largura: usize) -> String {
    let digitos = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut v = Vec::new();
    while n > 0 {
        v.push(digitos[(n % BASE) as usize]);
        n /= BASE;
    }
    while v.len() < largura {
        v.push(b'0');
    }
    v.reverse();
    let s = String::from_utf8(v).unwrap_or_default();
    // Só os últimos `largura` dígitos, como o cuid faz com `slice(-n)`.
    s[s.len() - largura..].to_string()
}

fn aleatorio_bloco() -> String {
    let mut b = [0u8; 4];
    getrandom::fill(&mut b).unwrap_or(());
    let n = u32::from_le_bytes(b) as u64 % BASE.pow(BLOCO as u32);
    base36(n, BLOCO)
}

fn impressao() -> String {
    let pid = std::process::id() as u64;
    let host: u64 = std::env::var("COMPUTERNAME")
        .unwrap_or_default()
        .bytes()
        .fold(0u64, |acc, c| acc.wrapping_add(c as u64))
        + 36;
    format!("{}{}", base36(pid, 2), base36(host, 2))
}

pub fn novo() -> String {
    let agora = chrono::Utc::now().timestamp_millis().max(0) as u64;
    let c = CONTADOR.fetch_add(1, Ordering::Relaxed) as u64 % BASE.pow(BLOCO as u32);
    format!(
        "c{}{}{}{}{}",
        base36(agora, 8),
        base36(c, BLOCO),
        impressao(),
        aleatorio_bloco(),
        aleatorio_bloco()
    )
}

#[cfg(test)]
mod testes {
    #[test]
    fn formato() {
        for _ in 0..1000 {
            let id = super::novo();
            assert_eq!(id.len(), 25, "{id}");
            assert!(id.starts_with('c'));
            assert!(id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
        }
    }

    #[test]
    fn distintos() {
        let a = super::novo();
        let b = super::novo();
        assert_ne!(a, b);
    }
}
