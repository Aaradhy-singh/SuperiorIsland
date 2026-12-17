use std::collections::VecDeque;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::core::w;

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const MAX_HISTORY_ITEMS: usize = 4;
const MAX_PINNED_ITEMS: usize = 2;
const MAX_IMAGE_ITEMS: usize = 2;
const MAX_ITEM_BYTES: usize = 2_048;
const MAX_CLIPBOARD_UNITS: usize = MAX_ITEM_BYTES / 2;
const MAX_DIB_BYTES: usize = 8 * 1024 * 1024;
const THUMB_MAX_W: u32 = 48;
const THUMB_MAX_H: u32 = 32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardImage {
    pub width: u32,
    pub height: u32,
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub thumb_bgra: Vec<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ClipboardSnapshot {
    pub enabled: bool,
    pub images_enabled: bool,
    pub items: Vec<String>,
    pub pinned: Vec<String>,
    pub images: Vec<ClipboardImage>,
}

enum WorkerCommand {
    Capture,
    CopyText(String),
    Shutdown,
}

pub struct ClipboardClient {
    sender: Sender<WorkerCommand>,
    enabled: Arc<AtomicBool>,
    images_enabled: Arc<AtomicBool>,
    capture_queued: Arc<AtomicBool>,
    capture_gate: Arc<Mutex<()>>,
    history: Arc<Mutex<VecDeque<String>>>,
    pinned: Arc<Mutex<Vec<String>>>,
    images: Arc<Mutex<VecDeque<ClipboardImage>>>,
}

impl ClipboardClient {
    #[cfg(test)]
    pub fn start(enabled: bool) -> (Self, JoinHandle<()>) {
        Self::start_with_notify(enabled, false, 0, 0)
    }

    pub fn start_with_notify(
        enabled: bool,
        images_enabled: bool,
        notify_hwnd: isize,
        notify_message: u32,
    ) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let enabled = Arc::new(AtomicBool::new(enabled));
        let images_enabled = Arc::new(AtomicBool::new(images_enabled));
        let capture_queued = Arc::new(AtomicBool::new(false));
        let capture_gate = Arc::new(Mutex::new(()));
        let history = Arc::new(Mutex::new(VecDeque::new()));
        let pinned = Arc::new(Mutex::new(Vec::new()));
        let images = Arc::new(Mutex::new(VecDeque::new()));

        let worker_enabled = Arc::clone(&enabled);
        let worker_images_enabled = Arc::clone(&images_enabled);
        let worker_queued = Arc::clone(&capture_queued);
        let worker_gate = Arc::clone(&capture_gate);
        let worker_history = Arc::clone(&history);
        let worker_images = Arc::clone(&images);

        let worker = crate::modules::spawn_isolated_worker(
            "clipboard",
            "superior-clipboard",
            notify_hwnd,
            notify_message,
            move || {
                while let Ok(command) = receiver.recv() {
                    match command {
                        WorkerCommand::Capture => {
                            worker_queued.store(false, Ordering::SeqCst);
                            let text_captured = capture_if_enabled(
                                &worker_enabled,
                                &worker_gate,
                                &worker_history,
                                || unsafe { read_clipboard_text() },
                            );
                            let image_captured = capture_image_if_enabled(
                                &worker_enabled,
                                &worker_images_enabled,
                                &worker_gate,
                                &worker_images,
                                || unsafe { read_clipboard_image() },
                            );
                            if text_captured || image_captured {
                                crate::modules::notify_window(notify_hwnd, notify_message);
                            }
                        }
                        WorkerCommand::CopyText(text) => unsafe {
                            let _ = write_clipboard_text(&text);
                        },
                        WorkerCommand::Shutdown => break,
                    }
                }
            },
        );

        (
            Self {
                sender,
                enabled,
                images_enabled,
                capture_queued,
                capture_gate,
                history,
                pinned,
                images,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            enabled: self.enabled.load(Ordering::SeqCst),
            images_enabled: self.images_enabled.load(Ordering::SeqCst),
            items: self
                .history
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .cloned()
                .collect(),
            pinned: self
                .pinned
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            images: self
                .images
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .cloned()
                .collect(),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.clear_history();
            self.clear_pinned();
            self.clear_images();
        }
    }

    pub fn set_images_enabled(&self, enabled: bool) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.images_enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            self.clear_images();
        }
    }

    pub fn clipboard_changed(&self) {
        if !self.enabled.load(Ordering::SeqCst)
            || self
                .capture_queued
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .is_err()
        {
            return;
        }
        if self.sender.send(WorkerCommand::Capture).is_err() {
            self.capture_queued.store(false, Ordering::SeqCst);
        }
    }

    pub fn copy_item(&self, index: usize) {
        let item = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(index)
            .cloned();
        if let Some(text) = item {
            let _ = self.sender.send(WorkerCommand::CopyText(text));
        }
    }

    /// Pins a clipboard history item so it survives Clear while capture remains enabled.
    pub fn pin_item(&self, index: usize) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let item = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(index)
            .cloned();
        if let Some(text) = item {
            let mut pinned = self
                .pinned
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !pinned.contains(&text) {
                if pinned.len() >= MAX_PINNED_ITEMS {
                    pinned.pop();
                }
                pinned.insert(0, text);
            }
        }
    }

    pub fn unpin_item(&self, pinned_index: usize) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut pinned = self
            .pinned
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pinned_index < pinned.len() {
            pinned.remove(pinned_index);
        }
    }

    pub fn copy_pinned(&self, pinned_index: usize) {
        let item = self
            .pinned
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(pinned_index)
            .cloned();
        if let Some(text) = item {
            let _ = self.sender.send(WorkerCommand::CopyText(text));
        }
    }

    pub fn delete(&self, index: usize) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut history = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if index < history.len() {
            history.remove(index);
        }
    }

    pub fn delete_image(&self, index: usize) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut images = self
            .images
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if index < images.len() {
            images.remove(index);
        }
    }

    pub fn clear(&self) {
        let _capture_guard = self
            .capture_gate
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.clear_history();
        self.clear_images();
    }

    fn clear_history(&self) {
        self.history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    fn clear_pinned(&self) {
        self.pinned
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    fn clear_images(&self) {
        self.images
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

fn capture_if_enabled(
    enabled: &AtomicBool,
    capture_gate: &Mutex<()>,
    history: &Mutex<VecDeque<String>>,
    read: impl FnOnce() -> Option<String>,
) -> bool {
    let _capture_guard = capture_gate
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    let Some(text) = read() else {
        return false;
    };
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    let text = bound_text(&text);
    if text.is_empty() {
        return false;
    }

    let mut history = history
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !enabled.load(Ordering::SeqCst) {
        return false;
    }
    if history.front() == Some(&text) {
        return false;
    }
    history.push_front(text);
    history.truncate(MAX_HISTORY_ITEMS);
    true
}

fn capture_image_if_enabled(
    enabled: &AtomicBool,
    images_enabled: &AtomicBool,
    capture_gate: &Mutex<()>,
    images: &Mutex<VecDeque<ClipboardImage>>,
    read: impl FnOnce() -> Option<ClipboardImage>,
) -> bool {
    let _capture_guard = capture_gate
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if !enabled.load(Ordering::SeqCst) || !images_enabled.load(Ordering::SeqCst) {
        return false;
    }
    let Some(image) = read() else {
        return false;
    };
    if !enabled.load(Ordering::SeqCst) || !images_enabled.load(Ordering::SeqCst) {
        return false;
    }
    let mut images = images
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if images.front() == Some(&image) {
        return false;
    }
    images.push_front(image);
    images.truncate(MAX_IMAGE_ITEMS);
    true
}

fn bound_text(text: &str) -> String {
    let mut end = text.len().min(MAX_ITEM_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

pub fn parse_dib_to_thumbnail(dib_bytes: &[u8]) -> Option<ClipboardImage> {
    if dib_bytes.len() < size_of::<BITMAPINFOHEADER>() || dib_bytes.len() > MAX_DIB_BYTES {
        return None;
    }
    let header_size = u32::from_le_bytes(dib_bytes[0..4].try_into().ok()?) as usize;
    if header_size < size_of::<BITMAPINFOHEADER>() || header_size > dib_bytes.len() {
        return None;
    }
    let width = i32::from_le_bytes(dib_bytes[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(dib_bytes[8..12].try_into().ok()?);
    let planes = u16::from_le_bytes(dib_bytes[12..14].try_into().ok()?);
    let bpp = u16::from_le_bytes(dib_bytes[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib_bytes[16..20].try_into().ok()?);

    if width <= 0 || height_raw == 0 || planes != 1 || (bpp != 24 && bpp != 32) || compression != 0
    {
        return None;
    }
    let src_w = width as u32;
    let top_down = height_raw < 0;
    let src_h = height_raw.unsigned_abs();
    if src_w > 16_384 || src_h > 16_384 {
        return None;
    }

    let stride = (src_w as usize * bpp as usize).div_ceil(32) * 4;
    let pixel_offset = header_size;
    let required = stride.checked_mul(src_h as usize)?;
    if dib_bytes.len().saturating_sub(pixel_offset) < required {
        return None;
    }
    let pixels = &dib_bytes[pixel_offset..pixel_offset + required];

    let thumb_w = src_w.clamp(1, THUMB_MAX_W);
    let thumb_h = src_h.clamp(1, THUMB_MAX_H);
    let mut thumb_bgra = vec![0u8; thumb_w as usize * thumb_h as usize * 4];
    let bytes_per_px = (bpp / 8) as usize;

    for ty in 0..thumb_h {
        let sy_top = (ty as u64 * src_h as u64 / thumb_h as u64) as usize;
        let sy = if top_down {
            sy_top
        } else {
            (src_h as usize - 1).saturating_sub(sy_top)
        };
        let row_start = sy * stride;
        for tx in 0..thumb_w {
            let sx = (tx as u64 * src_w as u64 / thumb_w as u64) as usize;
            let src_idx = row_start + sx * bytes_per_px;
            let dst_idx = (ty as usize * thumb_w as usize + tx as usize) * 4;
            thumb_bgra[dst_idx] = pixels[src_idx];
            thumb_bgra[dst_idx + 1] = pixels[src_idx + 1];
            thumb_bgra[dst_idx + 2] = pixels[src_idx + 2];
            thumb_bgra[dst_idx + 3] = 255;
        }
    }

    Some(ClipboardImage {
        width: src_w,
        height: src_h,
        thumb_w,
        thumb_h,
        thumb_bgra,
    })
}

/// Filters clipboard clips case-insensitively while preserving original slot indices.
#[cfg(test)]
pub fn filter_clips(items: &[String], query: &str) -> Vec<(usize, String)> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return items
            .iter()
            .enumerate()
            .map(|(i, s)| (i, s.clone()))
            .collect();
    }
    let needle = trimmed.to_ascii_lowercase();
    items
        .iter()
        .enumerate()
        .filter(|(_, s)| s.to_ascii_lowercase().contains(&needle))
        .map(|(i, s)| (i, s.clone()))
        .collect()
}

pub fn should_skip_clipboard_capture(
    has_exclude_format: bool,
    can_include_history_dword: Option<u32>,
) -> bool {
    has_exclude_format || can_include_history_dword == Some(0)
}

fn privacy_formats() -> (u32, u32) {
    static EXCLUDE_FMT: OnceLock<u32> = OnceLock::new();
    static HISTORY_FMT: OnceLock<u32> = OnceLock::new();
    let exclude = *EXCLUDE_FMT.get_or_init(|| unsafe {
        RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))
    });
    let history =
        *HISTORY_FMT.get_or_init(|| unsafe { RegisterClipboardFormatW(w!("CanIncludeInHistory")) });
    (exclude, history)
}

unsafe fn is_clipboard_sensitive() -> bool {
    let (exclude_fmt, history_fmt) = privacy_formats();
    let has_exclude =
        exclude_fmt != 0 && unsafe { IsClipboardFormatAvailable(exclude_fmt).is_ok() };
    let can_history =
        if history_fmt != 0 && unsafe { IsClipboardFormatAvailable(history_fmt).is_ok() } {
            unsafe {
                GetClipboardData(history_fmt).ok().and_then(|handle| {
                    let mem = HGLOBAL(handle.0);
                    let size = GlobalSize(mem);
                    if size < size_of::<u32>() {
                        return None;
                    }
                    let ptr = GlobalLock(mem).cast::<u32>();
                    if ptr.is_null() {
                        return None;
                    }
                    let _guard = GlobalMemoryGuard(mem);
                    Some(std::ptr::read_unaligned(ptr))
                })
            }
        } else {
            None
        };
    should_skip_clipboard_capture(has_exclude, can_history)
}

unsafe fn read_clipboard_text() -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || OpenClipboard(None).is_err() {
            return None;
        }
        let _clipboard = ClipboardGuard;
        if is_clipboard_sensitive() {
            return None;
        }
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        if handle == HANDLE::default() {
            return None;
        }
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size < size_of::<u16>() {
            return None;
        }
        let pointer = GlobalLock(memory).cast::<u16>();
        if pointer.is_null() {
            return None;
        }
        let _memory = GlobalMemoryGuard(memory);
        let available_units = (size / size_of::<u16>()).min(MAX_CLIPBOARD_UNITS);
        let units = std::slice::from_raw_parts(pointer, available_units);
        let length = units
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..length]);
        (!text.is_empty()).then_some(text)
    }
}

