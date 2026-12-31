//! Fast PID → (image name, exe path) map built from a Toolhelp32 snapshot
//! plus `QueryFullProcessImageNameW`. This replaces the per-refresh
//! `powershell Get-CimInstance Win32_Process` call — one snapshot and a few
//! handle opens, all in-process and all driver-free.

use std::collections::HashMap;

#[cfg(windows)]
pub fn pid_map() -> HashMap<u32, (String, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    use windows_sys::Win32::System::Threading::*;

    fn utf16_nul(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn process_path(pid: u32) -> String {
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if h.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                h,
                PROCESS_NAME_WIN32,
                buf.as_mut_ptr(),
                &mut len,
            );
            CloseHandle(h);
            if ok != 0 {
                String::from_utf16_lossy(&buf[..len as usize])
            } else {
                String::new()
            }
        }
    }

    let mut map = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return map;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut e);
        while ok != 0 {
            let pid = e.th32ProcessID;
            if pid != 0 {
                map.insert(pid, (utf16_nul(&e.szExeFile), process_path(pid)));
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
    }
    map
}

#[cfg(not(windows))]
pub fn pid_map() -> HashMap<u32, (String, String)> {
    HashMap::new()
}

/// One-off lookup for a pid the snapshot missed — typically a process that
/// started after the snapshot was taken. Returns (image name, exe path).
#[cfg(windows)]
pub fn resolve_pid(pid: u32) -> Option<(String, String)> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::*;

    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let name = path
            .rsplit('\\')
            .next()
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            None
        } else {
            Some((name, path))
        }
    }
}

#[cfg(not(windows))]
pub fn resolve_pid(_pid: u32) -> Option<(String, String)> {
    None
}
