//! `path.win32.normalize`, `path.win32.resolve` (um argumento) e `path.win32.toNamespacedPath`
//! do Node 24 (`lib/path.js` da v24.22.3), e o `fs.statSync` que usa o caminho com prefixo.
//!
//! Tudo em unidades UTF-16, como o JS: os índices, o `slice` (com índice negativo) e o tamanho
//! dos segmentos. Prova: `node rust/f3/caminho-win32-casos.mjs` grava os casos do Node e o teste
//! `caminho_win32_igual_ao_node` os confere.


const BARRA: u16 = b'/' as u16;
const CONTRA: u16 = b'\\' as u16;
const PONTO: u16 = b'.' as u16;
const DOIS_PONTOS: u16 = b':' as u16;
const INTERROGA: u16 = b'?' as u16;

fn sep(c: u16) -> bool {
    c == BARRA || c == CONTRA
}

fn letra(c: u16) -> bool {
    (u16::from(b'A')..=u16::from(b'Z')).contains(&c) || (u16::from(b'a')..=u16::from(b'z')).contains(&c)
}

fn u(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// `charCodeAt` fora do texto é NaN, que não é igual a nada.
fn em(p: &[u16], i: usize) -> Option<u16> {
    p.get(i).copied()
}

/// `String.prototype.slice(inicio, fim)`, com índice negativo contado do fim.
fn fatia(p: &[u16], inicio: isize, fim: isize) -> Vec<u16> {
    let n = p.len() as isize;
    let ajusta = |i: isize| if i < 0 { (n + i).max(0) } else { i.min(n) } as usize;
    let (a, b) = (ajusta(inicio), ajusta(fim));
    if a >= b { Vec::new() } else { p[a..b].to_vec() }
}

fn indice_de(p: &[u16], c: u16, desde: usize) -> Option<usize> {
    p.iter().skip(desde).position(|&x| x == c).map(|i| i + desde)
}

/// `path.indexOf(':')`, com -1 quando não há.
fn dois_pontos(p: &[u16]) -> isize {
    indice_de(p, DOIS_PONTOS, 0).map_or(-1, |i| i as isize)
}

const RESERVADOS: [&str; 28] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1",
    "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "COM\u{b9}", "COM\u{b2}", "COM\u{b3}",
    "LPT\u{b9}", "LPT\u{b2}", "LPT\u{b3}",
];

/// `isWindowsReservedName(path, colonIndex)`: `slice(0, colonIndex)` (com -1 tira a última
/// unidade) em maiúsculas.
fn reservado(p: &[u16], indice: isize) -> bool {
    let parte = String::from_utf16_lossy(&fatia(p, 0, indice)).to_uppercase();
    RESERVADOS.contains(&parte.as_str())
}

/// `normalizeString(path, allowAboveRoot, '\\', isPathSeparator)`.
fn normalizar_trecho(p: &[u16], acima_da_raiz: bool) -> Vec<u16> {
    let mut res: Vec<u16> = Vec::new();
    let mut tam_ultimo: isize = 0;
    let mut ultima_barra: isize = -1;
    let mut pontos: i32 = 0;
    let mut c: u16 = 0;
    let n = p.len();
    for i in 0..=n {
        if i < n {
            c = p[i];
        } else if sep(c) {
            break;
        } else {
            c = BARRA;
        }
        let ii = i as isize;
        if sep(c) {
            if ultima_barra == ii - 1 || pontos == 1 {
                // nada
            } else if pontos == 2 {
                let termina_pp = res.len() >= 2 && res[res.len() - 1] == PONTO && res[res.len() - 2] == PONTO;
                if res.len() < 2 || tam_ultimo != 2 || !termina_pp {
                    if res.len() > 2 {
                        let barra = res.len() as isize - tam_ultimo - 1;
                        if barra == -1 {
                            res.clear();
                            tam_ultimo = 0;
                        } else {
                            res.truncate(barra as usize);
                            let ult = res.iter().rposition(|&x| x == CONTRA).map_or(-1, |k| k as isize);
                            tam_ultimo = res.len() as isize - 1 - ult;
                        }
                        ultima_barra = ii;
                        pontos = 0;
                        continue;
                    } else if !res.is_empty() {
                        res.clear();
                        tam_ultimo = 0;
                        ultima_barra = ii;
                        pontos = 0;
                        continue;
                    }
                }
                if acima_da_raiz {
                    if !res.is_empty() {
                        res.push(CONTRA);
                    }
                    res.extend([PONTO, PONTO]);
                    tam_ultimo = 2;
                }
            } else {
                let seg = &p[(ultima_barra + 1) as usize..i];
                if !res.is_empty() {
                    res.push(CONTRA);
                }
                res.extend_from_slice(seg);
                tam_ultimo = ii - ultima_barra - 1;
            }
            ultima_barra = ii;
            pontos = 0;
        } else if c == PONTO && pontos != -1 {
            pontos += 1;
        } else {
            pontos = -1;
        }
    }
    res
}

