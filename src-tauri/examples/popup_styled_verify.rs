#[path = "../src/popup.rs"]
mod popup;

use std::thread::sleep;
use std::time::Duration;

use windows_sys::Win32::Foundation::{COLORREF, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetDC, GetMonitorInfoW, GetPixel, MonitorFromPoint, ReleaseDC, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowRect, IsWindowVisible, PostMessageW, WM_LBUTTONUP,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn colorref(hex: u32) -> COLORREF {
    ((hex >> 16) & 0xff) | (hex & 0xff00) | ((hex & 0xff) << 16)
}

fn work_area() -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(
            windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
            MONITOR_DEFAULTTOPRIMARY,
        );
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}

fn pixel(x: i32, y: i32) -> COLORREF {
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let c = GetPixel(dc, x, y);
        ReleaseDC(std::ptr::null_mut(), dc);
        c
    }
}

fn find_popup() -> HWND {
    let class = wide("FreekTweakNativePopup");
    unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) }
}

fn verify_theme(theme: &str, bg_hex: u32, accent_hex: u32, check_icon: bool) -> Result<(), String> {
    let before_fg = unsafe { GetForegroundWindow() };
    let path = if check_icon {
        Some(r"C:\Windows\System32\notepad.exe".to_string())
    } else {
        None
    };
    popup::show_styled(
        format!("{} themed popup", theme),
        "Long body text wraps to at most two lines and is ellipsized here for verification."
            .to_string(),
        theme.to_string(),
        path,
    )?;
    sleep(Duration::from_millis(350));

    let hwnd = find_popup();
    if hwnd.is_null() {
        return Err(format!("{theme}: popup window not found"));
    }
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return Err(format!("{theme}: popup is not visible"));
    }
    let mut rect = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rect) };
    let work = work_area();
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width != 324 || height != 88 {
        return Err(format!("{theme}: unexpected size {width}x{height}"));
    }
    if rect.right != work.right - 16 || rect.bottom != work.bottom - 16 {
        return Err(format!(
            "{theme}: unexpected position ({},{})-({},{}), work right/bottom {}/{}",
            rect.left, rect.top, rect.right, rect.bottom, work.right, work.bottom
        ));
    }
    if unsafe { GetForegroundWindow() } != before_fg {
        return Err(format!("{theme}: foreground window changed"));
    }

    let cx = rect.left;
    let cy = rect.top;
    let bg = colorref(bg_hex);
    let accent = colorref(accent_hex);
    let bg_pixel = pixel(cx + 318, cy + 44);
    let accent_pixel = pixel(cx + 2, cy + 44);
    if bg_pixel != bg {
        return Err(format!("{theme}: bg pixel {bg_pixel:#x}, expected {bg:#x}"));
    }
    if accent_pixel != accent {
        return Err(format!(
            "{theme}: accent pixel {accent_pixel:#x}, expected {accent:#x}"
        ));
    }

    if check_icon {
        let mut non_bg = 0;
        for x in cx + 15..cx + 45 {
            for y in cy + 29..cy + 59 {
                let c = pixel(x, y);
                if c != bg && c != accent {
                    non_bg += 1;
                }
            }
        }
        if non_bg < 8 {
            return Err(format!(
                "{theme}: icon area appears blank/non-icon ({non_bg} non-bg pixels)"
            ));
        }
        println!("{theme}: rect=({},{})-({},{}), bg/accent pixels OK, foreground unchanged, icon pixels={}", rect.left, rect.top, rect.right, rect.bottom, non_bg);
    } else {
        println!(
            "{theme}: rect=({},{})-({},{}), bg/accent pixels OK, foreground unchanged",
            rect.left, rect.top, rect.right, rect.bottom
        );
    }

    sleep(Duration::from_millis(7200));
    let gone = unsafe { IsWindowVisible(hwnd) } == 0;
    if !gone {
        return Err(format!("{theme}: popup did not disappear"));
    }
    println!("{theme}: disappeared after timeout");
    Ok(())
}

