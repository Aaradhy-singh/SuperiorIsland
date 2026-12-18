use crate::modules::{notify_window, spawn_isolated_worker};
use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES, SearchPathW,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO};
use windows::core::{HSTRING, PCWSTR, PWSTR};

const ICON_DECODE_SIZE: i32 = 32;
const MAX_ICON_CACHE: usize = 512;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedIcon {
    pub width: u32,
    pub height: u32,
    pub bgra: Arc<[u8]>,
}

#[derive(Clone)]
enum CacheEntry {
    Pending { touched: u64 },
    Ready { icon: CachedIcon, touched: u64 },
    Missing { touched: u64 },
}

impl CacheEntry {
    fn touched(&self) -> u64 {
        match self {
            Self::Pending { touched } | Self::Ready { touched, .. } | Self::Missing { touched } => {
                *touched
            }
        }
    }
}

#[derive(Default)]
struct IconCacheState {
    entries: HashMap<String, CacheEntry>,
    queue: VecDeque<String>,
    clock: u64,
}

impl IconCacheState {
    fn next_tick(&mut self) -> u64 {
        self.clock = self.clock.saturating_add(1);
        self.clock
    }

    fn evict_if_full(&mut self) {
        while self.entries.len() >= MAX_ICON_CACHE {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.touched())
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }
}

#[derive(Clone)]
pub struct IconCache {
    shared: Arc<(Mutex<IconCacheState>, Condvar)>,
    notify_hwnd: isize,
    notify_message: u32,
}

impl IconCache {
    /// Starts a single-threaded COM STA worker that extracts Windows Shell icons
    /// asynchronously and notifies `notify_hwnd` whenever new icons become ready.
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let shared = Arc::new((Mutex::new(IconCacheState::default()), Condvar::new()));
        let cache = Self {
            shared: Arc::clone(&shared),
            notify_hwnd,
            notify_message,
        };
        let worker_shared = Arc::clone(&shared);
        let worker = spawn_isolated_worker(
            "icons",
            "superior-icons",
            notify_hwnd,
            notify_message,
            move || run_icon_worker(&worker_shared, notify_hwnd, notify_message),
        );
        (cache, worker)
    }

    /// Returns a cached top-down premultiplied BGRA icon, or queues background extraction.
    pub fn lookup_or_request(&self, target: &str) -> Option<CachedIcon> {
        let key = target.trim();
        if key.is_empty() {
            return None;
        }
        let (mutex, condvar) = &*self.shared;
        let mut guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
        let tick = guard.next_tick();
        if let Some(entry) = guard.entries.get_mut(key) {
            return match entry {
                CacheEntry::Ready { icon, touched } => {
                    *touched = tick;
                    Some(icon.clone())
                }
                CacheEntry::Pending { touched } | CacheEntry::Missing { touched } => {
                    *touched = tick;
                    None
                }
            };
        }
        guard.evict_if_full();
        guard
            .entries
            .insert(key.to_owned(), CacheEntry::Pending { touched: tick });
        guard.queue.push_back(key.to_owned());
        condvar.notify_one();
        None
    }

    /// Creates a cache without spawning a background worker (for offline/screenshot previews).
    pub fn new_offline() -> Self {
        Self {
            shared: Arc::new((Mutex::new(IconCacheState::default()), Condvar::new())),
            notify_hwnd: 0,
            notify_message: 0,
        }
    }

    /// Synchronously resolves and caches a target icon (intended for offline screenshot previews).
    pub fn resolve_sync(&self, target: &str) -> Option<CachedIcon> {
        let key = target.trim();
        if key.is_empty() {
            return None;
        }
        {
            let (mutex, _) = &*self.shared;
            let mut guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
            let tick = guard.next_tick();
            if let Some(CacheEntry::Ready { icon, touched }) = guard.entries.get_mut(key) {
                *touched = tick;
                return Some(icon.clone());
            }
        }

        let _com = ComStaGuard::enter();
        let extracted = extract_shell_icon(key);
        let (mutex, _) = &*self.shared;
        let mut guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
        let tick = guard.next_tick();
        guard.evict_if_full();
        match &extracted {
            Some(icon) => {
                guard.entries.insert(
                    key.to_owned(),
                    CacheEntry::Ready {
                        icon: icon.clone(),
                        touched: tick,
                    },
                );
            }
            None => {
                guard
                    .entries
                    .insert(key.to_owned(), CacheEntry::Missing { touched: tick });
            }
        }
        notify_window(self.notify_hwnd, self.notify_message);
        extracted
    }
}

