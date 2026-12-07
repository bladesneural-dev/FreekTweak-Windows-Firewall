//! Executable metadata — FileDescription / CompanyName pulled straight out
//! of the PE version resource, so lists (autoruns, firewall rules) can show
//! human-readable "Synaptics Audio Driver — Synaptics Inc." instead of a
//! bare cryptic path.

use std::path::PathBuf;

/// Extract the executable path from a command string like
/// `"C:\App\run.exe" -flag`, `C:\App\run.exe /x`, `%ProgramFiles%\x\y.exe -a`
/// or a bare `app.exe`. Returns None when nothing exe-shaped is found.
pub fn exe_from_command(command: &str) -> Option<String> {
    let cmd = command.trim();
    let raw = if cmd.starts_with('"') {
        cmd[1..].split('"').next()?.to_string()
    } else {
        match cmd.to_lowercase().find(".exe") {
            Some(i) => cmd[..i + 4].to_string(),
            None => cmd.split_whitespace().next()?.to_string(),
        }
    };
    Some(expand_env(&raw))
}

/// Expand `%VAR%` segments using the process environment (Windows lookup is
/// case-insensitive, so plain env::var works).
fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        match rest[i + 1..].find('%') {
            Some(j) => {
                let name = &rest[i + 1..i + 1 + j];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => out.push_str(&rest[i..i + 2 + j]),
                }
                rest = &rest[i + 2 + j..];
            }
            None => {
                out.push_str(&rest[i..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

/// (FileDescription, CompanyName) — either may be empty. None when the file
/// has no version resource or does not exist.
pub fn describe(path: &str) -> Option<(String, String)> {
    let p = PathBuf::from(path);
    if !p.is_file() {
        return None;
    }
    imp::describe(path)
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Storage::FileSystem::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    unsafe fn query_str(block: &[u8], lang: u16, cp: u16, field: &str) -> Option<String> {
        let sub = wide(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{field}"));
        let mut ptr: *mut u16 = std::ptr::null_mut();
        let mut len: u32 = 0;
        if VerQueryValueW(
            block.as_ptr() as *const _,
            sub.as_ptr(),
            &mut ptr as *mut _ as *mut _,
            &mut len,
        ) != 0
            && !ptr.is_null()
            && len > 0
        {
            let s = std::slice::from_raw_parts(ptr, (len as usize).saturating_sub(1));
            let v = String::from_utf16_lossy(s).trim().to_string();
            if !v.is_empty() {
                return Some(v);
            }
        }
        None
    }

    pub fn describe(path: &str) -> Option<(String, String)> {
        let file = wide(path);
        unsafe {
            let mut handle = 0u32;
            let size = GetFileVersionInfoSizeW(file.as_ptr(), &mut handle);
            if size == 0 {
                return None;
            }
            let mut buf = vec![0u8; size as usize];
            if GetFileVersionInfoW(file.as_ptr(), 0, size, buf.as_mut_ptr() as *mut _) == 0 {
                return None;
            }

            // Preferred (lang, codepage) list: the file's own translation
            // table first, then the usual fallbacks. Each Translation entry
            // packs lang in the low word and codepage in the high word.
            let mut pairs: Vec<(u16, u16)> = Vec::new();
            let mut ptr: *mut u32 = std::ptr::null_mut();
            let mut len: u32 = 0;
            let sub = wide("\\VarFileInfo\\Translation");
            if VerQueryValueW(
                buf.as_ptr() as *const _,
                sub.as_ptr(),
                &mut ptr as *mut _ as *mut _,
                &mut len,
            ) != 0
                && !ptr.is_null()
            {
                for v in std::slice::from_raw_parts(ptr, (len / 4) as usize) {
                    pairs.push(((*v & 0xFFFF) as u16, (*v >> 16) as u16));
                }
            }
            for p in [(0x0409, 0x04B0), (0x0409, 0x04E4), (0, 0x04B0)] {
                if !pairs.contains(&p) {
                    pairs.push(p);
                }
            }

            let mut desc = String::new();
            let mut company = String::new();
            for (lang, cp) in pairs {
                if desc.is_empty() {
                    desc = query_str(&buf, lang, cp, "FileDescription").unwrap_or_default();
                }
                if company.is_empty() {
                    company = query_str(&buf, lang, cp, "CompanyName").unwrap_or_default();
                }
                if !desc.is_empty() && !company.is_empty() {
                    break;
                }
            }
            Some((desc, company))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn describe(_path: &str) -> Option<(String, String)> {
        None
    }
}