fn verify_close_and_queue() -> Result<(), String> {
    popup::show_styled(
        "close test".to_string(),
        "first popup".to_string(),
        "obsidian".to_string(),
        None,
    )?;
    sleep(Duration::from_millis(200));
    let first = find_popup();
    if first.is_null() {
        return Err("close test: first popup not found".to_string());
    }

    let queued = std::thread::spawn(|| {
        popup::show_styled(
            "queued test".to_string(),
            "second popup".to_string(),
            "neon".to_string(),
            None,
        )
    });
    sleep(Duration::from_millis(150));

    let lparam = (14 << 16) | 310;
    if unsafe { PostMessageW(first, WM_LBUTTONUP, 0, lparam) } == 0 {
        return Err("close test: PostMessageW failed".to_string());
    }
    let started = std::time::Instant::now();
    let mut closed = false;
    for _ in 0..30 {
        if unsafe { IsWindowVisible(first) } == 0 {
            closed = true;
            break;
        }
        sleep(Duration::from_millis(50));
    }
    if !closed {
        return Err("close test: first popup did not close early".to_string());
    }
    let close_ms = started.elapsed().as_millis();

    let queued_result = queued
        .join()
        .map_err(|_| "close test: queued thread panicked".to_string())?;
    queued_result?;
    sleep(Duration::from_millis(150));
    let second = find_popup();
    if second.is_null() || unsafe { IsWindowVisible(second) } == 0 {
        return Err("close test: queued popup was not shown".to_string());
    }
    println!(
        "close test: first closed early in {}ms; queued popup appeared",
        close_ms
    );

    if unsafe { PostMessageW(second, WM_LBUTTONUP, 0, lparam) } == 0 {
        return Err("close test: cleanup PostMessageW failed".to_string());
    }
    sleep(Duration::from_millis(300));
    if unsafe { IsWindowVisible(second) } != 0 {
        return Err("close test: queued popup did not close".to_string());
    }
    println!("close test: queued popup closed");
    Ok(())
}

#[cfg(debug_assertions)]
fn verify_mute_queue() -> Result<(), String> {
    popup::show_styled(
        "mute blocker".to_string(),
        "keeps the worker busy".to_string(),
        "obsidian".to_string(),
        None,
    )?;
    sleep(Duration::from_millis(200));
    let blocker = find_popup();
    if blocker.is_null() {
        return Err("mute test: blocker popup not found".to_string());
    }

    let same_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let other_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let same_done_thread = same_done.clone();
    let same = std::thread::spawn(move || {
        let result = popup::show_interactive(
            "same app".to_string(),
            "must be removed while queued".to_string(),
            "obsidian".to_string(),
            Some(r"C:\FOO\Bar.exe".to_string()),
            "Mute notifications".to_string(),
            Box::new(|_| {}),
        );
        same_done_thread.store(true, std::sync::atomic::Ordering::SeqCst);
        result
    });
    let other_done_thread = other_done.clone();
    let other = std::thread::spawn(move || {
        let result = popup::show_interactive(
            "other folder".to_string(),
            "must remain queued".to_string(),
            "neon".to_string(),
            Some(r"C:\OTHER\Bar.exe".to_string()),
            "Mute notifications".to_string(),
            Box::new(|_| {}),
        );
        other_done_thread.store(true, std::sync::atomic::Ordering::SeqCst);
        result
    });
    sleep(Duration::from_millis(250));

    let (callback_tx, callback_rx) = std::sync::mpsc::channel();
    popup::perform_mute_for_test(
        std::ptr::null_mut(),
        r"c:\foo\bar.exe".to_string(),
        Box::new(move |path| {
            callback_tx.send(path).unwrap();
        }),
    );
    let callback_path = callback_rx
        .recv_timeout(Duration::from_millis(500))
        .map_err(|e| format!("mute test: callback missing: {e}"))?;
    if callback_path != r"c:\foo\bar.exe" {
        return Err(format!(
            "mute test: unexpected callback path {callback_path}"
        ));
    }
    sleep(Duration::from_millis(250));
    if !same_done.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("mute test: same-path queued waiter was not released".to_string());
    }
    if other_done.load(std::sync::atomic::Ordering::SeqCst) {
        return Err("mute test: different-folder notification was incorrectly removed".to_string());
    }
    same.join()
        .map_err(|_| "mute test: same thread panicked".to_string())??;

    let lparam = (14 << 16) | 310;
    if unsafe { PostMessageW(blocker, WM_LBUTTONUP, 0, lparam) } == 0 {
        return Err("mute test: blocker close post failed".to_string());
    }
    other
        .join()
        .map_err(|_| "mute test: other thread panicked".to_string())??;
    sleep(Duration::from_millis(180));
    let remaining = find_popup();
    if remaining.is_null() || unsafe { IsWindowVisible(remaining) } == 0 {
        return Err("mute test: different-folder queued popup did not appear".to_string());
    }
    if unsafe { PostMessageW(remaining, WM_LBUTTONUP, 0, lparam) } == 0 {
        return Err("mute test: cleanup close post failed".to_string());
    }
    println!(
        "mute test: case-insensitive same path removed; different folder remained and appeared"
    );
    Ok(())
}

fn main() {
    verify_theme("obsidian", 0x151c2c, 0x5b8cff, true).unwrap();
    verify_theme("neon", 0x0c1220, 0x22d3ee, false).unwrap();
    verify_theme("glacier", 0xffffff, 0x3b6fe0, false).unwrap();
    verify_close_and_queue().unwrap();
    #[cfg(debug_assertions)]
    verify_mute_queue().unwrap();
    println!("styled popup verification OK");
}
