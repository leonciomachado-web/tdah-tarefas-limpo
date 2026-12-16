//! `uv_fs_stat` do libuv 1.52.1 (o do Node 24) no Windows, só para dizer se é pasta. É o que o
//! `fs.statSync(caminho)` faz depois do `toNamespacedPath` (`caminho_win32::para_namespace`).
//!
//! A cadeia de `fs__stat_impl_from_path`, em `src/win/fs.c`:
//! 1. `GetFileInformationByName(FileStatBasicByNameInfo)`, sem abrir o arquivo. Erro 2, 3, 21 ou
//!    67 = falha final; outro erro, ou ponto de reparse, segue para o 2. `FILE_DEVICE_NULL` é o
//!    dispositivo nulo (não é pasta).
//! 2. `CreateFileW(FILE_READ_ATTRIBUTES, compartilhamento total, FILE_FLAG_BACKUP_SEMANTICS)` e os
//!    atributos pelo handle. Falha que não seja acesso negado (5) ou violação de compartilhamento
//!    (32) = falha final.
//! 3. `fs__stat_directory`: corta o caminho no último `\`, `/` ou `:`, recusa nome com `*?<>"`,
//!    abre a parte de cima com `FILE_LIST_DIRECTORY` e lista só o nome (`NtQueryDirectoryFile`,
//!    `FileIdFullDirectoryInformation`). Ponto de reparse aqui = falha. Em `\\?\C:\pagefile.sys`
//!    a parte de cima é `\\?\C:`, o volume, que só abre como admin: daí o EPERM do Node.
//!
//! Limite conhecido: o passo 3 do libuv ainda consulta o volume e o dispositivo pelo handle da
//! pasta (`NtQueryVolumeInformationFile`) e falha se essas consultas falharem; aqui elas não são
//! feitas. Com a pasta já aberta, elas não falham na prática.