fn junta(partes: &[&[u16]]) -> Vec<u16> {
    partes.concat()
}

/// `path.win32.normalize(path)`.
pub fn normalize(texto: &str) -> String {
    String::from_utf16_lossy(&normalize16(&u(texto)))
}

fn normalize16(p: &[u16]) -> Vec<u16> {
    let len = p.len();
    if len == 0 {
        return u(".");
    }
    let mut fim_raiz = 0usize;
    let mut device: Option<Vec<u16>> = None;
    let mut absoluto = false;
    let c0 = p[0];
    if len == 1 {
        return if c0 == BARRA { u("\\") } else { p.to_vec() };
    }
    if sep(c0) {
        absoluto = true;
        if sep(p[1]) {
            let mut j = 2;
            let mut last = j;
            while j < len && !sep(p[j]) {
                j += 1;
            }
            if j < len && j != last {
                let primeira = p[last..j].to_vec();
                last = j;
                while j < len && sep(p[j]) {
                    j += 1;
                }
                if j < len && j != last {
                    last = j;
                    while j < len && !sep(p[j]) {
                        j += 1;
                    }
                    if j == len || j != last {
                        if primeira == [PONTO] || primeira == [INTERROGA] {
                            device = Some(junta(&[&u("\\\\"), &primeira]));
                            fim_raiz = 4;
                            let ci = dois_pontos(p);
                            let possivel = fatia(p, 4, ci + 1);
                            if reservado(&possivel, possivel.len() as isize - 1) {
                                device = Some(junta(&[&u("\\\\?\\"), &possivel]));
                                fim_raiz = 4 + possivel.len();
                            }
                        } else if j == len {
                            return junta(&[&u("\\\\"), &primeira, &u("\\"), &p[last..], &u("\\")]);
                        } else {
                            device = Some(junta(&[&u("\\\\"), &primeira, &u("\\"), &p[last..j]]));
                            fim_raiz = j;
                        }
                    }
                }
            }
        } else {
            fim_raiz = 1;
        }
    } else {
        let ci = dois_pontos(p);
        if ci > 0 {
            if letra(c0) && ci == 1 {
                device = Some(p[..2].to_vec());
                fim_raiz = 2;
                if len > 2 && sep(p[2]) {
                    absoluto = true;
                    fim_raiz = 3;
                }
            } else if reservado(p, ci) {
                device = Some(p[..=(ci as usize)].to_vec());
                fim_raiz = ci as usize + 1;
            }
        }
    }

    let mut cauda = if fim_raiz < len { normalizar_trecho(&p[fim_raiz.min(len)..], !absoluto) } else { Vec::new() };
    if cauda.is_empty() && !absoluto {
        cauda = u(".");
    }
    if !cauda.is_empty() && sep(p[len - 1]) {
        cauda.push(CONTRA);
    }
    if !absoluto && device.is_none() && p.contains(&DOIS_PONTOS) {
        if cauda.len() >= 2 && letra(cauda[0]) && cauda[1] == DOIS_PONTOS {
            return junta(&[&u(".\\"), &cauda]);
        }
        let mut indice = indice_de(p, DOIS_PONTOS, 0);
        while let Some(k) = indice {
            if k == len - 1 || sep(p[k + 1]) {
                return junta(&[&u(".\\"), &cauda]);
            }
            indice = indice_de(p, DOIS_PONTOS, k + 1);
        }
    }
    if reservado(p, dois_pontos(p)) {
        return junta(&[&u(".\\"), device.as_deref().unwrap_or(&[]), &cauda]);
    }
    match device {
        None if absoluto => junta(&[&u("\\"), &cauda]),
        None => cauda,
        Some(d) if absoluto => junta(&[&d, &u("\\"), &cauda]),
        Some(d) => junta(&[&d, &cauda]),
    }
}

