//! Live self-test of fullscreen detection (dev tool, not shipped).
//!
//! Creates a borderless window covering the whole primary monitor — exactly
//! what a borderless-windowed game looks like to the system — brings it to
//! the foreground and checks what the detection reports. Then closes the
//! window and checks that detection clears.

use freektweak_core::quiet::fullscreen_active;

#[cfg(windows)]
fn main() {
    use std::mem::zeroed;
    use std::thread::sleep;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClassNameW, GetDesktopWindow,
        GetForegroundWindow, GetWindowRect, RegisterClassW, SetForegroundWindow, ShowWindow,
        SW_SHOW, WNDCLASSW, WS_EX_TOPMOST, WS_POPUP,
    };

    unsafe {
        // Measure the primary monitor.
        let mon = MonitorFromWindow(GetDesktopWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(mon, &mut mi);
        let m = mi.rcMonitor;
        println!("monitor: {}x{} at {},{}", m.right - m.left, m.bottom - m.top, m.left, m.top);

        println!("baseline (before window): fullscreen_active = {}", fullscreen_active());

        // Register a scratch window class.
        let class_name: Vec<u16> = "FtkFsTest\0".encode_utf16().collect();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(def_window_proc_w),
            lpszClassName: class_name.as_ptr(),
            ..zeroed()
        };
        RegisterClassW(&wc);

        let hwnd: HWND = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP,
            m.left,
            m.top,
            m.right - m.left,
            m.bottom - m.top,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        if hwnd.is_null() {
            println!("FAIL: could not create test window");
            return;
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        sleep(Duration::from_millis(500));

        // Diagnostics: what is foreground now?
        let fg = GetForegroundWindow();
        let mut cls = [0u16; 64];
        let n = GetClassNameW(fg, cls.as_mut_ptr(), 64);
        let fg_class = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
        let mut rc = RECT::default();
        GetWindowRect(fg, &mut rc);
        println!(
            "foreground now: class={:?} rect=({},{} -> {},{})",
            fg_class, rc.left, rc.top, rc.right, rc.bottom
        );

        let detected = fullscreen_active();
        println!("with borderless fullscreen window foreground: fullscreen_active = {}", detected);

        DestroyWindow(hwnd);
        sleep(Duration::from_millis(300));
        println!("after closing: fullscreen_active = {}", fullscreen_active());

        if detected {
            println!("SELFTEST PASS: borderless fullscreen detected");
        } else {
            println!("SELFTEST FAIL: borderless fullscreen NOT detected");
        }
    }
}

#[cfg(windows)]
unsafe extern "system" fn def_window_proc_w(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(not(windows))]
fn main() {
    println!("windows-only selftest");
}
