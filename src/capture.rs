//! Lossless pure-Rust PNG encoder, screen color-picker loupe, region screenshot capture,
//! and offline Windows OCR (`Windows.Media.Ocr`).

use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    CreatePen, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FillRect, GetDC, GetStockObject, HGDIOBJ, HOLLOW_BRUSH, InvalidateRect, PAINTSTRUCT, PS_SOLID,
    ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, StretchBlt, TRANSPARENT,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_CROSS, LoadCursorW, MSG, PostMessageW,
    PostQuitMessage, RegisterClassW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_SHOW, SetCursorPos, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_NCDESTROY, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, w};

const CF_DIB: u32 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureMode {
    ColorPicker,
    Screenshot,
    Ocr,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ColorPickResult {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub hex: String,
    pub rgb_css: String,
    pub hsl_css: String,
    pub contrast_white: String,
    pub contrast_black: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CaptureOutcome {
    ColorPicked(ColorPickResult),
    ScreenshotSaved {
        path: PathBuf,
        width: u32,
        height: u32,
    },
    OcrExtracted {
        text: String,
    },
    Failed(String),
    Cancelled,
}

static LATEST_OUTCOME: OnceLock<Mutex<Option<CaptureOutcome>>> = OnceLock::new();
static SESSION_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn take_latest_outcome() -> Option<CaptureOutcome> {
    LATEST_OUTCOME
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .take()
}

fn publish_outcome(outcome: CaptureOutcome, notify_hwnd: isize, notify_msg: u32) {
    *LATEST_OUTCOME
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(outcome);
    if notify_hwnd != 0 && notify_msg != 0 {
        unsafe {
            let _ = PostMessageW(
                HWND(notify_hwnd as *mut _),
                notify_msg,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

/// Starts a fullscreen frozen-desktop capture overlay for Color Picker, Region Screenshot, or OCR.
pub fn start_capture_session(mode: CaptureMode, notify_hwnd: isize, notify_msg: u32) -> bool {
    if SESSION_ACTIVE
        .compare_exchange(
            false,
            true,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        )
        .is_err()
    {
        return false;
    }
    thread::Builder::new()
        .name("superior-capture".to_owned())
        .spawn(move || {
            let outcome = run_capture_overlay(mode);
            SESSION_ACTIVE.store(false, std::sync::atomic::Ordering::SeqCst);
            publish_outcome(outcome, notify_hwnd, notify_msg);
        })
        .is_ok()
}

/// Formats an RGB triplet into `#RRGGBB`, `rgb(...)`, `hsl(...)`, and black/white WCAG contrast ratios.
pub fn analyze_color(r: u8, g: u8, b: u8) -> ColorPickResult {
    let hex = format!("#{r:02X}{g:02X}{b:02X}");
    let rgb_css = format!("rgb({r}, {g}, {b})");
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max_c = rf.max(gf).max(bf);
    let min_c = rf.min(gf).min(bf);
    let l = (max_c + min_c) * 0.5;
    let d = max_c - min_c;
    let (h, s) = if d < 1e-5 {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 {
            d / (2.0 - max_c - min_c)
        } else {
            d / (max_c + min_c)
        };
        let mut h = if (max_c - rf).abs() < 1e-5 {
            (gf - bf) / d + if gf < bf { 6.0 } else { 0.0 }
        } else if (max_c - gf).abs() < 1e-5 {
            (bf - rf) / d + 2.0
        } else {
            (rf - gf) / d + 4.0
        };
        h /= 6.0;
        (h * 360.0, s * 100.0)
    };
    let hsl_css = format!(
        "hsl({:.0}, {:.0}%, {:.0}%)",
        h.round(),
        s.round(),
        (l * 100.0).round()
    );

    let lin = |u: f32| {
        if u <= 0.03928 {
            u / 12.92
        } else {
            ((u + 0.055) / 1.055).powf(2.4)
        }
    };
    let lum = 0.2126 * lin(rf) + 0.7152 * lin(gf) + 0.0722 * lin(bf);
    let cw = (1.05) / (lum + 0.05);
    let cb = (lum + 0.05) / 0.05;
    ColorPickResult {
        r,
        g,
        b,
        hex,
        rgb_css,
        hsl_css,
        contrast_white: format!("W {cw:.1}:1"),
        contrast_black: format!("B {cb:.1}:1"),
    }
}

/// IEEE 802.3 CRC-32 used by PNG chunks.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

fn append_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let sum = crc32(&out[start..]);
    out.extend_from_slice(&sum.to_be_bytes());
}

/// Encodes top-down 32-bit BGRA pixels into a valid lossless PNG file using stored DEFLATE blocks.
pub fn encode_png_bgra(width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgra.len() < w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }

    let raw_row_len = w * 4 + 1;
    let mut raw = Vec::with_capacity(raw_row_len * h);
    for y in 0..h {
        raw.push(0); // Filter type 0 (None)
        let row = &bgra[y * w * 4..(y + 1) * w * 4];
        for px in row.as_chunks::<4>().0 {
            raw.push(px[2]); // R
            raw.push(px[1]); // G
            raw.push(px[0]); // B
            raw.push(255); // opaque desktop capture alpha
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78); // CMF: DEFLATE 32K window
    zlib.push(0x01); // FLG: no dict, check bits valid (0x7801 % 31 == 0)
    const BLOCK_MAX: usize = 65_535;
    let mut offset = 0usize;
    while offset < raw.len() {
        let end = (offset + BLOCK_MAX).min(raw.len());
        let is_final = end == raw.len();
        let len = (end - offset) as u16;
        zlib.push(u8::from(is_final));
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[offset..end]);
        offset = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    append_png_chunk(&mut png, b"IHDR", &ihdr);
    append_png_chunk(&mut png, b"IDAT", &zlib);
    append_png_chunk(&mut png, b"IEND", &[]);
    Some(png)
}

/// Preprocesses a captured 32bpp BGRA region for higher offline Windows OCR accuracy:
/// contrast-stretches grayscale luminance, auto-inverts dark-mode text to dark-on-light,
/// upscales small captures 2x-3x via bilinear filtering, and adds a clean white border margin.
pub fn preprocess_ocr_bgra(
    width: u32,
    height: u32,
    bgra: &[u8],
    auto_invert: bool,
) -> Option<(u32, u32, Vec<u8>)> {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || bgra.len() < w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }

    let mut luma = vec![0u8; w * h];
    let mut hist = [0u32; 256];
    for (idx, px) in bgra[..w * h * 4].as_chunks::<4>().0.iter().enumerate() {
        let b = px[0] as u32;
        let g = px[1] as u32;
        let r = px[2] as u32;
        let y = ((r * 299 + g * 587 + b * 114) / 1000).min(255) as u8;
        luma[idx] = y;
        hist[y as usize] += 1;
    }

    let total = (w * h) as u32;
    let percentile = |pct: u32| -> u8 {
        let target = (total.saturating_mul(pct)) / 100;
        let mut acc = 0u32;
        for (val, &cnt) in hist.iter().enumerate() {
            acc += cnt;
            if acc >= target {
                return val as u8;
            }
        }
        255
    };
    let p_low = percentile(4);
    let p_mid = percentile(50);
    let p_high = percentile(96);
    let invert = auto_invert && p_mid < 115;

    let mut norm = vec![255u8; w * h];
    let span = p_high.saturating_sub(p_low);
    for (i, &v) in luma.iter().enumerate() {
        let stretched = if span >= 16 {
            let clamped = v.clamp(p_low, p_high) - p_low;
            ((clamped as u32 * 255) / span as u32).min(255) as u8
        } else {
            v
        };
        norm[i] = if invert { 255 - stretched } else { stretched };
    }

    let scale: usize = if w < 420 || h < 140 {
        3
    } else if w < 1100 && h < 500 {
        2
    } else {
        1
    };
    let scaled_w = (w * scale).min(3840);
    let scaled_h = (h * scale).min(2160);
    let pad = 16usize;
    let out_w = scaled_w + pad * 2;
    let out_h = scaled_h + pad * 2;
    let mut out = vec![255u8; out_w * out_h * 4];

    for oy in 0..scaled_h {
        let sy_f = ((oy as f32 + 0.5) / scale as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let y0 = sy_f.floor() as usize;
        let y1 = (y0 + 1).min(h - 1);
        let wy = sy_f - y0 as f32;
        for ox in 0..scaled_w {
            let sx_f = ((ox as f32 + 0.5) / scale as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let x0 = sx_f.floor() as usize;
            let x1 = (x0 + 1).min(w - 1);
            let wx = sx_f - x0 as f32;

            let p00 = norm[y0 * w + x0] as f32;
            let p10 = norm[y0 * w + x1] as f32;
            let p01 = norm[y1 * w + x0] as f32;
            let p11 = norm[y1 * w + x1] as f32;
            let top = p00 + (p10 - p00) * wx;
            let bot = p01 + (p11 - p01) * wx;
            let g = (top + (bot - top) * wy).round().clamp(0.0, 255.0) as u8;

            let dst = ((oy + pad) * out_w + (ox + pad)) * 4;
            out[dst] = g;
            out[dst + 1] = g;
            out[dst + 2] = g;
            out[dst + 3] = 255;
        }
    }

    Some((out_w as u32, out_h as u32, out))
}

fn run_win_ocr_raw(
    engine: &OcrEngine,
    width: u32,
    height: u32,
    bgra: &[u8],
) -> windows::core::Result<String> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bgra)?;
    let buf = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buf,
        BitmapPixelFormat::Bgra8,
        width as i32,
        height as i32,
    )?;
    let ocr_result = engine.RecognizeAsync(&bitmap)?.get()?;
    if let Ok(lines) = ocr_result.Lines() {
        let mut out_lines = Vec::new();
        let count = lines.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(line) = lines.GetAt(i)
                && let Ok(txt) = line.Text()
            {
                let trimmed = txt.to_string_lossy().trim().to_owned();
                if !trimmed.is_empty() {
                    out_lines.push(trimmed);
                }
            }
        }
        if !out_lines.is_empty() {
            return Ok(out_lines.join("\n"));
        }
    }
    Ok(ocr_result.Text()?.to_string_lossy().trim().to_owned())
}

/// Runs Windows' built-in offline OCR engine on a top-down 32bpp BGRA image buffer
/// with adaptive dark-mode inversion, contrast normalization, and upscaling.
pub fn recognize_ocr_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<String, String> {
    if width == 0 || height == 0 || bgra.len() < (width as usize * height as usize * 4) {
        return Err("Empty capture region".to_owned());
    }
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let res = (|| -> windows::core::Result<String> {
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
        let primary = if let Some((pw, ph, pbgra)) = preprocess_ocr_bgra(width, height, bgra, true)
        {
            run_win_ocr_raw(&engine, pw, ph, &pbgra)?
        } else {
            run_win_ocr_raw(&engine, width, height, bgra)?
        };
        if !primary.trim().is_empty() {
            return Ok(primary);
        }
        if let Some((pw, ph, pbgra)) = preprocess_ocr_bgra(width, height, bgra, false) {
            let secondary = run_win_ocr_raw(&engine, pw, ph, &pbgra)?;
            if !secondary.trim().is_empty() {
                return Ok(secondary);
            }
        }
        run_win_ocr_raw(&engine, width, height, bgra)
    })();
    if com_ok {
        unsafe { CoUninitialize() };
    }
    res.map_err(|err| format!("OCR unavailable ({err})"))
}

fn copy_bgra_to_clipboard(width: u32, height: u32, bgra: &[u8]) -> bool {
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: -(height as i32), // top-down DIB
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        ..Default::default()
    };
    let header_bytes = unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            size_of::<BITMAPINFOHEADER>(),
        )
    };
    let total = header_bytes.len() + bgra.len();
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, total) else {
            return false;
        };
        let ptr = GlobalLock(mem).cast::<u8>();
        if ptr.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(header_bytes.as_ptr(), ptr, header_bytes.len());
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), ptr.add(header_bytes.len()), bgra.len());
        let _ = GlobalUnlock(mem);

        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && SetClipboardData(CF_DIB, HANDLE(mem.0)).is_ok();
        let _ = CloseClipboard();
        ok
    }
}

