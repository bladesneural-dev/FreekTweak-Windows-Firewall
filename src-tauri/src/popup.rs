//! Non-activating native Windows notification popup shared by the desktop clients.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateRoundRectRgn, CreateSolidBrush, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetDC, GetDeviceCaps, GetMonitorInfoW, GetStockObject, LineTo,
    MonitorFromPoint, MoveToEx, ReleaseDC, RoundRect, SelectObject, SetBkMode, SetTextColor,
    SetWindowRgn, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_TOP, DT_WORDBREAK, DT_WORD_ELLIPSIS,
    FF_SWISS, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, LOGPIXELSY, MONITORINFO,
    MONITOR_DEFAULTTOPRIMARY, NULL_BRUSH, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
    VARIABLE_PITCH,
};
use windows_sys::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu,
    DestroyWindow, DispatchMessageW, DrawIconEx, GetClientRect, GetCursorPos, IsWindow,
    LoadCursorW, LoadIconW, PeekMessageW, RegisterClassW, ShowWindow, TrackPopupMenu,
    TranslateMessage, DI_NORMAL, HICON, IDC_ARROW, IDI_APPLICATION, MF_STRING, PM_REMOVE,
    SW_SHOWNOACTIVATE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CLOSE, WM_ERASEBKGND,
    WM_LBUTTONUP, WM_PAINT, WM_QUIT, WM_RBUTTONUP, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const CLASS_NAME: &str = "FreekTweakNativePopup";
const MAX_QUEUED: usize = 8;
const DISPLAY_TIME: Duration = Duration::from_secs(7);
const MUTE_MENU_ID: usize = 1;

pub type MuteCallback = Box<dyn FnOnce(String) + Send + 'static>;

struct Notice {
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
    mute_label: String,
    on_mute: Option<MuteCallback>,
    answer: SyncSender<Result<(), String>>,
}

#[derive(Clone, Copy)]
struct Palette {
    bg: COLORREF,
    text: COLORREF,
    dim: COLORREF,
    accent: COLORREF,
    border: COLORREF,
}

struct PaintState {
    title: Vec<u16>,
    body: Vec<u16>,
    palette: Palette,
    icon: HICON,
    icon_owned: bool,
    title_font: HFONT,
    body_font: HFONT,
    dpi: i32,
    path: Option<String>,
    mute_label: String,
}

impl Drop for PaintState {
    fn drop(&mut self) {
        unsafe {
            if !self.title_font.is_null() {
                DeleteObject(self.title_font);
            }
            if !self.body_font.is_null() {
                DeleteObject(self.body_font);
            }
            if self.icon_owned && !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

thread_local! {
    static PAINT_STATE: RefCell<Option<PaintState>> = RefCell::new(None);
    static MUTE_CALLBACK: RefCell<Option<MuteCallback>> = RefCell::new(None);
}

fn queue() -> &'static Mutex<VecDeque<Notice>> {
    static Q: OnceLock<Mutex<VecDeque<Notice>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn queue_condvar() -> &'static Condvar {
    static C: OnceLock<Condvar> = OnceLock::new();
    C.get_or_init(Condvar::new)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_text(s: &str, max_chars: usize) -> Vec<u16> {
    s.chars()
        .take(max_chars)
        .collect::<String>()
        .encode_utf16()
        .collect()
}

fn last_error(op: &str) -> String {
    format!("{} failed: {}", op, std::io::Error::last_os_error())
}

fn colorref(hex: u32) -> COLORREF {
    ((hex >> 16) & 0xff) | (hex & 0xff00) | ((hex & 0xff) << 16)
}

fn mix_hex(a: u32, b: u32, b_percent: u32) -> u32 {
    let a_percent = 100 - b_percent;
    let channel = |shift: u32| {
        let av = (a >> shift) & 0xff;
        let bv = (b >> shift) & 0xff;
        ((av * a_percent + bv * b_percent) / 100) << shift
    };
    channel(16) | channel(8) | channel(0)
}

fn palette(theme: &str) -> Palette {
    let (bg, text, dim, accent) = match theme {
        "neon" => (0x0c1220, 0xe8fbff, 0x8fa8c4, 0x22d3ee),
        "glacier" => (0xffffff, 0x16203a, 0x495778, 0x3b6fe0),
        _ => (0x151c2c, 0xeef3fb, 0x9aa7c2, 0x5b8cff),
    };
    Palette {
        bg: colorref(bg),
        text: colorref(text),
        dim: colorref(dim),
        accent: colorref(accent),
        border: colorref(mix_hex(bg, dim, 32)),
    }
}

fn scaled(value: i32, dpi: i32) -> i32 {
    (value * dpi + 48) / 96
}

fn normalize_path(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn remove_queued_path(path: &str) {
    let target = normalize_path(path);
    let mut q = queue().lock().unwrap();
    let mut kept = VecDeque::with_capacity(q.len());
    while let Some(notice) = q.pop_front() {
        let same = notice
            .path
            .as_deref()
            .map(|p| normalize_path(p) == target)
            .unwrap_or(false);
        if same {
            let _ = notice.answer.send(Ok(()));
        } else {
            kept.push_back(notice);
        }
    }
    *q = kept;
}

fn close_hit(hwnd: HWND, lparam: LPARAM) -> bool {
    let x = (lparam & 0xffff) as i16 as i32;
    let y = ((lparam >> 16) & 0xffff) as i16 as i32;
    let mut rc = RECT::default();
    unsafe { GetClientRect(hwnd, &mut rc) };
    let size = scaled(28, system_dpi());
    x >= rc.right - size && x < rc.right && y >= 0 && y < size
}

fn menu_details() -> Option<(String, String)> {
    PAINT_STATE.with(|cell| {
        let state_ref = cell.borrow();
        let state = state_ref.as_ref()?;
        let path = state.path.as_deref()?;
        if state.mute_label.is_empty() || !is_local_absolute_exe(path) {
            return None;
        }
        let name = std::path::Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path);
        Some((path.to_string(), format!("{}: {}", state.mute_label, name)))
    })
}

fn show_mute_menu(hwnd: HWND) {
    let Some((path, label)) = menu_details() else {
        return;
    };
    let command = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let label_wide = wide(&label);
        AppendMenuW(menu, MF_STRING, MUTE_MENU_ID, label_wide.as_ptr());
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let command = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        command
    };
    if command != MUTE_MENU_ID as i32 {
        return;
    }
    perform_mute(hwnd, path);
}

fn perform_mute(hwnd: HWND, path: String) {
    remove_queued_path(&path);
    let callback = MUTE_CALLBACK.with(|cell| cell.borrow_mut().take());
    if let Some(callback) = callback {
        callback(path);
    }
    if !hwnd.is_null() {
        unsafe { DestroyWindow(hwnd) };
    }
}

#[cfg(debug_assertions)]
#[doc(hidden)]
#[allow(dead_code)]
pub fn perform_mute_for_test(hwnd: HWND, path: String, on_mute: MuteCallback) {
    MUTE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = Some(on_mute);
    });
    perform_mute(hwnd, path);
}

