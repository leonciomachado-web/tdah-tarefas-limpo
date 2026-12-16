//! A leitura do `.env` que o Next faz ao subir (`@next/env` 14.2.35, `loadEnvConfig` com o
//! `dotenv` 16.3.1 e o `dotenv-expand` embutidos). O servidor Rust não carrega `.env`; o Node
//! carrega, e o `lib/config.ts` lê `TAREFAS_CLAUDE_EXE` do `process.env` já com ele. Aqui só se
//! responde "que valor o Node teria para esta chave".
//!
//! Regras, de `node_modules/@next/env/dist/index.js`:
//! - Chave que já está no ambiente do processo, com a mesma grafia, fica com o valor dele (mesmo
//!   vazio), mas passa pelo `expand`. Com `__NEXT_PROCESSED_ENV` não vazio no ambiente, o Next
//!   não lê arquivo nenhum.
//! - Arquivos, na ordem, na pasta do Next (o `ROOT`): `.env.production.local`, `.env.local`,
//!   `.env.production`, `.env` (com `NODE_ENV=test`: `.env.test.local`, `.env.test`, `.env`).
//!   Só arquivo comum (`statSync().isFile()`); lido como UTF-8, sem tirar BOM.
//! - Entre arquivos, o primeiro que define a chave vence.
//! - Cada arquivo passa pelo `parse` do dotenv (a regex abaixo) e pelo `expand` (`$VAR`,
//!   `${VAR}`, `${VAR:-padrão}`), que escreve no `process.env` antes do próximo arquivo. Erro no
//!   `expand` (recursão sem fim: `A=$A`) descarta o arquivo inteiro. Detalhes em `resolver`.
//!
//! Limites conhecidos: U+2028 e U+2029 são fim de linha para o `^`/`$`/`.` do JS e não para a
//! regex daqui; nome de variável igual a propriedade do `Object.prototype` (`constructor`) no
//! `${...}`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use regex_lite::Regex;

/// O `\s` do JS: espaços do Unicode (sem U+0085), fins de linha e o BOM.
const S: &str = r"[\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

fn regex_linha() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        // A `LINE` do dotenv 16.3.1, com `\s`, `\w` e `.` trocados pelas classes do JS.
        let w = "[A-Za-z0-9_]";
        let ponto = r"[^\n\r\x{2028}\x{2029}]";
        let p = format!(
            r#"(?m)(?:^|^){S}*(?:export{S}+)?([{w2}.-]+)(?:{S}*={S}*?|:{S}+?)({S}*'(?:\\'|[^'])*'|{S}*"(?:\\"|[^"])*"|{S}*`(?:\\`|[^`])*`|[^#\r\n]+)?{S}*(?:#{ponto}*)?(?:$|$)"#,
            w2 = &w[1..w.len() - 1]
        );
        Regex::new(&p).expect("regex do dotenv")
    })
}

fn js_trim(s: &str) -> &str {
    tarefas_dados::texto::js_trim(s)
}

/// `dotenv.parse`: pares na ordem da 1ª aparição; chave repetida fica com o último valor.
pub fn parse(texto: &str) -> Vec<(String, String)> {
    let texto = texto.replace("\r\n", "\n").replace('\r', "\n");
    let mut saida: Vec<(String, String)> = Vec::new();
    for c in regex_linha().captures_iter(&texto) {
        let chave = c.get(1).map_or("", |m| m.as_str()).to_string();
        let mut valor = js_trim(c.get(2).map_or("", |m| m.as_str())).to_string();
        let primeiro = valor.chars().next();
        // `/^(['"`])([\s\S]*)\1$/gm` -> "$2": o valor (já sem espaço nas pontas) começa com a aspa
        // e, quando termina com a mesma, perde as duas.
        if let Some(q) = primeiro.filter(|q| matches!(q, '\'' | '"' | '`'))
            && valor.chars().count() >= 2
            && valor.ends_with(q)
        {
            valor = valor[q.len_utf8()..valor.len() - q.len_utf8()].to_string();
        }
        if primeiro == Some('"') {
            valor = valor.replace("\\n", "\n").replace("\\r", "\r");
        }
        match saida.iter_mut().find(|(k, _)| *k == chave) {
            Some(par) => par.1 = valor,
            None => saida.push((chave, valor)),
        }
    }
    saida
}