struct ComStaGuard(bool);

impl ComStaGuard {
    fn enter() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self(hr.is_ok())
    }
}

impl Drop for ComStaGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

fn run_icon_worker(
    shared: &Arc<(Mutex<IconCacheState>, Condvar)>,
    notify_hwnd: isize,
    notify_message: u32,
) {
    let _com = ComStaGuard::enter();

    loop {
        let next_key = {
            let (mutex, condvar) = &**shared;
            let mut guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
            while guard.queue.is_empty() {
                guard = condvar.wait(guard).unwrap_or_else(|p| p.into_inner());
            }
            guard.queue.pop_front()
        };

        let Some(key) = next_key else {
            continue;
        };

        let extracted = extract_shell_icon(&key);
        let (mutex, _) = &**shared;
        let mut guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
        let tick = guard.next_tick();
        let changed = match &extracted {
            Some(icon) => {
                guard.entries.insert(
                    key,
                    CacheEntry::Ready {
                        icon: icon.clone(),
                        touched: tick,
                    },
                );
                true
            }
            None => {
                guard
                    .entries
                    .insert(key, CacheEntry::Missing { touched: tick });
                false
            }
        };
        drop(guard);

        if changed {
            notify_window(notify_hwnd, notify_message);
        }
    }
}

fn resolve_icon_target(target: &str) -> Option<String> {
    let cleaned = target.trim().trim_matches('"').trim();
    if cleaned.is_empty() {
        return None;
    }
    if cleaned.to_ascii_lowercase().starts_with("ms-settings:") {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_owned());
        let candidate = PathBuf::from(root)
            .join("ImmersiveControlPanel")
            .join("SystemSettings.exe");
        if candidate.exists() {
            return Some(candidate.to_string_lossy().into_owned());
        }
        return Some("SystemSettings.exe".to_owned());
    }

    if !cleaned.contains('\\')
        && !cleaned.contains('/')
        && !cleaned.to_ascii_lowercase().starts_with("shell:")
        && let Some(found) = search_path_executable(cleaned)
    {
        return Some(found);
    }

    Some(cleaned.to_owned())
}

fn search_path_executable(name: &str) -> Option<String> {
    let wide: Vec<u16> = OsString::from(name).encode_wide().chain([0]).collect();
    let ext: Vec<u16> = OsString::from(".exe").encode_wide().chain([0]).collect();
    let mut buffer = vec![0u16; 512];
    let len = unsafe {
        SearchPathW(
            None,
            PCWSTR(wide.as_ptr()),
            PCWSTR(ext.as_ptr()),
            Some(&mut buffer),
            None::<*mut PWSTR>,
        )
    };
    if len == 0 || len as usize >= buffer.len() {
        return None;
    }
    let resolved = OsString::from_wide(&buffer[..len as usize])
        .to_string_lossy()
        .into_owned();
    if resolved.is_empty() {
        None
    } else {
        Some(resolved)
    }
}

fn extract_shell_icon(target: &str) -> Option<CachedIcon> {
    let resolved = resolve_icon_target(target)?;
    if let Some(icon) = extract_via_shell_item(&resolved) {
        return Some(icon);
    }
    extract_via_shgetfileinfo(&resolved)
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0.0));
            }
        }
    }
}

struct IconGuard(HICON);
impl Drop for IconGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

fn extract_via_shell_item(parsing_path: &str) -> Option<CachedIcon> {
    let wide = HSTRING::from(parsing_path);
    let factory: IShellItemImageFactory =
        unsafe { SHCreateItemFromParsingName(&wide, None) }.ok()?;
    let hbitmap = unsafe {
        factory.GetImage(
            SIZE {
                cx: ICON_DECODE_SIZE,
                cy: ICON_DECODE_SIZE,
            },
            SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK,
        )
    }
    .ok()?;
    let _bmp = BitmapGuard(hbitmap);
    let (w, h, mut bgra) = read_hbitmap_top_down_bgra(hbitmap)?;
    normalize_bgra_pixels(&mut bgra);
    Some(CachedIcon {
        width: w,
        height: h,
        bgra: Arc::from(bgra),
    })
}

