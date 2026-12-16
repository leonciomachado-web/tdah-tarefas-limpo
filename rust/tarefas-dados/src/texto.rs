//! Texto com a semântica do JS.

/// `String.prototype.trim`: espaço branco e terminadores de linha do JS. O `White_Space` do
/// Unicode (o do Rust) tem U+0085, que o JS não tira; o JS tira U+FEFF, que o Rust não tira.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| (c.is_whitespace() && c != '\u{85}') || c == '\u{FEFF}')
}
