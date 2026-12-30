//! Acesso ao disco: só `_HANDOFF.md` e `CONTEXT.md`, só dentro da raiz, só leitura.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::UNIX_EPOCH;

use crate::{Arquivo, Contrato, Handoff, Pasta, Recusa, ler_contexto, ler_handoff};

const HANDOFF: &str = "_HANDOFF.md";
const CONTEXTO: &str = "CONTEXT.md";
const MAX_BYTES: u64 = 256 * 1024;
const MAX_PROFUNDIDADE: usize = 6;

/// Pastas em que a varredura não entra (comparação sem caixa).
const FORA: &[&str] = &[
    "_historico", "_archive", "_arquivo", "versões", "versoes", "node_modules", ".git", "target", "dist",
    "build", ".next", ".venv", "venv", "__pycache__", ".cache", ".claude", ".superpowers", ".playwright-mcp",
    ".pytest_cache", "site-packages", "plugins", "projects", "fontes", "_template", "_privado",
];

/// Data de modificação, tamanho, dia da leitura e o que se leu.
type Guardado<T> = (i64, u64, String, T);

/// Guarda o que já foi lido enquanto data e tamanho não mudam.
struct Cache<T>(LazyLock<Mutex<HashMap<PathBuf, Guardado<T>>>>);

static HANDOFFS: Cache<Handoff> = Cache(LazyLock::new(Default::default));
static CONTEXTOS: Cache<Contrato> = Cache(LazyLock::new(Default::default));

impl<T: Clone> Cache<T> {
    /// `dia` entra na chave porque a leitura do handoff depende de hoje.
    fn ler(&self, caminho: PathBuf, dia: &str, ler: impl Fn(&str) -> T) -> Option<Arquivo<T>> {
        // `symlink_metadata`: link não é arquivo e fica de fora.
        let m = fs::symlink_metadata(&caminho).ok().filter(|m| m.is_file())?;
        let modificado_ms = m
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let tamanho = m.len();
        let guardado = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&caminho)
            .filter(|g| g.0 == modificado_ms && g.1 == tamanho && g.2 == dia)
            .map(|g| g.3.clone());
        let conteudo = match guardado {
            Some(c) => c,
            None => {
                let mut bytes = Vec::new();
                fs::File::open(&caminho).ok()?.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
                let c = ler(&String::from_utf8_lossy(&bytes));
                self.0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(caminho.clone(), (modificado_ms, tamanho, dia.to_string(), c.clone()));
                c
            }
        };
        Some(Arquivo { caminho, modificado_ms, conteudo })
    }
}

/// Tira o prefixo `\\?\` que o `canonicalize` põe no Windows.
fn sem_prefixo(p: &Path) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => p.to_path_buf(),
    }
}

/// Partes de `p` abaixo de `raiz`, sem distinguir maiúsculas; `None` se estiver fora.
fn abaixo(raiz: &Path, p: &Path) -> Option<Vec<String>> {
    let parte = |c: Component| c.as_os_str().to_string_lossy().into_owned();
    let mut resto = p.components();
    for r in raiz.components() {
        if parte(resto.next()?).to_lowercase() != parte(r).to_lowercase() {
            return None;
        }
    }
    Some(resto.map(parte).collect())
}

fn invalido(s: &str) -> bool {
    let barras = s.replace('/', "\\");
    s.trim().is_empty()
        || barras.starts_with(r"\\")
        || barras.starts_with(r"\??")
        || s.chars().any(|c| c.is_control() || matches!(c, '"' | '\'' | '<' | '>' | '|' | '?' | '*'))
        // Dois-pontos só na letra do disco: o resto seria fluxo alternativo.
        || s.char_indices().any(|(i, c)| c == ':' && i != 1)
        || barras.split('\\').any(|p| {
            let base = p.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
            matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
                || (base.len() == 4
                    && (base.starts_with("COM") || base.starts_with("LPT"))
                    && base.ends_with(|c: char| c.is_ascii_digit()))
        })
}