unsafe fn read_clipboard_image() -> Option<ClipboardImage> {
    unsafe {
        if IsClipboardFormatAvailable(CF_DIB).is_err() || OpenClipboard(None).is_err() {
            return None;
        }
        let _clipboard = ClipboardGuard;
        if is_clipboard_sensitive() {
            return None;
        }
        let handle = GetClipboardData(CF_DIB).ok()?;
        if handle == HANDLE::default() {
            return None;
        }
        let memory = HGLOBAL(handle.0);
        let size = GlobalSize(memory);
        if size < size_of::<BITMAPINFOHEADER>() || size > MAX_DIB_BYTES {
            return None;
        }
        let pointer = GlobalLock(memory).cast::<u8>();
        if pointer.is_null() {
            return None;
        }
        let _memory = GlobalMemoryGuard(memory);
        let bytes = std::slice::from_raw_parts(pointer, size);
        parse_dib_to_thumbnail(bytes)
    }
}

unsafe fn write_clipboard_text(text: &str) -> bool {
    let units = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let byte_len = units.len() * size_of::<u16>();
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            return false;
        };
        let ptr = GlobalLock(mem).cast::<u16>();
        if ptr.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), ptr, units.len());
        let _ = GlobalUnlock(mem);

        if OpenClipboard(None).is_err() {
            return false;
        }
        let _clipboard = ClipboardGuard;
        if EmptyClipboard().is_err() {
            return false;
        }
        SetClipboardData(CF_UNICODETEXT, HANDLE(mem.0)).is_ok()
    }
}