/// `Some(é_pasta)` quando o `statSync` responderia; `None` quando lançaria.
pub fn eh_diretorio(caminho: &str) -> Option<bool> {
    // O Node recusa NUL antes do libuv (ERR_INVALID_ARG_VALUE); na API crua ele cortaria o texto.
    if caminho.contains('\0') {
        return None;
    }
    sys::eh_diretorio(caminho)
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use std::sync::OnceLock;

    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const ATRIB_PASTA: u32 = 0x10;
    const ATRIB_REPARSE: u32 = 0x400;
    const FILE_DEVICE_NULL: u32 = 0x15;
    const FILE_STAT_BASIC_BY_NAME_INFO: i32 = 3;
    const FILE_ID_FULL_DIRECTORY_INFORMATION: i32 = 38;
    const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005_u32 as i32;

    /// `FILE_STAT_BASIC_INFORMATION` (winapi.h do libuv).
    #[repr(C)]
    struct StatBasico {
        file_id: i64,
        criacao: i64,
        acesso: i64,
        escrita: i64,
        mudanca: i64,
        alocado: i64,
        fim: i64,
        atributos: u32,
        reparse_tag: u32,
        links: u32,
        tipo_dispositivo: u32,
        caracteristicas: u32,
        reservado: u32,
        volume: i64,
        file_id128: [u8; 16],
    }

    #[repr(C)]
    struct TextoUnicode {
        tamanho: u16,
        maximo: u16,
        buffer: *const u16,
    }

    type PorNome = unsafe extern "system" fn(*const u16, i32, *mut c_void, u32) -> i32;

    unsafe extern "system" {
        fn LoadLibraryW(nome: *const u16) -> *mut c_void;
        fn GetProcAddress(modulo: *mut c_void, nome: *const u8) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQueryDirectoryFile(
            arquivo: *mut c_void,
            evento: *mut c_void,
            apc: *mut c_void,
            contexto: *mut c_void,
            status: *mut [usize; 2],
            info: *mut c_void,
            tamanho: u32,
            classe: i32,
            uma_so: u8,
            mascara: *const TextoUnicode,
            recomecar: u8,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// O libuv acha a função no api set `api-ms-win-core-file-l2-1-4.dll` (Windows 11 24H2+).
    fn por_nome() -> Option<PorNome> {
        static F: OnceLock<Option<PorNome>> = OnceLock::new();
        *F.get_or_init(|| {
            // SAFETY: nomes terminados em zero; o módulo carregado fica até o fim do processo.
            unsafe {
                let m = LoadLibraryW(wide("api-ms-win-core-file-l2-1-4.dll").as_ptr());
                if m.is_null() {
                    return None;
                }
                let p = GetProcAddress(m, c"GetFileInformationByName".as_ptr().cast());
                (!p.is_null()).then(|| std::mem::transmute::<*mut c_void, PorNome>(p))
            }
        })
    }

    enum Passo1 {
        Pronto(bool),
        Falhou,
        Lento,
    }

    fn passo1(caminho: &str) -> Passo1 {
        let Some(f) = por_nome() else { return Passo1::Lento };
        let w = wide(caminho);
        let mut info = std::mem::MaybeUninit::<StatBasico>::zeroed();
        // SAFETY: buffer do tamanho da estrutura; caminho terminado em zero.
        let ok = unsafe { f(w.as_ptr(), FILE_STAT_BASIC_BY_NAME_INFO, info.as_mut_ptr().cast(), size_of::<StatBasico>() as u32) };
        if ok == 0 {
            // SAFETY: lido logo depois da chamada que falhou.
            return match unsafe { GetLastError() } {
                2 | 3 | 21 | 67 => Passo1::Falhou,
                _ => Passo1::Lento,
            };
        }
        // SAFETY: a chamada deu certo e preencheu a estrutura (zerada antes).
        let info = unsafe { info.assume_init() };
        if info.atributos & ATRIB_REPARSE != 0 {
            return Passo1::Lento;
        }
        if info.tipo_dispositivo == FILE_DEVICE_NULL {
            return Passo1::Pronto(false);
        }
        Passo1::Pronto(info.atributos & ATRIB_PASTA != 0)
    }

    pub fn eh_diretorio(caminho: &str) -> Option<bool> {
        match passo1(caminho) {
            Passo1::Pronto(d) => return Some(d),
            Passo1::Falhou => return None,
            Passo1::Lento => {}
        }
        let aberto = std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(Path::new(caminho));
        match aberto {
            Ok(f) => f.metadata().ok().map(|m| m.is_dir()),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => pela_pasta(caminho),
            Err(_) => None,
        }
    }

    /// `fs__stat_directory`.
    fn pela_pasta(caminho: &str) -> Option<bool> {
        let p: Vec<u16> = caminho.encode_utf16().collect();
        let eh_sep = |c: u16| c == b'\\' as u16 || c == b'/' as u16;
        let mut corte = p.len();
        let mut tem_nome = false;
        while corte > 0 && !eh_sep(p[corte - 1]) && p[corte - 1] != b':' as u16 {
            if p[corte - 1] != b'.' as u16 {
                tem_nome = true;
            }
            corte -= 1;
        }
        let (pasta, nome): (Vec<u16>, &[u16]) = if corte == 0 && tem_nome {
            (".".encode_utf16().collect(), &p[..])
        } else if corte > 0 && eh_sep(p[corte - 1]) {
            if tem_nome { (p[..corte - 1].to_vec(), &p[corte..]) } else { (p.clone(), &[]) }
        } else {
            (p.clone(), &[])
        };
        if nome.iter().any(|&c| b"*?><\"".iter().any(|&x| c == x as u16)) {
            return None;
        }
        let pasta = String::from_utf16_lossy(&pasta);
        let h = std::fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY)
            .share_mode(7)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(Path::new(&pasta))
            .ok()?;
        let mascara = TextoUnicode {
            tamanho: (nome.len() * 2) as u16,
            maximo: (nome.len() * 2) as u16,
            buffer: nome.as_ptr(),
        };
        let mut status = [0usize; 2];
        let mut buf = vec![0u64; 512]; // 4 KiB alinhados a 8: cabe a entrada inteira
        // SAFETY: handle aberto e síncrono; buffer e máscara vivem durante a chamada.
        let r = unsafe {
            NtQueryDirectoryFile(
                h.as_raw_handle().cast(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut status,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                FILE_ID_FULL_DIRECTORY_INFORMATION,
                1,
                &mascara,
                1,
            )
        };
        if r < 0 && r != STATUS_BUFFER_OVERFLOW {
            return None;
        }
        // FileAttributes fica no byte 56 de FILE_ID_FULL_DIR_INFORMATION.
        let atributos = (buf[7] & 0xFFFF_FFFF) as u32;
        if atributos & ATRIB_REPARSE != 0 {
            return None;
        }
        Some(atributos & ATRIB_PASTA != 0)
    }
}

#[cfg(not(windows))]
mod sys {
    pub fn eh_diretorio(caminho: &str) -> Option<bool> {
        std::fs::metadata(caminho).ok().map(|m| m.is_dir())
    }
}