/// O ambiente que o `resolve` lê: o diretório atual e as variáveis ocultas `=C:` (o
/// `process.env` do Windows não distingue maiúsculas).
pub struct Ambiente {
    pub cwd: String,
    pub unidades: Vec<(String, String)>,
}

impl Ambiente {
    /// O do processo: `process.cwd()` e as variáveis `=X:` do bloco de ambiente.
    pub fn do_processo() -> Self {
        let cwd = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        let unidades = std::env::vars_os()
            .filter_map(|(k, v)| {
                let k = k.to_string_lossy().into_owned();
                k.starts_with('=').then(|| (k, v.to_string_lossy().into_owned()))
            })
            .collect();
        Ambiente { cwd, unidades }
    }

    fn unidade(&self, device: &[u16]) -> Option<Vec<u16>> {
        let chave = format!("={}", String::from_utf16_lossy(device)).to_lowercase();
        self.unidades.iter().find(|(k, _)| k.to_lowercase() == chave).map(|(_, v)| u(v))
    }
}

fn minusculas(p: &[u16]) -> String {
    String::from_utf16_lossy(p).to_lowercase()
}

/// `path.win32.resolve(path)`, com um argumento só.
pub fn resolve(texto: &str, amb: &Ambiente) -> String {
    String::from_utf16_lossy(&resolve16(&u(texto), amb))
}

fn resolve16(arg: &[u16], amb: &Ambiente) -> Vec<u16> {
    let mut device_res: Vec<u16> = Vec::new();
    let mut cauda_res: Vec<u16> = Vec::new();
    let mut absoluto_res = false;
    // i = 0 (o argumento) e i = -1 (o diretório atual ou o da unidade).
    for i in [0i32, -1] {
        let path: Vec<u16> = if i == 0 {
            if arg.is_empty() {
                continue;
            }
            arg.to_vec()
        } else if device_res.is_empty() {
            let cwd = u(&amb.cwd);
            let rapido = arg.is_empty() || arg == [PONTO];
            if rapido && em(&cwd, 0).is_some_and(sep) {
                return cwd;
            }
            cwd
        } else {
            let mut p = amb.unidade(&device_res).filter(|v| !v.is_empty()).unwrap_or_else(|| u(&amb.cwd));
            if minusculas(&fatia(&p, 0, 2)) != minusculas(&device_res) && em(&p, 2) == Some(CONTRA) {
                p = junta(&[&device_res, &u("\\")]);
            }
            p
        };

        let len = path.len();
        let mut fim_raiz = 0usize;
        let mut device: Vec<u16> = Vec::new();
        let mut absoluto = false;
        let c0 = em(&path, 0);
        if len == 1 {
            if c0.is_some_and(sep) {
                fim_raiz = 1;
                absoluto = true;
            }
        } else if c0.is_some_and(sep) {
            absoluto = true;
            if em(&path, 1).is_some_and(sep) {
                let mut j = 2;
                let mut last = j;
                while j < len && !sep(path[j]) {
                    j += 1;
                }
                if j < len && j != last {
                    let primeira = path[last..j].to_vec();
                    last = j;
                    while j < len && sep(path[j]) {
                        j += 1;
                    }
                    if j < len && j != last {
                        last = j;
                        while j < len && !sep(path[j]) {
                            j += 1;
                        }
                        if j == len || j != last {
                            if primeira != [PONTO] && primeira != [INTERROGA] {
                                device = junta(&[&u("\\\\"), &primeira, &u("\\"), &path[last..j]]);
                                fim_raiz = j;
                            } else {
                                device = junta(&[&u("\\\\"), &primeira]);
                                fim_raiz = 4;
                            }
                        }
                    }
                }
            } else {
                fim_raiz = 1;
            }
        } else if c0.is_some_and(letra) && em(&path, 1) == Some(DOIS_PONTOS) {
            device = path[..2].to_vec();
            fim_raiz = 2;
            if len > 2 && sep(path[2]) {
                absoluto = true;
                fim_raiz = 3;
            }
        }

        if !device.is_empty() {
            if !device_res.is_empty() {
                if minusculas(&device) != minusculas(&device_res) {
                    continue;
                }
            } else {
                device_res = device;
            }
        }
        if absoluto_res {
            if !device_res.is_empty() {
                break;
            }
        } else {
            cauda_res = junta(&[&path[fim_raiz.min(len)..], &u("\\"), &cauda_res]);
            absoluto_res = absoluto;
            if absoluto && !device_res.is_empty() {
                break;
            }
        }
    }
    let cauda = normalizar_trecho(&cauda_res, !absoluto_res);
    if absoluto_res {
        junta(&[&device_res, &u("\\"), &cauda])
    } else {
        let r = junta(&[&device_res, &cauda]);
        if r.is_empty() { u(".") } else { r }
    }
}