unsafe extern "system" fn popup_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint_popup(hwnd);
            0
        }
        WM_LBUTTONUP => {
            if close_hit(hwnd, lparam) {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_RBUTTONUP => {
            show_mute_menu(hwnd);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn paint_popup(hwnd: HWND) {
    PAINT_STATE.with(|cell| {
        let state_ref = cell.borrow();
        let Some(state) = state_ref.as_ref() else {
            return;
        };
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc: HDC = BeginPaint(hwnd, &mut ps);
            if hdc.is_null() {
                return;
            }
            let mut rc = RECT::default();
            GetClientRect(hwnd, &mut rc);
            let dpi = state.dpi;
            let s = |v: i32| scaled(v, dpi);

            let bg_brush = CreateSolidBrush(state.palette.bg);
            FillRect(hdc, &rc, bg_brush);
            DeleteObject(bg_brush);

            let accent_brush = CreateSolidBrush(state.palette.accent);
            let mut edge = RECT {
                left: 0,
                top: 0,
                right: s(4),
                bottom: rc.bottom,
            };
            FillRect(hdc, &mut edge, accent_brush);
            DeleteObject(accent_brush);

            if !state.icon.is_null() {
                let icon_size = s(32);
                DrawIconEx(
                    hdc,
                    s(14),
                    (rc.bottom - icon_size) / 2,
                    state.icon,
                    icon_size,
                    icon_size,
                    0,
                    std::ptr::null_mut(),
                    DI_NORMAL,
                );
            }

            SetBkMode(hdc, TRANSPARENT as i32);
            let text_left = s(56);
            let close_left = rc.right - s(28);
            let text_right = close_left - s(6);

            let old_font = SelectObject(hdc, state.title_font);
            SetTextColor(hdc, state.palette.text);
            let mut title_rect = RECT {
                left: text_left,
                top: s(15),
                right: text_right,
                bottom: s(35),
            };
            if !state.title.is_empty() {
                DrawTextW(
                    hdc,
                    state.title.as_ptr(),
                    state.title.len() as i32,
                    &mut title_rect,
                    DT_LEFT | DT_TOP | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
                );
            }

            SelectObject(hdc, state.body_font);
            SetTextColor(hdc, state.palette.dim);
            let mut body_rect = RECT {
                left: text_left,
                top: s(38),
                right: text_right,
                bottom: rc.bottom - s(11),
            };
            if !state.body.is_empty() {
                DrawTextW(
                    hdc,
                    state.body.as_ptr(),
                    state.body.len() as i32,
                    &mut body_rect,
                    DT_LEFT | DT_TOP | DT_WORDBREAK | DT_WORD_ELLIPSIS | DT_NOPREFIX,
                );
            }
            SelectObject(hdc, old_font);

            let border_pen = CreatePen(PS_SOLID, 1, state.palette.border);
            let null_brush = GetStockObject(NULL_BRUSH);
            let old_pen = SelectObject(hdc, border_pen);
            let old_brush = SelectObject(hdc, null_brush);
            RoundRect(hdc, 0, 0, rc.right, rc.bottom, s(14), s(14));
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            DeleteObject(border_pen);

            let close_pen = CreatePen(PS_SOLID, 1, state.palette.dim);
            let old_close_pen = SelectObject(hdc, close_pen);
            let close_left = rc.right - s(28);
            let x1 = close_left + s(10);
            let y1 = s(10);
            let x2 = close_left + s(18);
            let y2 = s(18);
            MoveToEx(hdc, x1, y1, std::ptr::null_mut());
            LineTo(hdc, x2, y2);
            MoveToEx(hdc, x2, y1, std::ptr::null_mut());
            LineTo(hdc, x1, y2);
            SelectObject(hdc, old_close_pen);
            DeleteObject(close_pen);

            EndPaint(hwnd, &mut ps);
        }
    });
}

fn register_class() -> Result<(), String> {
    let class_name = wide(CLASS_NAME);
    let mut wc = WNDCLASSW::default();
    wc.lpfnWndProc = Some(popup_wndproc);
    wc.hCursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) };
    wc.lpszClassName = class_name.as_ptr();
    if unsafe { RegisterClassW(&wc) } == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(1410) {
            return Err(format!("RegisterClassW failed: {err}"));
        }
    }
    Ok(())
}