struct ClipboardGuard;

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalMemoryGuard(HGLOBAL);

impl Drop for GlobalMemoryGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_HISTORY_ITEMS, MAX_IMAGE_ITEMS, MAX_ITEM_BYTES, bound_text, capture_if_enabled,
        capture_image_if_enabled, parse_dib_to_thumbnail,
    };
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn disabled_capture_never_calls_the_clipboard_reader() {
        let enabled = AtomicBool::new(false);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        let called = AtomicBool::new(false);

        let captured = capture_if_enabled(&enabled, &capture_gate, &history, || {
            called.store(true, Ordering::SeqCst);
            Some("private text".to_owned())
        });

        assert!(!captured);
        assert!(!called.load(Ordering::SeqCst));
        assert!(history.lock().unwrap().is_empty());
    }

    #[test]
    fn capture_is_bounded_and_deduplicates_consecutive_text() {
        let enabled = AtomicBool::new(true);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        let text = "a".repeat(MAX_ITEM_BYTES + 50);

        assert!(capture_if_enabled(
            &enabled,
            &capture_gate,
            &history,
            || Some(text.clone())
        ));
        assert!(!capture_if_enabled(
            &enabled,
            &capture_gate,
            &history,
            || Some(text)
        ));

        let history = history.lock().unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history.front().unwrap().len(), MAX_ITEM_BYTES);
    }

    #[test]
    fn history_keeps_only_the_most_recent_items() {
        let enabled = AtomicBool::new(true);
        let capture_gate = Mutex::new(());
        let history = Mutex::new(VecDeque::new());
        for value in ["one", "two", "three", "four", "five"] {
            capture_if_enabled(&enabled, &capture_gate, &history, || Some(value.to_owned()));
        }

        let history = history.lock().unwrap();
        assert_eq!(history.len(), MAX_HISTORY_ITEMS);
        assert_eq!(history.front().unwrap(), "five");
        assert_eq!(history.back().unwrap(), "two");
    }

    #[test]
    fn text_limit_does_not_split_a_utf8_character() {
        let text = format!("{}é", "a".repeat(MAX_ITEM_BYTES - 1));
        let bounded = bound_text(&text);

        assert_eq!(bounded.len(), MAX_ITEM_BYTES - 1);
        assert!(bounded.is_char_boundary(bounded.len()));
    }

    #[test]
    fn image_capture_respects_separate_opt_in_and_parses_dib_thumbnails() {
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes()); // biSize
        dib.extend_from_slice(&4i32.to_le_bytes()); // width
        dib.extend_from_slice(&(-2i32).to_le_bytes()); // top-down height 2
        dib.extend_from_slice(&1u16.to_le_bytes()); // planes
        dib.extend_from_slice(&32u16.to_le_bytes()); // 32 bpp
        dib.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
        dib.extend_from_slice(&[0u8; 20]); // remainder of BITMAPINFOHEADER
        for _ in 0..8 {
            dib.extend_from_slice(&[10, 20, 30, 0]);
        }
        let parsed = parse_dib_to_thumbnail(&dib).unwrap();
        assert_eq!(parsed.width, 4);
        assert_eq!(parsed.height, 2);
        assert_eq!(parsed.thumb_bgra[0..4], [10, 20, 30, 255]);

        let enabled = AtomicBool::new(true);
        let images_enabled = AtomicBool::new(false);
        let gate = Mutex::new(());
        let images = Mutex::new(VecDeque::new());
        assert!(!capture_image_if_enabled(
            &enabled,
            &images_enabled,
            &gate,
            &images,
            || Some(parsed.clone())
        ));
        images_enabled.store(true, Ordering::SeqCst);
        for w in 1..=4 {
            let mut item = parsed.clone();
            item.width = w;
            capture_image_if_enabled(&enabled, &images_enabled, &gate, &images, || Some(item));
        }
        assert_eq!(images.lock().unwrap().len(), MAX_IMAGE_ITEMS);
    }

    #[test]
    fn deletion_clear_and_disabling_remove_memory_history() {
        let (client, worker) = super::ClipboardClient::start(true);
        client
            .history
            .lock()
            .unwrap()
            .extend(["one".to_owned(), "two".to_owned()]);

        client.delete(0);
        assert_eq!(client.snapshot().items, ["two"]);
        client.clear();
        assert!(client.snapshot().items.is_empty());

        client
            .history
            .lock()
            .unwrap()
            .push_back("sensitive".to_owned());
        client.set_enabled(false);
        assert!(client.snapshot().items.is_empty());
        assert!(client.snapshot().pinned.is_empty());

        client.shutdown();
        worker.join().unwrap();
    }

    #[test]
    fn password_manager_formats_and_pins_behave_safely() {
        assert!(super::should_skip_clipboard_capture(true, None));
        assert!(super::should_skip_clipboard_capture(false, Some(0)));
        assert!(!super::should_skip_clipboard_capture(false, Some(1)));
        assert!(!super::should_skip_clipboard_capture(false, None));

        let filtered = super::filter_clips(
            &["Cargo build".to_owned(), "Meeting notes".to_owned()],
            "CARGO",
        );
        assert_eq!(filtered, vec![(0, "Cargo build".to_owned())]);

        let (client, worker) = super::ClipboardClient::start(true);
        client
            .history
            .lock()
            .unwrap()
            .extend(["keep me".to_owned(), "drop me".to_owned()]);
        client.pin_item(0);
        client.clear();
        assert!(client.snapshot().items.is_empty());
        assert_eq!(client.snapshot().pinned, ["keep me"]);
        client.set_enabled(false);
        assert!(client.snapshot().pinned.is_empty());
        client.shutdown();
        worker.join().unwrap();
    }
}