/// `path.win32.toNamespacedPath(path)`: o caminho que o `fs` do Node entrega ao libuv.
pub fn para_namespace(texto: &str, amb: &Ambiente) -> String {
    let p = u(texto);
    if p.is_empty() {
        return String::new();
    }
    let r = resolve16(&p, amb);
    if r.len() <= 2 {
        return texto.to_string();
    }
    if r[0] == CONTRA {
        if r[1] == CONTRA {
            let c = r[2];
            if c != INTERROGA && c != PONTO {
                return String::from_utf16_lossy(&junta(&[&u("\\\\?\\UNC\\"), &r[2..]]));
            }
        }
    } else if letra(r[0]) && r[1] == DOIS_PONTOS && r[2] == CONTRA {
        return String::from_utf16_lossy(&junta(&[&u("\\\\?\\"), &r]));
    }
    String::from_utf16_lossy(&r)
}

/// `path.win32.dirname(path)`.
pub fn dirname(texto: &str) -> String {
    let p = u(texto);
    let len = p.len();
    if len == 0 {
        return ".".to_string();
    }
    if len == 1 {
        return if sep(p[0]) { texto.to_string() } else { ".".to_string() };
    }
    let mut fim_raiz: isize = -1;
    let mut offset = 0usize;
    if sep(p[0]) {
        fim_raiz = 1;
        offset = 1;
        if sep(p[1]) {
            let mut j = 2;
            let mut last = j;
            while j < len && !sep(p[j]) {
                j += 1;
            }
            if j < len && j != last {
                last = j;
                while j < len && sep(p[j]) {
                    j += 1;
                }
                if j < len && j != last {
                    last = j;
                    while j < len && !sep(p[j]) {
                        j += 1;
                    }
                    if j == len {
                        return texto.to_string();
                    }
                    if j != last {
                        fim_raiz = (j + 1) as isize;
                        offset = j + 1;
                    }
                }
            }
        }
    } else if letra(p[0]) && p[1] == DOIS_PONTOS {
        fim_raiz = if len > 2 && sep(p[2]) { 3 } else { 2 };
        offset = fim_raiz as usize;
    }
    let mut fim: isize = -1;
    let mut casou_barra = true;
    let mut i = len;
    while i > offset {
        i -= 1;
        if sep(p[i]) {
            if !casou_barra {
                fim = i as isize;
                break;
            }
        } else {
            casou_barra = false;
        }
    }
    if fim == -1 {
        if fim_raiz == -1 {
            return ".".to_string();
        }
        fim = fim_raiz;
    }
    String::from_utf16_lossy(&fatia(&p, 0, fim))
}