fn montar(dir: &Path, area: &str, subiu: u8, hoje: &str) -> Pasta {
    let arquivo = |nome: &str| dir.join(nome);
    Pasta {
        caminho: sem_prefixo(dir),
        area: area.to_string(),
        handoff: HANDOFFS.ler(arquivo(HANDOFF), hoje, |t| ler_handoff(t, hoje)).map(limpo),
        contexto: CONTEXTOS.ler(arquivo(CONTEXTO), "", ler_contexto).map(limpo),
        subiu,
    }
}

fn limpo<T>(mut a: Arquivo<T>) -> Arquivo<T> {
    a.caminho = sem_prefixo(&a.caminho);
    a
}

pub fn abrir(raiz: &Path, source_path: &str, hoje: &str) -> Result<Pasta, Recusa> {
    if invalido(source_path) {
        return Err(Recusa::Invalido);
    }
    let raiz = raiz.canonicalize().map_err(|_| Recusa::NaoExiste)?;
    // O prefixo `\\?\` não aceita `/`.
    let pedido = source_path.replace(['/', '\\'], std::path::MAIN_SEPARATOR_STR);
    let pedido = Path::new(&pedido);
    let alvo = if pedido.is_absolute() {
        pedido.to_path_buf()
    } else if pedido.components().any(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
        return Err(Recusa::Invalido);
    } else {
        // `..` resolvido no texto, porque o prefixo `\\?\` o trataria como nome.
        let mut p = sem_prefixo(&raiz);
        for c in pedido.components() {
            match c {
                Component::ParentDir => {
                    p.pop();
                }
                Component::CurDir => {}
                c => p.push(c),
            }
        }
        p
    };
    let real = alvo.canonicalize().map_err(|_| Recusa::NaoExiste)?;
    let dir = if real.is_dir() { real.as_path() } else { real.parent().ok_or(Recusa::Invalido)? };
    let partes = abaixo(&raiz, dir).ok_or(Recusa::ForaDaRaiz)?;
    let area = partes.first().cloned().unwrap_or_default();
    if partes.iter().any(|p| p.eq_ignore_ascii_case("_privado")) {
        return Ok(Pasta { caminho: sem_prefixo(dir), area, handoff: None, contexto: None, subiu: 0 });
    }
    let subir = partes.len().saturating_sub(2).min(2);
    for (subiu, d) in dir.ancestors().take(subir + 1).enumerate() {
        if fs::symlink_metadata(d.join(HANDOFF)).is_ok_and(|m| m.is_file()) {
            return Ok(montar(d, &area, subiu as u8, hoje));
        }
    }
    Ok(montar(dir, &area, 0, hoje))
}

fn descer(dir: &Path, profundidade: usize, achadas: &mut Vec<PathBuf>) {
    let Ok(itens) = fs::read_dir(dir) else { return };
    for item in itens.flatten() {
        let Ok(tipo) = item.file_type() else { continue };
        // Link e junção se declaram `symlink`, não `dir`.
        if tipo.is_file() && item.file_name() == HANDOFF {
            achadas.push(dir.to_path_buf());
        } else if tipo.is_dir() && profundidade < MAX_PROFUNDIDADE {
            let nome = item.file_name().to_string_lossy().to_lowercase();
            if !FORA.contains(&nome.as_str()) && !nome.starts_with("_quarentena") {
                descer(&item.path(), profundidade + 1, achadas);
            }
        }
    }
}

/// Toda pasta com `_HANDOFF.md` dentro das áreas, em ordem de caminho.
pub fn varrer(raiz: &Path, areas: &[&str], hoje: &str) -> Vec<Pasta> {
    let mut achadas = Vec::new();
    for area in areas {
        // Só nome simples: nada de `..` nem caminho.
        let mut partes = Path::new(area).components();
        if !matches!((partes.next(), partes.next()), (Some(Component::Normal(_)), None)) {
            continue;
        }
        let dir = raiz.join(area);
        if fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            let mut desta = Vec::new();
            descer(&dir, 1, &mut desta);
            achadas.extend(desta.into_iter().map(|d| (d, *area)));
        }
    }
    achadas.sort();
    achadas.dedup_by(|a, b| a.0 == b.0);
    achadas.iter().map(|(d, area)| montar(d, area, 0, hoje)).collect()
}
