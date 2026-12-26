#[path = "../../src-tauri/src/popup.rs"]
mod popup;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowRect, IsWindowVisible,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn work_area() -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO::default();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        assert_ne!(GetMonitorInfoW(monitor, &mut info), 0);
        info.rcWork
    }
}

fn main() {
    let before_foreground = unsafe { GetForegroundWindow() };
    let worker = std::thread::spawn(|| {
        popup::show(
            "FreekTweak popup verification".to_string(),
            "This native popup should be visible without stealing focus.".to_string(),
        )
    });

    std::thread::sleep(std::time::Duration::from_millis(1200));
    let class = wide("FreekTweakNativePopup");
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    assert!(!hwnd.is_null(), "popup window was not created");
    assert_ne!(unsafe { IsWindowVisible(hwnd) }, 0, "popup is not visible");

    let mut rect = RECT::default();
    assert_ne!(unsafe { GetWindowRect(hwnd, &mut rect) }, 0);
    let work = work_area();
    assert!(rect.right <= work.right && rect.bottom <= work.bottom);
    assert!(rect.left >= work.left && rect.top >= work.top);
    assert!(work.right - rect.right >= 8, "popup is not near the right edge");
    assert!(work.bottom - rect.bottom >= 8, "popup is not near the bottom edge");
    assert_eq!(
        unsafe { GetForegroundWindow() },
        before_foreground,
        "popup stole foreground focus"
    );
    println!(
        "visible at ({}, {})-({}, {}), work area right/bottom {}/{}, foreground unchanged",
        rect.left, rect.top, rect.right, rect.bottom, work.right, work.bottom
    );

    let result = worker.join().expect("popup caller panicked");
    assert!(result.is_ok(), "popup creation failed: {:?}", result);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
    loop {
        let gone = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
        if gone.is_null() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "popup did not disappear");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!("popup disappeared after timeout; result OK");
}