/// `String.prototype.replace(texto, novo)` com padrão de texto: troca a 1ª ocorrência, e o novo
/// texto ainda passa pelas sequências `$$`, `$&`, `` $` `` e `$'`.
fn troca_primeira(e: &str, alvo: &str, novo: &str) -> String {
    let Some(pos) = e.find(alvo) else { return e.to_string() };
    let mut sub = String::new();
    let mut it = novo.chars().peekable();
    while let Some(c) = it.next() {
        if c != '$' {
            sub.push(c);
            continue;
        }
        match it.peek() {
            Some('$') => {
                it.next();
                sub.push('$');
            }
            Some('&') => {
                it.next();
                sub.push_str(alvo);
            }
            Some('`') => {
                it.next();
                sub.push_str(&e[..pos]);
            }
            Some('\'') => {
                it.next();
                sub.push_str(&e[pos + alvo.len()..]);
            }
            _ => sub.push('$'),
        }
    }
    format!("{}{}{}", &e[..pos], sub, &e[pos + alvo.len()..])
}

/// Profundidade a partir da qual o `_interpolate` recursivo do JS estoura a pilha.
const LIMITE_RECURSAO: usize = 2000;

/// `_interpolate(valor, process.env, { parsed })`. `None` = a recursão não termina.
fn interpolar(valor: &str, penv: &dyn Fn(&str) -> Option<String>, parsed: &[(String, String)]) -> Option<String> {
    let mut e = valor.to_string();
    for _ in 0..LIMITE_RECURSAO {
        // `_searchLast(e, /(?!(?<=\\))\$/g)`: o último `$` sem `\` antes.
        let b = e.as_bytes();
        let Some(r) = (0..b.len()).rev().find(|&i| b[i] == b'$' && (i == 0 || b[i - 1] != b'\\')) else {
            return Some(e);
        };
        let o = &e[r..];
        let ob = o.as_bytes();
        // `/((?!(?<=\\))\${?([\w]+)(?::-([^}\\]*))?}?)/`, que aqui só casa no início de `o`.
        let mut pos = 1;
        if ob.get(1) == Some(&b'{') {
            pos = 2;
        }
        let ini = pos;
        while pos < ob.len() && (ob[pos].is_ascii_alphanumeric() || ob[pos] == b'_') {
            pos += 1;
        }
        if pos == ini {
            return Some(e);
        }
        let nome = &o[ini..pos];
        let mut padrao: Option<&str> = None;
        if o[pos..].starts_with(":-") {
            let d0 = pos + 2;
            let mut d1 = d0;
            while d1 < ob.len() && ob[d1] != b'}' && ob[d1] != b'\\' {
                d1 += 1;
            }
            // Fatiar em bytes é seguro: `}` e `\` são ASCII.
            padrao = Some(&o[d0..d1]);
            pos = d1;
        }
        if ob.get(pos) == Some(&b'}') {
            pos += 1;
        }
        let casado = o[..pos].to_string();
        // `t[o] || s || n.parsed[o] || ""`: vazio cai para o seguinte.
        let novo = penv(nome)
            .filter(|v| !v.is_empty())
            .or_else(|| padrao.filter(|v| !v.is_empty()).map(str::to_string))
            .or_else(|| parsed.iter().find(|(k, _)| k == nome).map(|(_, v)| v.clone()).filter(|v| !v.is_empty()))
            .unwrap_or_default();
        e = troca_primeira(&e, &casado, &novo);
    }
    None
}

/// A ordem do `for (const n in parsed)` do JS: chaves que são índice de array ("0", "12", sem
/// zero à esquerda, abaixo de 2^32 - 1) primeiro, em ordem numérica; depois as outras, na ordem
/// de inserção.
fn ordem_js(parsed: &[(String, String)]) -> Vec<usize> {
    let indice = |k: &str| -> Option<u64> {
        let n: u64 = k.parse().ok()?;
        (n.to_string() == k && n < u32::MAX as u64).then_some(n)
    };
    let mut nums: Vec<(u64, usize)> = parsed.iter().enumerate().filter_map(|(i, (k, _))| indice(k).map(|n| (n, i))).collect();
    nums.sort();
    let mut ordem: Vec<usize> = nums.into_iter().map(|(_, i)| i).collect();
    ordem.extend(parsed.iter().enumerate().filter(|(_, (k, _))| indice(k).is_none()).map(|(i, _)| i));
    ordem
}

