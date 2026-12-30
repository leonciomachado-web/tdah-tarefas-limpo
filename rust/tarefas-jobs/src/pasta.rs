//! Qual é a pasta de cada tarefa, para comparar com a pasta de uma conversa ou de um handoff.
//! Comparação por partes do caminho, sem distinguir maiúsculas.

use std::path::{Path, PathBuf};

/// A raiz das pastas de trabalho. `TAREFAS_RAIZ_ICM` serve aos testes.
pub fn raiz() -> PathBuf {
    tarefas_api::icm::raiz()
}

pub fn partes(caminho: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for p in caminho.split(['/', '\\']) {
        match p {
            "" | "." => {}
            ".." => {
                v.pop();
            }
            p => v.push(p.to_lowercase()),
        }
    }
    v
}

/// A pasta de um `sourcePath` (o arquivo vale pela pasta dele; relativo parte da raiz).
pub fn da_tarefa(raiz: &Path, source_path: &str) -> Option<Vec<String>> {
    let s = source_path.trim();
    if s.is_empty() {
        return None;
    }
    // `join` com caminho absoluto devolve o próprio caminho.
    let inteiro = raiz.join(s);
    let dir = if inteiro.is_file() { inteiro.parent()? } else { &inteiro };
    Some(partes(&dir.to_string_lossy()))
}

/// A pasta pedida, se está DENTRO da raiz (a raiz sozinha não vale: seria a casa inteira).
pub fn dentro_da_raiz(raiz: &Path, pasta: &str) -> Option<Vec<String>> {
    let base = partes(&raiz.to_string_lossy());
    let p = partes(&raiz.join(pasta.trim()).to_string_lossy());
    (p.len() > base.len() && p.starts_with(&base)).then_some(p)
}
