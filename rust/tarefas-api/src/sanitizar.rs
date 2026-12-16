//! `lib/sanitizar.ts`: cópia de `tarefas-nucleo/src/port/texto.rs` (F1, provada contra o JS).
//! Cópia e não dependência: o núcleo liga o `napi` (registro de módulo do Node), que não cabe no
//! `server.exe`. Mensagens sem o prefixo "Error: " que o napi acrescenta.

use unicode_normalization::UnicodeNormalization;

use crate::tasks_get::js_trim;

/// `CAMINHO_PROIBIDO` de `validarSourcePath`.
pub fn caractere_proibido(c: char) -> bool {
    matches!(c, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{2028}' | '\u{2029}' | '\u{200b}'..='\u{200f}'
        | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        || "\"<>|*?`$;{}".contains(c)
}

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
    if p.chars().any(caractere_proibido) {
        return Err("sourcePath tem caractere inválido (controle, aspas, < > | * ? ` $ ; { } ou marca invisível)".into());
    }
    let t = js_trim(p);
    if t.encode_utf16().count() > LIMITE_CAMINHO {
        return Err(format!(
            "sourcePath longo demais (máximo {LIMITE_CAMINHO} caracteres)"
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
        return Err("sourcePath tem ':' fora da letra do drive".into());
    }
    if b.len() >= 2 && matches!(b[0], b'\\' | b'/') && matches!(b[1], b'\\' | b'/') {
        return Err("sourcePath não pode ser caminho UNC nem de dispositivo".into());
    }
    Ok(t.to_string())
}
