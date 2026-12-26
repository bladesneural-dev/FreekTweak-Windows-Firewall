//! Executable icons for the UI: extracts the same icon Explorer shows and
//! returns it as a `data:image/png;base64,…` URL the webview can display.
//! Results are cached per path — the monitor view asks for icons lazily and
//! this keeps repeat polls free.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const SIZE: i32 = 32;

fn cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static C: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// PNG data URL for the executable's icon (None when unavailable).
/// Cached — safe to call for every row on every refresh.
pub fn icon_b64(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    if let Some(v) = cache().lock().unwrap().get(path) {
        return v.clone();
    }
    let v = imp::extract(path);
    cache()
        .lock()
        .unwrap()
        .insert(path.to_string(), v.clone());
    v
}

// ---------- PNG encode (no image crate needed) ------------------------------

fn crc32(data: &[u8]) -> u32 {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(name);
    out.extend(data);
    out.extend(crc32(&out[out.len() - 4 - data.len()..]).to_be_bytes());
}

/// Minimal PNG encoder — zlib stream with stored (uncompressed) blocks.
fn png_rgba(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]); // 8-bit RGBA
    chunk(&mut out, b"IHDR", &ihdr);

    let row = w as usize * 4;
    let mut raw = Vec::with_capacity((row + 1) * h as usize);
    for y in 0..h as usize {
        raw.push(0); // filter: none
        raw.extend(&rgba[y * row..(y + 1) * row]);
    }
    let mut z = vec![0x78, 0x01]; // zlib header: deflate, 32K window, no dict
    let mut i = 0;
    while i < raw.len() || (raw.is_empty() && i == 0) {
        let n = (raw.len() - i).min(65535);
        let last = i + n >= raw.len();
        z.push(last as u8);
        z.extend((n as u16).to_le_bytes());
        z.extend((!(n as u16)).to_le_bytes());
        z.extend(&raw[i..i + n]);
        i += n;
        if n == 0 {
            break;
        }
    }
    z.extend(adler32(&raw).to_be_bytes());
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len() * 4 / 3 + 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        s.push(T[(b[0] >> 2) as usize] as char);
        s.push(T[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        s.push(if c.len() > 1 { T[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        s.push(if c.len() > 2 { T[(b[2] & 63) as usize] as char } else { '=' });
    }
    s
}

// ---------- Windows icon extraction ------------------------------------------

#[cfg(windows)]
mod imp {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    /// Icon → 32x32 PNG data URL. Draws the icon onto a top-down 32bpp DIB
    /// (alpha preserved), swaps BGRA→RGBA and wraps it in a PNG.
    pub fn extract(path: &str) -> Option<String> {
        unsafe {
            let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let mut shfi: SHFILEINFOW = std::mem::zeroed();
            let got = SHGetFileInfoW(
                wide.as_ptr(),
                0,
                &mut shfi,
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            );
            if got == 0 || shfi.hIcon.is_null() {
                return None;
            }

            let screen = GetDC(std::ptr::null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = SIZE;
            bmi.bmiHeader.biHeight = -SIZE; // negative = top-down rows
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(
                dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if hbmp.is_null() || bits.is_null() {
                DestroyIcon(shfi.hIcon);
                DeleteDC(dc);
                ReleaseDC(std::ptr::null_mut(), screen);
                return None;
            }
            let old = SelectObject(dc, hbmp);
            DrawIconEx(dc, 0, 0, shfi.hIcon, SIZE, SIZE, 0, std::ptr::null_mut(), DI_NORMAL);
            SelectObject(dc, old);

            let n = (SIZE * SIZE * 4) as usize;
            let px = std::slice::from_raw_parts_mut(bits as *mut u8, n);
            // Windows premultiplies against black when alpha == 0 for solid
            // pixels; treat any nonzero alpha as authoritative, BGRA→RGBA.
            for c in px.chunks_exact_mut(4) {
                c.swap(0, 2);
                // fully transparent pixels read as garbage in some icon sets
                if c[3] == 0 {
                    c[0] = 0;
                    c[1] = 0;
                    c[2] = 0;
                }
            }
            let png = png_rgba(SIZE as u32, SIZE as u32, px);

            DestroyIcon(shfi.hIcon);
            DeleteObject(hbmp);
            DeleteDC(dc);
            ReleaseDC(std::ptr::null_mut(), screen);
            Some(format!("data:image/png;base64,{}", base64(&png)))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn extract(_path: &str) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_shape() {
        // 2x2 opaque pixels → decodable PNG structure with correct chunks.
        let px = [255u8, 0, 0, 255].repeat(4);
        let png = png_rgba(2, 2, &px);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let s = String::from_utf8_lossy(&png);
        assert!(s.contains("IHDR") && s.contains("IDAT") && s.contains("IEND"));
    }

    #[test]
    fn base64_rfc() {
        assert_eq!(base64(b"hello"), "aGVsbG8=");
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
    }

    #[cfg(windows)]
    #[test]
    fn real_icon() {
        // notepad.exe always exists on Windows — full FFI chain smoke test.
        let url = icon_b64(r"C:\Windows\System32\notepad.exe")
            .expect("icon extraction failed");
        assert!(url.starts_with("data:image/png;base64,"), "bad url: {url}");
        let b64 = &url[22..];
        assert!(b64.len() > 200, "suspiciously small png");
    }
}