/// Os nomes dos arquivos, na ordem do `loadEnvConfig(dir, dev = false)`.
pub fn nomes_dos_arquivos(node_env: Option<&str>) -> &'static [&'static str] {
    if node_env == Some("test") {
        &[".env.test.local", ".env.test", ".env"]
    } else {
        &[".env.production.local", ".env.local", ".env.production", ".env"]
    }
}

/// O valor que o `process.env[nome]` do Node teria depois do `loadEnvConfig`, dado o ambiente
/// inicial do processo (`inicial`, com os nomes como o Windows os guarda) e o conteúdo dos
/// arquivos que existem, na ordem. Simula o `processEnv` passo a passo:
/// - `process.env` não distingue maiúsculas no Windows (`env`, chave em maiúsculas ASCII; as
///   chaves do dotenv são só `[\w.-]`, ASCII);
/// - o `expand` de cada arquivo lê o `process.env` e, se termina, escreve nele todas as chaves do
///   arquivo (também as que perdem para um arquivo anterior);
/// - `_` guarda, com maiúsculas distintas, o 1º valor de cada chave que não está, com a mesma
///   grafia, na cópia do ambiente inicial; no fim, `Object.assign(process.env, _)`.
#[cfg(test)]
pub fn resolver(nome: &str, inicial: &[(String, String)], conteudos: &[String]) -> Option<String> {
    let alvo = nome.to_ascii_uppercase();
    ambiente_final(inicial, conteudos).into_iter().find(|(k, _)| k.to_ascii_uppercase() == alvo).map(|(_, v)| v)
}

/// O `process.env` inteiro depois do `processEnv`, com a grafia de cada nome como o Windows a
/// guarda: a do primeiro que o criou (escrever `Path` num ambiente com `PATH` só troca o valor).
/// Com arquivos e sem a marca, o Next grava `__NEXT_PROCESSED_ENV=true` antes de lê-los.
pub fn ambiente_final(inicial: &[(String, String)], conteudos: &[String]) -> Vec<(String, String)> {
    let up = |k: &str| k.to_ascii_uppercase();
    let mut env: Ambiente = Ambiente::default();
    for (k, v) in inicial {
        env.gravar(k, v.clone());
    }
    if env.get("__NEXT_PROCESSED_ENV").is_some_and(|v| !v.is_empty()) || conteudos.is_empty() {
        return env.lista();
    }
    env.gravar("__NEXT_PROCESSED_ENV", "true".into());
    let mut sublinhado: Vec<(String, String)> = Vec::new();
    for conteudo in conteudos {
        let mut parsed = parse(conteudo);
        let ordem = ordem_js(&parsed);
        let mut falhou = false;
        for &i in &ordem {
            let r = env.get(&up(&parsed[i].0)).cloned().unwrap_or_else(|| parsed[i].1.clone());
            match interpolar(&r, &|k| env.get(&up(k)).cloned(), &parsed) {
                Some(v) => parsed[i].1 = v.replace(r"\$", "$"),
                None => {
                    falhou = true;
                    break;
                }
            }
        }
        if falhou {
            continue;
        }
        for &i in &ordem {
            env.gravar(&parsed[i].0, parsed[i].1.clone());
        }
        for &i in &ordem {
            let (k, v) = &parsed[i];
            if !sublinhado.iter().any(|(s, _)| s == k) && !inicial.iter().any(|(s, _)| s == k) {
                sublinhado.push((k.clone(), v.clone()));
            }
        }
    }
    for i in ordem_js(&sublinhado) {
        env.gravar(&sublinhado[i].0, sublinhado[i].1.clone());
    }
    env.lista()
}

/// `process.env` do Windows: chave sem distinguir maiúsculas, grafia da primeira gravação.
#[derive(Default)]
struct Ambiente(HashMap<String, (String, String)>);

impl Ambiente {
    fn gravar(&mut self, k: &str, v: String) {
        self.0.entry(k.to_ascii_uppercase()).and_modify(|e| e.1 = v.clone()).or_insert_with(|| (k.to_string(), v));
    }
    fn get(&self, k: &str) -> Option<&String> {
        self.0.get(&k.to_ascii_uppercase()).map(|e| &e.1)
    }
    fn lista(self) -> Vec<(String, String)> {
        let mut l: Vec<(String, String)> = self.0.into_values().collect();
        l.sort_by_key(|(k, _)| k.to_ascii_uppercase());
        l
    }
}