/// `path.win32.join(a, b)`.
pub fn join(a: &str, b: &str) -> String {
    let partes: Vec<Vec<u16>> = [a, b].iter().filter(|s| !s.is_empty()).map(|s| u(s)).collect();
    if partes.is_empty() {
        return ".".to_string();
    }
    let primeira = &partes[0];
    let mut juntado: Vec<u16> = partes.join(&CONTRA);
    let mut trocar = true;
    let mut barras = 0usize;
    if em(primeira, 0).is_some_and(sep) {
        barras += 1;
        if primeira.len() > 1 && sep(primeira[1]) {
            barras += 1;
            if primeira.len() > 2 {
                if sep(primeira[2]) {
                    barras += 1;
                } else {
                    trocar = false;
                }
            }
        }
    }
    if trocar {
        while barras < juntado.len() && sep(juntado[barras]) {
            barras += 1;
        }
        if barras >= 2 {
            juntado = junta(&[&u("\\"), &juntado[barras..]]);
        }
    }
    // Nome reservado em algum trecho (separado só por `\`): sem normalizar, `/` vira `\`.
    let com_reservado = juntado
        .split(|&c| c == CONTRA)
        .filter(|t| !t.is_empty())
        .any(|t| {
            let i = dois_pontos(t);
            i != -1 && reservado(t, i)
        });
    if com_reservado {
        let r: Vec<u16> = juntado.iter().map(|&c| if c == BARRA { CONTRA } else { c }).collect();
        return String::from_utf16_lossy(&r);
    }
    String::from_utf16_lossy(&normalize16(&juntado))
}

/// `fs.existsSync(path)` do Node 24 no Windows: `false` para NUL; senão o `ExistsSync` do C++
/// com o caminho com prefixo: `uv_fs_access` (`GetFileAttributesW`) e, se der certo, `uv_fs_stat`
/// (que falha, por exemplo, em atalho quebrado).
pub fn existe(texto: &str, amb: &Ambiente) -> bool {
    if texto.contains('\0') {
        return false;
    }
    let ns = para_namespace(texto, amb);
    atributos_ok(&ns) && crate::stat_win::eh_diretorio(&ns).is_some()
}

#[cfg(windows)]
fn atributos_ok(caminho: &str) -> bool {
    unsafe extern "system" {
        fn GetFileAttributesW(nome: *const u16) -> u32;
    }
    let w: Vec<u16> = caminho.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: texto terminado em zero, vivo durante a chamada.
    unsafe { GetFileAttributesW(w.as_ptr()) != u32::MAX }
}

#[cfg(not(windows))]
fn atributos_ok(caminho: &str) -> bool {
    std::fs::symlink_metadata(caminho).is_ok()
}

/// `fs.statSync(path).isDirectory()`: `None` quando o `statSync` lança. O stat do libuv do Node
/// 24 está em `stat_win`.
pub fn eh_diretorio_em(texto: &str, amb: &Ambiente) -> Option<bool> {
    crate::stat_win::eh_diretorio(&para_namespace(texto, amb))
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::Value;

    /// Casos gravados pelo Node (`rust/f3/caminho-win32-casos.mjs`).
    #[test]
    fn caminho_win32_igual_ao_node() {
        let texto = include_str!("../../f3/caminho-win32-casos.json");
        let doc: Value = serde_json::from_str(texto).expect("json dos casos");
        let amb = Ambiente {
            cwd: doc["cwd"].as_str().unwrap().to_string(),
            unidades: doc["unidades"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                .collect(),
        };
        let mut falhas = Vec::new();
        let casos = doc["casos"].as_array().unwrap();
        for c in casos {
            let entrada = c["p"].as_str().unwrap();
            let obtido = [
                normalize(entrada),
                resolve(entrada, &amb),
                para_namespace(entrada, &amb),
                dirname(entrada),
                join(entrada, "n.md"),
                join("", entrada),
            ];
            for (k, nome) in ["normalize", "resolve", "ns", "dirname", "join", "join0"].iter().enumerate() {
                if obtido[k] != c[nome].as_str().unwrap() {
                    falhas.push(format!("{nome}({entrada:?}): rust {:?} node {:?}", obtido[k], c[nome]));
                }
            }
        }
        assert!(falhas.is_empty(), "{} de {} casos diferentes:\n{}", falhas.len(), casos.len(), falhas.join("\n"));
    }
}
