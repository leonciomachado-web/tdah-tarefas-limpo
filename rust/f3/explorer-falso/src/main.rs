//! Falso `explorer.exe` das sondas da F3. Acrescenta uma linha JSON ao arquivo de
//! `EXPLORER_FALSO_LOG` com o nome do executável, a linha de comando crua depois do argv[0]
//! (o Explorer lê a linha crua, não o argv) e o diretório atual. Sai com 1, como o Explorer
//! verdadeiro costuma sair. Subsistema GUI: não abre console.
//!
//! Com outro nome (fatia 18, abrir-claude): `cmd.exe` lê o `.ps1` do `-File`, grava o sidecar
//! da linha `$sidecar = '...'` (conteúdo `sidecar=` do `FALSO_CONTROLE`, padrão 4242) e sai com
//! `cmd=` (padrão 0, stderr em `cmd_stderr=`); `powershell.exe` (foco) sai com `foco:<pid>=`
//! (`sleep` = dorme 30 s; padrão 1) e apaga o `.ps1`, como o de verdade. Os dois gravam no log o
//! conteúdo do `.ps1` e os nomes das variáveis de ambiente (sem valores). `claude.exe` só precisa
//! existir.
#![windows_subsystem = "windows"]

use std::io::Write;

#[cfg(windows)]
fn linha_crua() -> String {
    unsafe extern "system" {
        fn GetCommandLineW() -> *const u16;
    }
    // SAFETY: GetCommandLineW devolve um ponteiro válido, terminado em zero, que vive o processo todo.
    unsafe {
        let p = GetCommandLineW();
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

#[cfg(not(windows))]
fn linha_crua() -> String {
    std::env::args().collect::<Vec<_>>().join(" ")
}

/// Tira o argv[0] pela regra do CreateProcess: entre aspas até a próxima aspa; senão até o
/// primeiro espaço ou tab. O resto fica como veio (sem tirar espaços), para comparar byte a byte.
fn depois_do_programa(linha: &str) -> &str {
    if let Some(resto) = linha.strip_prefix('"') {
        return resto.find('"').map_or("", |i| &resto[i + 1..]);
    }
    linha.find([' ', '\t']).map_or("", |i| &linha[i..])
}

/// Último argumento da linha crua (o caminho do `-File`), sem as aspas do libuv.
fn ultimo_argumento(args: &str) -> String {
    let t = args.trim_end();
    if let Some(sem) = t.strip_suffix('"') {
        return sem.rfind('"').map_or(sem, |i| &sem[i + 1..]).to_string();
    }
    t.rsplit([' ', '\t']).next().unwrap_or("").to_string()
}

/// `chave=valor` do arquivo de `FALSO_CONTROLE` (a última linha com a chave vale).
fn controle(chave: &str) -> Option<String> {
    let texto = std::fs::read_to_string(std::env::var_os("FALSO_CONTROLE")?).ok()?;
    texto.lines().filter_map(|l| l.split_once('=')).filter(|(k, _)| *k == chave).map(|(_, v)| v.to_string()).last()
}

/// `$sidecar = '...'` do .ps1 da sessão, com o `''` desfeito.
fn sidecar_do_ps1(ps1: &str) -> Option<String> {
    let linha = ps1.lines().find_map(|l| l.strip_prefix("$sidecar = '"))?;
    Some(linha.strip_suffix('\'')?.replace("''", "'"))
}

fn main() {
    let linha = linha_crua();
    let exe = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let args = depois_do_programa(&linha);
    let nome = exe.to_ascii_lowercase();
    let mut campos: Vec<(&str, String)> = vec![("exe", exe.clone()), ("args", args.to_string()), ("cwd", cwd)];
    let mut codigo = 1;
    let mut stderr = String::new();
    if nome == "cmd.exe" || nome == "powershell.exe" {
        // Só os nomes das variáveis (nunca os valores), em ordem.
        let mut nomes: Vec<String> = std::env::vars_os().map(|(k, _)| k.to_string_lossy().into_owned()).collect();
        nomes.sort_by_key(|k| k.to_ascii_uppercase());
        campos.push(("env", nomes.join(",")));
        // Valores só das variáveis que o Next põe no process.env (nada de segredo).
        let mut next: Vec<String> = std::env::vars_os()
            .map(|(k, v)| (k.to_string_lossy().into_owned(), v.to_string_lossy().into_owned()))
            .filter(|(k, _)| k == "NODE_ENV" || k.starts_with("NEXT_") || k.starts_with("__NEXT") || k.to_ascii_uppercase().starts_with("SONDA_ENV"))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        next.sort();
        campos.push(("envNext", next.join("\n")));
        let ps1 = ultimo_argumento(args);
        let conteudo = std::fs::read(&ps1).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_else(|e| format!("<erro {e}>"));
        if nome == "cmd.exe" {
            // O `start` abriria a janela; aqui o "powershell" só grava o sidecar e o cmd sai.
            codigo = controle("cmd").and_then(|v| v.parse().ok()).unwrap_or(0);
            // No arquivo de controle, o texto `\n` vale uma quebra de linha.
            stderr = controle("cmd_stderr").unwrap_or_default().replace("\\n", "\n");
            if codigo == 0
                && let Some(sc) = sidecar_do_ps1(&conteudo)
            {
                // Set-Content -Encoding ascii grava o valor e CRLF.
                let valor = controle("sidecar").unwrap_or_else(|| "4242".into()).replace("\\n", "\r\n");
                let _ = std::fs::write(sc, valor + "\r\n");
            }
        } else {
            let pid = conteudo.lines().find_map(|l| l.trim().strip_prefix("$proc = Get-Process -Id ")).and_then(|r| r.split(' ').next()).unwrap_or("").to_string();
            match controle(&format!("foco:{pid}")).as_deref() {
                Some("sleep") => std::thread::sleep(std::time::Duration::from_secs(30)),
                Some(v) => codigo = v.parse().unwrap_or(1),
                None => {}
            }
            let _ = std::fs::remove_file(&ps1);
        }
        campos.push(("ps1", conteudo));
    }
    let registro = serde_json_minimo(&campos.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>());
    if let Ok(destino) = std::env::var("EXPLORER_FALSO_LOG")
        && let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(destino)
    {
        let _ = writeln!(f, "{registro}");
    }
    if !stderr.is_empty() {
        let _ = std::io::stderr().write_all(stderr.as_bytes());
    }
    std::process::exit(codigo);
}

/// JSON de um objeto só com textos, sem depender de crate.
fn serde_json_minimo(campos: &[(&str, &str)]) -> String {
    let esc = |s: &str| {
        let mut o = String::from("\"");
        for c in s.chars() {
            match c {
                '"' => o.push_str("\\\""),
                '\\' => o.push_str("\\\\"),
                c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
                c => o.push(c),
            }
        }
        o.push('"');
        o
    };
    let corpo: Vec<String> = campos.iter().map(|(k, v)| format!("{}:{}", esc(k), esc(v))).collect();
    format!("{{{}}}", corpo.join(","))
}