fn primary_work_area() -> Result<RECT, String> {
    let point = POINT { x: 0, y: 0 };
    let monitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY) };
    if monitor.is_null() {
        return Err(last_error("MonitorFromPoint"));
    }
    let mut info = MONITORINFO::default();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return Err(last_error("GetMonitorInfoW"));
    }
    Ok(info.rcWork)
}

fn system_dpi() -> i32 {
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(hdc, LOGPIXELSY as i32);
        ReleaseDC(std::ptr::null_mut(), hdc);
        if dpi <= 0 {
            96
        } else {
            dpi
        }
    }
}

fn make_font(dpi: i32, px: i32, weight: i32) -> Result<HFONT, String> {
    let face = wide("Segoe UI");
    let font = unsafe {
        CreateFontW(
            -scaled(px, dpi),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (VARIABLE_PITCH | FF_SWISS) as u32,
            face.as_ptr(),
        )
    };
    if font.is_null() {
        Err(last_error("CreateFontW"))
    } else {
        Ok(font)
    }
}

fn is_local_absolute_exe(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() < 5
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || (bytes[2] != 92 && bytes[2] != 47)
    {
        return false;
    }
    std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe"))
        .unwrap_or(false)
}

unsafe fn shell_icon(path: &str) -> HICON {
    let path_wide = wide(path);
    let mut info = SHFILEINFOW::default();
    let result = SHGetFileInfoW(
        path_wide.as_ptr(),
        0,
        &mut info,
        std::mem::size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if result != 0 && !info.hIcon.is_null() {
        info.hIcon
    } else {
        std::ptr::null_mut()
    }
}

fn load_icon(path: Option<&str>) -> (HICON, bool) {
    if let Some(path) = path {
        if is_local_absolute_exe(path) {
            let icon = unsafe { shell_icon(path) };
            if !icon.is_null() {
                return (icon, true);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let icon = unsafe { shell_icon(&exe.to_string_lossy()) };
        if !icon.is_null() {
            return (icon, true);
        }
    }
    (
        unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) },
        false,
    )
}

fn clear_paint_state() {
    PAINT_STATE.with(|cell| {
        drop(cell.borrow_mut().take());
    });
    MUTE_CALLBACK.with(|cell| {
        drop(cell.borrow_mut().take());
    });
}

struct PopupSession {
    hwnd: HWND,
}

fn create_popup(
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
    mute_label: String,
    on_mute: Option<MuteCallback>,
) -> Result<PopupSession, String> {
    let dpi = system_dpi();
    let width = scaled(324, dpi);
    let height = scaled(88, dpi);
    let margin = scaled(16, dpi);
    let work = primary_work_area()?;
    let x = work.right - width - margin;
    let y = work.bottom - height - margin;

    let title_font = make_font(dpi, 14, FW_SEMIBOLD as i32)?;
    let body_font = match make_font(dpi, 13, FW_NORMAL as i32) {
        Ok(font) => font,
        Err(e) => {
            unsafe { DeleteObject(title_font) };
            return Err(e);
        }
    };
    let (icon, icon_owned) = load_icon(path.as_deref());
    MUTE_CALLBACK.with(|cell| {
        *cell.borrow_mut() = on_mute;
    });
    PAINT_STATE.with(|cell| {
        *cell.borrow_mut() = Some(PaintState {
            title: wide_text(&title, 120),
            body: wide_text(&body, 600),
            palette: palette(&theme),
            icon,
            icon_owned,
            title_font,
            body_font,
            dpi,
            path,
            mute_label,
        });
    });

    let cleanup = |err: String| {
        clear_paint_state();
        err
    };

    let class = wide(CLASS_NAME);
    let empty = wide("");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            x,
            y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(cleanup(last_error("CreateWindowExW popup")));
    }

    let radius = scaled(14, dpi);
    let region = unsafe { CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius) };
    if region.is_null() {
        let err = last_error("CreateRoundRectRgn");
        unsafe { DestroyWindow(hwnd) };
        return Err(cleanup(err));
    }
    if unsafe { SetWindowRgn(hwnd, region, 1) } == 0 {
        let err = last_error("SetWindowRgn");
        unsafe {
            DeleteObject(region);
            DestroyWindow(hwnd);
        }
        return Err(cleanup(err));
    }

    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if UpdateWindow(hwnd) == 0 {
            let err = last_error("UpdateWindow");
            DestroyWindow(hwnd);
            return Err(cleanup(err));
        }
    }

    Ok(PopupSession { hwnd })
}