fn extract_via_shgetfileinfo(path: &str) -> Option<CachedIcon> {
    let wide: Vec<u16> = OsString::from(path).encode_wide().chain([0]).collect();

    if let Some(icon) = query_shfileinfo_icon(
        &wide,
        FILE_FLAGS_AND_ATTRIBUTES(0),
        SHGFI_ICON | SHGFI_LARGEICON,
    ) {
        return Some(icon);
    }

    let is_dir = std::path::Path::new(path).is_dir();
    let attrs = if is_dir {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    query_shfileinfo_icon(
        &wide,
        attrs,
        SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
    )
}

fn query_shfileinfo_icon(
    wide: &[u16],
    attrs: FILE_FLAGS_AND_ATTRIBUTES,
    flags: windows::Win32::UI::Shell::SHGFI_FLAGS,
) -> Option<CachedIcon> {
    let mut shfi = SHFILEINFOW::default();
    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            attrs,
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            flags,
        )
    };
    if res == 0 || shfi.hIcon.is_invalid() {
        return None;
    }
    let _icon = IconGuard(shfi.hIcon);
    hicon_to_cached_icon(shfi.hIcon)
}

fn hicon_to_cached_icon(hicon: HICON) -> Option<CachedIcon> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(hicon, &mut info) }.ok()?;
    let _color = BitmapGuard(info.hbmColor);
    let _mask = BitmapGuard(info.hbmMask);

    if !info.hbmColor.is_invalid() {
        let (w, h, mut bgra) = read_hbitmap_top_down_bgra(info.hbmColor)?;
        let has_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
        if has_alpha {
            normalize_bgra_pixels(&mut bgra);
        } else if !info.hbmMask.is_invalid()
            && let Some((mw, mh, mask)) = read_hbitmap_top_down_bgra(info.hbmMask)
            && mw == w
            && mh == h
        {
            apply_and_mask(&mut bgra, &mask);
            normalize_bgra_pixels(&mut bgra);
        } else {
            return None;
        }
        return Some(CachedIcon {
            width: w,
            height: h,
            bgra: Arc::from(bgra),
        });
    }

    None
}