struct DesktopSnapshot {
    origin_x: i32,
    origin_y: i32,
    width: i32,
    height: i32,
    bgra: Vec<u8>,
    hbitmap: windows::Win32::Graphics::Gdi::HBITMAP,
    mem_dc: windows::Win32::Graphics::Gdi::HDC,
}

impl Drop for DesktopSnapshot {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.mem_dc);
            let _ = DeleteObject(HGDIOBJ(self.hbitmap.0));
        }
    }
}

fn capture_virtual_screen() -> Option<DesktopSnapshot> {
    unsafe {
        let origin_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let origin_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if width <= 0 || height <= 0 {
            return None;
        }
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(hbitmap) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            ReleaseDC(None, screen_dc);
            return None;
        };
        let old = SelectObject(mem_dc, hbitmap);
        let _ = BitBlt(
            mem_dc, 0, 0, width, height, screen_dc, origin_x, origin_y, SRCCOPY,
        );
        let len = (width as usize) * (height as usize) * 4;
        let bgra = if bits.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(bits.cast::<u8>(), len).to_vec()
        };
        let _ = SelectObject(mem_dc, old);
        ReleaseDC(None, screen_dc);
        if bgra.is_empty() {
            let _ = DeleteDC(mem_dc);
            let _ = DeleteObject(hbitmap);
            return None;
        }
        let _ = old;
        Some(DesktopSnapshot {
            origin_x,
            origin_y,
            width,
            height,
            bgra,
            hbitmap,
            mem_dc,
        })
    }
}