/// Lê os arquivos de `raiz` como o `loadEnvConfig`: `statSync` (segue atalho) e só arquivo comum.
pub fn ler_arquivos(raiz: &Path, node_env: Option<&str>) -> Vec<String> {
    nomes_dos_arquivos(node_env)
        .iter()
        .filter_map(|n| {
            let p = raiz.join(n);
            let m = std::fs::metadata(&p).ok()?;
            if !m.is_file() {
                return None;
            }
            std::fs::read(&p).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
        })
        .collect()
}

fn ambiente_do_processo() -> Vec<(String, String)> {
    std::env::vars_os().map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned())).collect()
}

/// `process.env[nome]` do Node que roda em `raiz`, calculado uma vez por nome (o Next lê o
/// `.env` uma vez, ao subir; o `lib/config.ts` guarda o valor no carregamento do módulo).
pub fn valor(nome: &str, raiz: &Path) -> Option<String> {
    let alvo = nome.to_ascii_uppercase();
    do_node(raiz).iter().find(|(k, _)| k.to_ascii_uppercase() == alvo).map(|(_, v)| v.clone())
}

/// As variáveis que o servidor do Next põe no `process.env` ao subir com `dev = false` (vistas
/// pelo `cmd.exe` filho na sonda, sem `.env` e sem `NODE_ENV` no ambiente).
const DO_NEXT: [(&str, &str); 4] =
    [("NEXT_DEPLOYMENT_ID", ""), ("NODE_ENV", "production"), ("__NEXT_OPTIMIZE_FONTS", "true"), ("__NEXT_PRIVATE_RUNTIME_TYPE", "")];

/// O `process.env` do Node que roda em `raiz`, calculado uma vez (o Next lê o `.env` uma vez, ao
/// subir): o ambiente deste processo sem o que o `rust/app` tira do filho
/// (`RUST_ANYTHING_FALLBACK_LOG`), mais o `.env` (`ambiente_final`), mais as variáveis do Next.
/// É também o ambiente que os filhos do Node (`execFile`) herdam. O `PORT` fica o deste processo
/// (o Node recebe a porta interna; nenhum filho a usa).
pub fn do_node(raiz: &Path) -> &'static [(String, String)] {
    static CACHE: OnceLock<Vec<(String, String)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let inicial: Vec<(String, String)> =
            ambiente_do_processo().into_iter().filter(|(k, _)| !k.eq_ignore_ascii_case("RUST_ANYTHING_FALLBACK_LOG")).collect();
        let node_env = inicial.iter().find(|(k, _)| k.eq_ignore_ascii_case("NODE_ENV")).map(|(_, v)| v.clone());
        let conteudos = ler_arquivos(raiz, node_env.as_deref());
        let mut env = Ambiente::default();
        for (k, v) in ambiente_final(&inicial, &conteudos) {
            env.gravar(&k, v);
        }
        for (k, v) in DO_NEXT {
            env.gravar(k, v.to_string());
        }
        env.lista()
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::Value;

    /// Casos gravados pelo `@next/env` deste repositório (`rust/f3/env-next-casos.mjs`).
    #[test]
    fn env_igual_ao_next() {
        let doc: Value = serde_json::from_str(include_str!("../../f3/env-next-casos.json")).expect("json");
        let mut falhas = Vec::new();
        for (i, caso) in doc["casos"].as_array().unwrap().iter().enumerate() {
            let amb: Vec<(String, String)> = caso["ambiente"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                .collect();
            let node_env = amb.iter().find(|(k, _)| k == "NODE_ENV").map(|(_, v)| v.clone());
            let arquivos = caso["arquivos"].as_object().unwrap();
            let conteudos: Vec<String> = nomes_dos_arquivos(node_env.as_deref())
                .iter()
                .filter_map(|n| arquivos.get(*n).and_then(Value::as_str).map(str::to_string))
                .collect();
            for (k, esperado) in caso["resultado"].as_object().unwrap() {
                let k: &'static str = Box::leak(k.clone().into_boxed_str());
                let obtido = resolver(k, &amb, &conteudos);
                let esperado = esperado.as_str().map(str::to_string);
                if obtido != esperado {
                    falhas.push(format!("caso {i} chave {k}: rust {obtido:?} next {esperado:?}"));
                }
            }
        }
        assert!(falhas.is_empty(), "{} falhas:\n{}", falhas.len(), falhas.join("\n"));
    }
}
