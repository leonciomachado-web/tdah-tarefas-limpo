//! Filtro do stdin antes do SDK (D5, ok do usuário em 05/12).
//!
//! O `serde_json` recusa um escape de meio par substituto, e o `rmcp` ignora a
//! linha sem responder. Aqui o escape solto sai da linha; o resto passa igual.

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

/// O stdin já filtrado. Fecha quando o stdin fecha.
pub fn stdin_filtrado() -> DuplexStream {
    let (leitura, mut escrita) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        let mut stdin = BufReader::new(tokio::io::stdin());
        let mut linha = Vec::new();
        loop {
            linha.clear();
            match stdin.read_until(b'\n', &mut linha).await {
                Ok(0) => break,
                Ok(_) => {
                    if escrita.write_all(&sem_metade_solta(&linha)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    eprintln!("stdin: {e}");
                    break;
                }
            }
        }
    });
    leitura
}

/// O valor de `\uXXXX` no começo de `b`.
fn escape_u(b: &[u8]) -> Option<u16> {
    let hex = b.strip_prefix(b"\\u")?.get(..4)?;
    if !hex.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u16::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
}

fn sem_metade_solta(linha: &[u8]) -> Vec<u8> {
    let mut saida = Vec::with_capacity(linha.len());
    let mut i = 0;
    while i < linha.len() {
        let resto = &linha[i..];
        // Quantos bytes consumir e se ficam. `\\` sai em par: o que vem depois
        // dele é texto comum, não escape.
        let (n, fica) = match escape_u(resto) {
            Some(0xD800..=0xDBFF) => match resto.get(6..).and_then(escape_u) {
                Some(0xDC00..=0xDFFF) => (12, true),
                _ => (6, false),
            },
            Some(0xDC00..=0xDFFF) => (6, false),
            Some(_) => (6, true),
            None if resto[0] == b'\\' => (resto.len().min(2), true),
            None => (1, true),
        };
        if fica {
            saida.extend_from_slice(&resto[..n]);
        }
        i += n;
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::sem_metade_solta;

    fn f(s: &str) -> String {
        String::from_utf8(sem_metade_solta(s.as_bytes())).unwrap()
    }

    #[test]
    fn tira_so_a_metade_solta() {
        assert_eq!(f(r#""a \ud83d b""#), r#""a  b""#);
        assert_eq!(f(r#""a \uDE00 b""#), r#""a  b""#);
        assert_eq!(f(r#""\ud83d😀""#), r#""😀""#);
        assert_eq!(f(r#""\ud83d\n""#), r#""\n""#);
    }

    #[test]
    fn o_resto_passa_igual() {
        for s in [r#""😀 😀 ç""#, r#""\\ud83d""#, r#""A\"\\""#, r#""\u12"#, "\\", ""] {
            assert_eq!(f(s), s);
        }
    }
}