struct CaptureOverlayState {
    mode: CaptureMode,
    desktop: DesktopSnapshot,
    cursor_x: i32,
    cursor_y: i32,
    dragging: bool,
    drag_start: POINT,
    drag_end: POINT,
    outcome: Option<CaptureOutcome>,
}

fn run_capture_overlay(mode: CaptureMode) -> CaptureOutcome {
    let Some(desktop) = capture_virtual_screen() else {
        return CaptureOutcome::Failed("Screen capture unavailable".to_owned());
    };
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    let state = Rc::new(Mutex::new(CaptureOverlayState {
        mode,
        cursor_x: (pt.x - desktop.origin_x).clamp(0, desktop.width - 1),
        cursor_y: (pt.y - desktop.origin_y).clamp(0, desktop.height - 1),
        dragging: false,
        drag_start: POINT::default(),
        drag_end: POINT::default(),
        desktop,
        outcome: None,
    }));

    unsafe {
        let class_name = w!("SuperiorIslandCaptureOverlay");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(capture_wnd_proc),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let raw_ptr = Rc::into_raw(Rc::clone(&state));
        let (ox, oy, w, h) = {
            let guard = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (
                guard.desktop.origin_x,
                guard.desktop.origin_y,
                guard.desktop.width,
                guard.desktop.height,
            )
        };
        let hwnd = match CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name,
            w!("SuperiorIsland Capture"),
            WS_POPUP,
            ox,
            oy,
            w,
            h,
            None,
            None,
            None,
            Some(raw_ptr.cast()),
        ) {
            Ok(hwnd) => hwnd,
            Err(_) => {
                drop(Rc::from_raw(raw_ptr));
                return CaptureOutcome::Failed("Could not open capture overlay".to_owned());
            }
        };
        SetWindowLongPtrW(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            raw_ptr as isize,
        );
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    state
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .outcome
        .take()
        .unwrap_or(CaptureOutcome::Cancelled)
}