fn read_hbitmap_top_down_bgra(hbmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if hbmp.is_invalid() {
        return None;
    }
    let mut bm = BITMAP::default();
    let got = unsafe {
        GetObjectW(
            hbmp,
            size_of::<BITMAP>() as i32,
            Some((&mut bm as *mut BITMAP).cast()),
        )
    };
    if got == 0 || bm.bmWidth <= 0 || bm.bmHeight <= 0 || bm.bmWidth > 512 || bm.bmHeight > 512 {
        return None;
    }
    let dc = unsafe { CreateCompatibleDC(HDC::default()) };
    if dc.is_invalid() {
        return None;
    }
    let _dc = DcGuard(dc);

    let width = bm.bmWidth as u32;
    let height = bm.bmHeight as u32;
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: bm.bmWidth,
            biHeight: -bm.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    let len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    let mut bgra = vec![0u8; len];
    let lines = unsafe {
        GetDIBits(
            dc,
            hbmp,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    if lines == 0 {
        return None;
    }
    Some((width, height, bgra))
}

fn apply_and_mask(bgra: &mut [u8], mask_bgra: &[u8]) {
    for (px, mask) in bgra
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(mask_bgra.as_chunks::<4>().0.iter())
    {
        // In a GDI 1bpp AND mask converted to 32bpp, 0x00 = opaque pixel, 0xFF = transparent pixel.
        let transparent = mask[0] > 127 && mask[1] > 127 && mask[2] > 127;
        px[3] = if transparent { 0 } else { 255 };
    }
}

fn normalize_bgra_pixels(bgra: &mut [u8]) {
    let mut any_alpha = false;
    let mut straight_alpha = false;
    for px in bgra.as_chunks::<4>().0 {
        let a = px[3];
        if a != 0 {
            any_alpha = true;
        }
        if px[0] > a || px[1] > a || px[2] > a {
            straight_alpha = true;
        }
    }
    if !any_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                px[3] = 255;
            }
        }
        return;
    }
    if straight_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            let a = px[3] as u16;
            if a == 0 {
                px[0] = 0;
                px[1] = 0;
                px[2] = 0;
            } else if a < 255 {
                px[0] = ((px[0] as u16 * a + 127) / 255) as u8;
                px[1] = ((px[1] as u16 * a + 127) / 255) as u8;
                px[2] = ((px[2] as u16 * a + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_bgra_premultiplies_straight_alpha_pixels() {
        let mut pixels = vec![
            200, 100, 50, 128, // straight translucent pixel (200 > 128)
            100, 100, 100, 0, // transparent pixel with nonzero RGB noise
            10, 20, 30, 255, // opaque pixel unchanged
        ];
        normalize_bgra_pixels(&mut pixels);
        assert_eq!(pixels[0..4], [100, 50, 25, 128]);
        assert_eq!(pixels[4..8], [0, 0, 0, 0]);
        assert_eq!(pixels[8..12], [10, 20, 30, 255]);
    }

    #[test]
    fn normalize_bgra_preserves_already_premultiplied_pixels() {
        let mut pixels = vec![64, 32, 16, 128, 255, 255, 255, 255];
        let expected = pixels.clone();
        normalize_bgra_pixels(&mut pixels);
        assert_eq!(pixels, expected);
    }

    #[test]
    fn apply_and_mask_sets_alpha_from_mask_luminance() {
        let mut pixels = vec![10, 20, 30, 0, 40, 50, 60, 0];
        let mask = vec![0, 0, 0, 0, 255, 255, 255, 0];
        apply_and_mask(&mut pixels, &mask);
        assert_eq!(pixels[3], 255);
        assert_eq!(pixels[7], 0);
    }

    #[test]
    fn cache_evicts_oldest_entry_at_capacity() {
        let mut state = IconCacheState::default();
        for idx in 0..MAX_ICON_CACHE {
            let t = state.next_tick();
            state
                .entries
                .insert(format!("k{idx}"), CacheEntry::Missing { touched: t });
        }
        assert_eq!(state.entries.len(), MAX_ICON_CACHE);
        state.evict_if_full();
        assert_eq!(state.entries.len(), MAX_ICON_CACHE - 1);
        assert!(!state.entries.contains_key("k0"));
        assert!(state.entries.contains_key("k1"));
    }

    #[test]
    fn resolve_icon_target_handles_quotes_and_settings_uri() {
        assert_eq!(resolve_icon_target("  "), None);
        let settings = resolve_icon_target("\"ms-settings:display\"").expect("settings path");
        assert!(
            settings
                .to_ascii_lowercase()
                .ends_with("systemsettings.exe")
        );
    }

    #[test]
    fn extracts_system_settings_extension_and_launcher_icons() {
        let _com = ComStaGuard::enter();
        for target in [
            "C:\\Windows\\explorer.exe",
            "ms-settings:display",
            "report.docx",
            "document.pdf",
            "deck.pptx",
            "song.mp3",
            "clip.mp4",
        ] {
            let icon = extract_shell_icon(target)
                .unwrap_or_else(|| panic!("expected shell icon for {target}"));
            assert!(icon.width >= 16 && icon.height >= 16);
            assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
            assert!(
                icon.bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "icon for {target} had all-zero alpha"
            );
        }

        let apps = crate::launcher::build_launch_index();
        let desktop_ok = apps
            .iter()
            .take(15)
            .filter(|app| extract_shell_icon(&app.target).is_some())
            .count();
        let uwp_apps: Vec<_> = apps
            .iter()
            .filter(|a| a.target.starts_with("shell:AppsFolder\\"))
            .take(15)
            .collect();
        let uwp_ok = uwp_apps
            .iter()
            .filter(|app| extract_shell_icon(&app.target).is_some())
            .count();
        assert!(desktop_ok > 0, "expected desktop/launcher icons");
        if !uwp_apps.is_empty() {
            assert!(uwp_ok > 0, "expected at least one UWP AppsFolder icon");
        }
    }
}