fn finish_popup(session: PopupSession) {
    let started = Instant::now();
    'display: while started.elapsed() < DISPLAY_TIME {
        unsafe {
            let mut msg = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if IsWindow(session.hwnd) == 0 {
                    break 'display;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    unsafe {
        if IsWindow(session.hwnd) != 0 {
            DestroyWindow(session.hwnd);
        }
    }
    clear_paint_state();
}

fn run_popup(
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
    mute_label: String,
    on_mute: Option<MuteCallback>,
    answer: SyncSender<Result<(), String>>,
) {
    let session = match create_popup(title, body, theme, path, mute_label, on_mute) {
        Ok(session) => {
            let _ = answer.send(Ok(()));
            session
        }
        Err(e) => {
            let _ = answer.send(Err(e));
            return;
        }
    };
    finish_popup(session);
}

fn popup_worker() {
    let registration = register_class();
    loop {
        let notice = {
            let mut q = queue().lock().unwrap();
            while q.is_empty() {
                q = queue_condvar().wait(q).unwrap();
            }
            q.pop_front().unwrap()
        };
        match &registration {
            Ok(()) => run_popup(
                notice.title,
                notice.body,
                notice.theme,
                notice.path,
                notice.mute_label,
                notice.on_mute,
                notice.answer,
            ),
            Err(e) => {
                let _ = notice.answer.send(Err(e.clone()));
            }
        }
    }
}

fn ensure_worker() -> Result<(), String> {
    static WORKER: OnceLock<Result<(), String>> = OnceLock::new();
    let started = WORKER.get_or_init(|| {
        std::thread::Builder::new()
            .name("freektweak-popup".to_string())
            .spawn(popup_worker)
            .map(|_| ())
            .map_err(|e| e.to_string())
    });
    started.clone()
}

/// Show one non-activating popup near the primary work area's bottom-right corner.
/// Calls are serialized through a bounded queue; the popup itself lives for ~7 seconds.
#[allow(dead_code)]
pub fn show(title: String, body: String) -> Result<(), String> {
    show_styled(title, body, String::new(), None)
}

/// Themed variant used by examples and the Iced client. No mute action is attached.
pub fn show_styled(
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
) -> Result<(), String> {
    enqueue_notice(title, body, theme, path, String::new(), None)
}

/// Interactive themed popup used by the Tauri client. Right-clicking a popup
/// for a valid local executable offers the localized mute action; selecting it
/// removes queued notifications for the same executable and invokes the callback.
pub fn show_interactive(
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
    mute_label: String,
    on_mute: MuteCallback,
) -> Result<(), String> {
    enqueue_notice(title, body, theme, path, mute_label, Some(on_mute))
}

fn enqueue_notice(
    title: String,
    body: String,
    theme: String,
    path: Option<String>,
    mute_label: String,
    on_mute: Option<MuteCallback>,
) -> Result<(), String> {
    ensure_worker()?;
    let (answer, wait) = sync_channel(1);
    {
        let mut q = queue().lock().unwrap();
        if q.len() >= MAX_QUEUED {
            return Err("notification queue is full".to_string());
        }
        q.push_back(Notice {
            title,
            body,
            theme,
            path,
            mute_label,
            on_mute,
            answer,
        });
    }
    queue_condvar().notify_one();
    wait.recv()
        .map_err(|_| "notification worker stopped unexpectedly".to_string())?
}