unsafe extern "system" fn capture_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        capture_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| unsafe {
        windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
    })
}

unsafe fn capture_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCDESTROY {
        let ptr = unsafe {
            GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA)
        } as *const Mutex<CaptureOverlayState>;
        if !ptr.is_null() {
            unsafe {
                SetWindowLongPtrW(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    0,
                );
                drop(Rc::from_raw(ptr));
            }
        }
        return LRESULT(0);
    }

    let ptr =
        unsafe { GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) }
            as *const Mutex<CaptureOverlayState>;
    if ptr.is_null() {
        return unsafe {
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        };
    }
    let state = unsafe { &*ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .outcome = Some(CaptureOutcome::Cancelled);
                unsafe {
                    let _ = DestroyWindow(hwnd);
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            let mut dx = 0i32;
            let mut dy = 0i32;
            if vk == VK_LEFT.0 {
                dx = -1;
            }
            if vk == VK_RIGHT.0 {
                dx = 1;
            }
            if vk == VK_UP.0 {
                dy = -1;
            }
            if vk == VK_DOWN.0 {
                dy = 1;
            }
            if dx != 0 || dy != 0 {
                let mut guard = state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.cursor_x = (guard.cursor_x + dx).clamp(0, guard.desktop.width - 1);
                guard.cursor_y = (guard.cursor_y + dy).clamp(0, guard.desktop.height - 1);
                let sx = guard.desktop.origin_x + guard.cursor_x;
                let sy = guard.desktop.origin_y + guard.cursor_y;
                drop(guard);
                unsafe {
                    let _ = SetCursorPos(sx, sy);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                return LRESULT(0);
            }
            if vk == VK_RETURN.0 {
                finish_capture(hwnd, state);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let mut guard = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.cursor_x = x.clamp(0, guard.desktop.width - 1);
            guard.cursor_y = y.clamp(0, guard.desktop.height - 1);
            if guard.dragging {
                guard.drag_end = POINT {
                    x: guard.cursor_x,
                    y: guard.cursor_y,
                };
            }
            drop(guard);
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 as i16) as i32;
            let y = ((lparam.0 >> 16) as i16) as i32;
            let mode = {
                let mut guard = state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.cursor_x = x.clamp(0, guard.desktop.width - 1);
                guard.cursor_y = y.clamp(0, guard.desktop.height - 1);
                if guard.mode != CaptureMode::ColorPicker {
                    guard.dragging = true;
                    guard.drag_start = POINT {
                        x: guard.cursor_x,
                        y: guard.cursor_y,
                    };
                    guard.drag_end = guard.drag_start;
                }
                guard.mode
            };
            if mode == CaptureMode::ColorPicker {
                finish_capture(hwnd, state);
            } else {
                unsafe { SetCapture(hwnd) };
                unsafe {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let was_dragging = state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .dragging;
            if was_dragging {
                unsafe {
                    let _ = ReleaseCapture();
                }
                finish_capture(hwnd, state);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .outcome = Some(CaptureOutcome::Cancelled);
            unsafe {
                let _ = ReleaseCapture();
                let _ = DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_capture_overlay(hwnd, state);
            LRESULT(0)
        }
        _ => unsafe {
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        },
    }
}

fn finish_capture(hwnd: HWND, state: &Mutex<CaptureOverlayState>) {
    let outcome = {
        let mut guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.dragging = false;
        match guard.mode {
            CaptureMode::ColorPicker => {
                let x = guard.cursor_x as usize;
                let y = guard.cursor_y as usize;
                let w = guard.desktop.width as usize;
                let idx = (y * w + x) * 4;
                let b = guard.desktop.bgra.get(idx).copied().unwrap_or(0);
                let g = guard.desktop.bgra.get(idx + 1).copied().unwrap_or(0);
                let r = guard.desktop.bgra.get(idx + 2).copied().unwrap_or(0);
                CaptureOutcome::ColorPicked(analyze_color(r, g, b))
            }
            CaptureMode::Screenshot | CaptureMode::Ocr => {
                let x0 = guard.drag_start.x.min(guard.drag_end.x).max(0);
                let y0 = guard.drag_start.y.min(guard.drag_end.y).max(0);
                let x1 = guard
                    .drag_start
                    .x
                    .max(guard.drag_end.x)
                    .min(guard.desktop.width);
                let y1 = guard
                    .drag_start
                    .y
                    .max(guard.drag_end.y)
                    .min(guard.desktop.height);
                let cw = (x1 - x0) as u32;
                let ch = (y1 - y0) as u32;
                if cw < 4 || ch < 4 {
                    CaptureOutcome::Cancelled
                } else {
                    let full_w = guard.desktop.width as usize;
                    let mut crop = Vec::with_capacity(cw as usize * ch as usize * 4);
                    for row in y0..y1 {
                        let start = (row as usize * full_w + x0 as usize) * 4;
                        let end = start + (cw as usize * 4);
                        crop.extend_from_slice(&guard.desktop.bgra[start..end]);
                    }
                    if guard.mode == CaptureMode::Screenshot {
                        let _ = copy_bgra_to_clipboard(cw, ch, &crop);
                        save_region_png(cw, ch, &crop)
                    } else {
                        match recognize_ocr_bgra(cw, ch, &crop) {
                            Ok(text) if !text.trim().is_empty() => {
                                CaptureOutcome::OcrExtracted { text }
                            }
                            Ok(_) => {
                                CaptureOutcome::Failed("No text detected in region".to_owned())
                            }
                            Err(err) => CaptureOutcome::Failed(err),
                        }
                    }
                }
            }
        }
    };
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .outcome = Some(outcome);
    unsafe {
        let _ = DestroyWindow(hwnd);
        PostQuitMessage(0);
    }
}

fn save_region_png(width: u32, height: u32, bgra: &[u8]) -> CaptureOutcome {
    let Some(png) = encode_png_bgra(width, height, bgra) else {
        return CaptureOutcome::Failed("PNG encode failed".to_owned());
    };
    let dir = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Pictures")
        .join("SuperiorIsland");
    if std::fs::create_dir_all(&dir).is_err() {
        return CaptureOutcome::Failed("Could not create Pictures\\SuperiorIsland".to_owned());
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("Shot-{ts}.png"));
    match std::fs::write(&path, png) {
        Ok(()) => CaptureOutcome::ScreenshotSaved {
            path,
            width,
            height,
        },
        Err(err) => CaptureOutcome::Failed(format!("Could not save screenshot: {err}")),
    }
}

fn paint_capture_overlay(hwnd: HWND, state: &Mutex<CaptureOverlayState>) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let guard = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let w = guard.desktop.width;
        let h = guard.desktop.height;

        let old_bmp = SelectObject(guard.desktop.mem_dc, guard.desktop.hbitmap);
        let _ = BitBlt(hdc, 0, 0, w, h, guard.desktop.mem_dc, 0, 0, SRCCOPY);

        if guard.mode == CaptureMode::ColorPicker {
            let loupe_size = 121i32;
            let sample_span = 11i32;
            let lx = if guard.cursor_x + 20 + loupe_size < w {
                guard.cursor_x + 20
            } else {
                guard.cursor_x - 20 - loupe_size
            };
            let ly = if guard.cursor_y + 20 + loupe_size + 26 < h {
                guard.cursor_y + 20
            } else {
                guard.cursor_y - 20 - loupe_size - 26
            };

            let src_x = (guard.cursor_x - sample_span / 2).clamp(0, (w - sample_span).max(0));
            let src_y = (guard.cursor_y - sample_span / 2).clamp(0, (h - sample_span).max(0));
            let _ = StretchBlt(
                hdc,
                lx,
                ly,
                loupe_size,
                loupe_size,
                guard.desktop.mem_dc,
                src_x,
                src_y,
                sample_span.min(w),
                sample_span.min(h),
                SRCCOPY,
            );

            // Center crosshair and border around loupe
            let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00F0_C94C));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
            let _ = windows::Win32::Graphics::Gdi::Rectangle(
                hdc,
                lx - 1,
                ly - 1,
                lx + loupe_size + 1,
                ly + loupe_size + 1,
            );
            let cx = lx + loupe_size / 2;
            let cy = ly + loupe_size / 2;
            let _ = windows::Win32::Graphics::Gdi::Rectangle(hdc, cx - 5, cy - 5, cx + 6, cy + 6);
            let _ = SelectObject(hdc, old_brush);
            let _ = SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen);

            let idx = (guard.cursor_y as usize * w as usize + guard.cursor_x as usize) * 4;
            let b = guard.desktop.bgra.get(idx).copied().unwrap_or(0);
            let g = guard.desktop.bgra.get(idx + 1).copied().unwrap_or(0);
            let r = guard.desktop.bgra.get(idx + 2).copied().unwrap_or(0);
            let label = format!(" #{r:02X}{g:02X}{b:02X} ");
            let badge_bg = CreateSolidBrush(COLORREF(0x0012_100E));
            let mut badge_rc = RECT {
                left: lx,
                top: ly + loupe_size + 3,
                right: lx + loupe_size,
                bottom: ly + loupe_size + 25,
            };
            FillRect(hdc, &badge_rc, badge_bg);
            let _ = DeleteObject(badge_bg);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00FF_FFFF));
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            DrawTextW(hdc, &mut wide, &mut badge_rc, Default::default());
        } else {
            let x0 = guard.drag_start.x.min(guard.drag_end.x);
            let y0 = guard.drag_start.y.min(guard.drag_end.y);
            let x1 = guard.drag_start.x.max(guard.drag_end.x);
            let y1 = guard.drag_start.y.max(guard.drag_end.y);
            if guard.dragging && x1 > x0 && y1 > y0 {
                let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00F0_C94C));
                let old_pen = SelectObject(hdc, pen);
                let old_brush = SelectObject(hdc, GetStockObject(HOLLOW_BRUSH));
                let _ = windows::Win32::Graphics::Gdi::Rectangle(hdc, x0, y0, x1, y1);
                let _ = SelectObject(hdc, old_brush);
                let _ = SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen);
            }
            let banner = if guard.mode == CaptureMode::Screenshot {
                "Drag region to screenshot (Esc/Right-click cancel)"
            } else {
                "Drag region for offline OCR (Esc/Right-click cancel)"
            };
            let bg = CreateSolidBrush(COLORREF(0x0012_100E));
            let mut rc = RECT {
                left: 16,
                top: 16,
                right: 430,
                bottom: 42,
            };
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00FF_FFFF));
            let mut wide: Vec<u16> = banner.encode_utf16().collect();
            DrawTextW(hdc, &mut wide, &mut rc, Default::default());
        }

        let _ = SelectObject(guard.desktop.mem_dc, old_bmp);
        let _ = EndPaint(hwnd, &ps);
    }
}

// Keep unused PCWSTR suppression unnecessary by using it cleanly if needed
fn _unused_pcwstr_marker(_: PCWSTR) {}

#[cfg(test)]
mod tests {
    use super::{analyze_color, crc32, encode_png_bgra, preprocess_ocr_bgra};

    #[test]
    fn png_encoder_produces_valid_signature_chunks_and_crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);

        let bgra = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let png = encode_png_bgra(2, 2, &bgra).unwrap();
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
        assert_eq!(&png[12..16], b"IHDR");
        assert!(png.windows(4).any(|w| w == b"IDAT"));
        assert!(png.ends_with(b"IEND\xAE\x42\x60\x82"));
    }

    #[test]
    fn color_analysis_computes_hex_rgb_hsl_and_wcag_contrast() {
        let picked = analyze_color(76, 201, 240);
        assert_eq!(picked.hex, "#4CC9F0");
        assert_eq!(picked.rgb_css, "rgb(76, 201, 240)");
        assert!(picked.hsl_css.starts_with("hsl("));
        assert!(picked.contrast_black.starts_with("B "));
        assert!(picked.contrast_white.starts_with("W "));
    }

    #[test]
    fn ocr_preprocessing_upsacles_small_dark_mode_crops_with_white_margin() {
        // Dark background (#101014) with bright white pixel center
        let mut bgra = [20u8, 16, 16, 255].repeat(20 * 10);
        for px in bgra[40 * 4..44 * 4].as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[240, 240, 240, 255]);
        }
        let (pw, ph, out) = preprocess_ocr_bgra(20, 10, &bgra, true).unwrap();
        // 3x scale + 16px border on both sides -> (20*3 + 32) x (10*3 + 32)
        assert_eq!((pw, ph), (92, 62));
        assert_eq!(out.len(), (pw * ph * 4) as usize);
        // White padding border pixel (0, 0)
        assert_eq!(&out[0..4], &[255, 255, 255, 255]);
    }
}
