use crate::shelf::ShelfItem;
use crate::weather::WeatherSnapshot;
use std::collections::VecDeque;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Media models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    NoSession,
    Ready,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepeatMode {
    None,
    Track,
    List,
}

pub fn next_repeat_mode(current: Option<RepeatMode>) -> RepeatMode {
    match current.unwrap_or(RepeatMode::None) {
        RepeatMode::None => RepeatMode::List,
        RepeatMode::List => RepeatMode::Track,
        RepeatMode::Track => RepeatMode::None,
    }
}

/// Decoded album artwork thumbnail (top-down PBGRA bytes) and extracted accent color.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaArt {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub accent_rgb: u32,
}

/// Summary of an active OS media playback source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaSourceEntry {
    pub aumid: String,
    pub label: String,
    pub playing: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaSnapshot {
    pub availability: Availability,
    pub playback: PlaybackState,
    pub title: String,
    pub artist: String,
    pub album_title: String,
    pub source_id: String,
    pub source_label: String,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub last_updated_ticks: i64,
    pub shuffle: Option<bool>,
    pub repeat_mode: Option<RepeatMode>,
    pub art: Option<Arc<MediaArt>>,
    pub sources: Vec<MediaSourceEntry>,
}

impl MediaSnapshot {
    pub fn no_session() -> Self {
        Self {
            availability: Availability::NoSession,
            playback: PlaybackState::Unknown,
            title: String::new(),
            artist: String::new(),
            album_title: String::new(),
            source_id: String::new(),
            source_label: String::new(),
            position_ms: 0,
            duration_ms: 0,
            last_updated_ticks: 0,
            shuffle: None,
            repeat_mode: None,
            art: None,
            sources: Vec::new(),
        }
    }

    pub fn unavailable() -> Self {
        Self {
            availability: Availability::Unavailable,
            ..Self::no_session()
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransportAction {
    Previous,
    TogglePlayback,
    Next,
}

/// Ensures `accent_rgb` meets at least ~3.2:1 contrast against `bg_rgb` for dark & light themes.
pub fn ensure_contrast_against_bg(accent_rgb: u32, bg_rgb: u32) -> u32 {
    let mut r = ((accent_rgb >> 16) & 0xFF) as f32;
    let mut g = ((accent_rgb >> 8) & 0xFF) as f32;
    let mut b = (accent_rgb & 0xFF) as f32;
    let bg_lum = relative_luminance(bg_rgb);
    let lighten = bg_lum < 0.45;

    for _ in 0..16 {
        let cur = ((r.round() as u32) << 16) | ((g.round() as u32) << 8) | (b.round() as u32);
        let cur_lum = relative_luminance(cur);
        let ratio = (cur_lum.max(bg_lum) + 0.05) / (cur_lum.min(bg_lum) + 0.05);
        if ratio >= 3.2 {
            return cur;
        }
        if lighten {
            r += (255.0 - r) * 0.22;
            g += (255.0 - g) * 0.22;
            b += (255.0 - b) * 0.22;
        } else {
            r *= 0.80;
            g *= 0.80;
            b *= 0.80;
        }
    }

    ((r.round().clamp(0.0, 255.0) as u32) << 16)
        | ((g.round().clamp(0.0, 255.0) as u32) << 8)
        | (b.round().clamp(0.0, 255.0) as u32)
}

fn relative_luminance(rgb: u32) -> f32 {
    let lin = |c: u32| -> f32 {
        let s = (c & 0xFF) as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(rgb >> 16) + 0.7152 * lin(rgb >> 8) + 0.0722 * lin(rgb)
}

// ---------------------------------------------------------------------------
// Audio models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioAvailability {
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppAudioSession {
    pub pid: u32,
    pub label: String,
    pub volume_percent: u8,
    pub muted: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioSnapshot {
    pub availability: AudioAvailability,
    pub volume_percent: Option<u8>,
    pub muted: Option<bool>,
    pub mic_volume_percent: Option<u8>,
    pub mic_muted: Option<bool>,
    pub sessions: Vec<AppAudioSession>,
    pub event_label: Option<String>,
    pub event_seq: u64,
}

impl AudioSnapshot {
    pub fn unavailable() -> Self {
        Self {
            availability: AudioAvailability::Unavailable,
            volume_percent: None,
            muted: None,
            mic_volume_percent: None,
            mic_muted: None,
            sessions: Vec::new(),
            event_label: None,
            event_seq: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudioAction {
    Down,
    ToggleMute,
    Up,
    SetPercent(u8),
    ToggleMicMute,
    AppDelta { pid: u32, increase: bool },
    AppToggleMute { pid: u32 },
}

// ---------------------------------------------------------------------------
// Brightness & Controls models
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BrightnessAction {
    Down,
    Up,
    SetPercent(u8),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BrightnessSnapshot {
    pub percent: Option<u8>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ControlsSnapshot {
    pub radios_available: bool,
    pub wifi_on: Option<bool>,
    pub bluetooth_on: Option<bool>,
    pub night_tint_on: bool,
    pub night_tint_supported: bool,
    pub focus_mode: bool,
    pub focus_deferred_count: usize,
    pub last_status: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlsAction {
    Refresh,
    ToggleWifi,
    ToggleBluetooth,
    ToggleNightTint,
}

const MAX_DEFERRED_ALERTS: usize = 8;

/// Deterministic in-app Focus Mode alert queue that suppresses non-urgent banners until Focus exits.
#[derive(Clone, Debug, Default)]
pub struct FocusQueue {
    active: bool,
    deferred: Vec<String>,
}

impl FocusQueue {
    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn deferred_count(&self) -> usize {
        self.deferred.len()
    }

    pub fn set_active(&mut self, active: bool) -> Option<String> {
        self.active = active;
        if active { None } else { self.drain_summary() }
    }

    pub fn should_display_or_defer(&mut self, label: &str, urgent: bool) -> bool {
        if !self.active || urgent {
            return true;
        }
        let clean = label.trim();
        if !clean.is_empty() && !self.deferred.iter().any(|existing| existing == clean) {
            if self.deferred.len() >= MAX_DEFERRED_ALERTS {
                self.deferred.remove(0);
            }
            self.deferred.push(clean.to_owned());
        }
        false
    }

    fn drain_summary(&mut self) -> Option<String> {
        let count = self.deferred.len();
        let last = self.deferred.pop();
        self.deferred.clear();
        match count {
            0 => None,
            1 => last.map(|item| format!("FOCUS EXIT: {item}")),
            n => Some(format!("{n} ALERTS IN FOCUS")),
        }
    }
}

// ---------------------------------------------------------------------------
// Clipboard, System, Bluetooth, Privacy, DND, Spectrum, Launcher, Lookup
// ---------------------------------------------------------------------------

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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BatteryStatus {
    Percent(u8),
    NoBattery,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemSnapshot {
    pub cpu_percent: Option<u8>,
    pub memory_percent: Option<u8>,
    pub disk_used_percent: Option<u8>,
    pub gpu_percent: Option<u8>,
    pub battery: BatteryStatus,
    pub download_bytes_per_second: Option<u64>,
    pub upload_bytes_per_second: Option<u64>,
}

impl Default for SystemSnapshot {
    fn default() -> Self {
        Self {
            cpu_percent: None,
            memory_percent: None,
            disk_used_percent: None,
            gpu_percent: None,
            battery: BatteryStatus::Unavailable,
            download_bytes_per_second: None,
            upload_bytes_per_second: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BluetoothCategory {
    Headphones,
    Speaker,
    Mouse,
    Keyboard,
    Controller,
    Phone,
    Generic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BluetoothDeviceInfo {
    pub id: String,
    pub name: String,
    pub battery_percent: Option<u8>,
    pub category: BluetoothCategory,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BluetoothAlert {
    pub connected: bool,
    pub name: String,
    pub battery_percent: Option<u8>,
    pub category: BluetoothCategory,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BluetoothSnapshot {
    pub enabled: bool,
    pub connected: Vec<BluetoothDeviceInfo>,
    pub latest_alert: Option<BluetoothAlert>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PrivacySnapshot {
    pub camera_active: bool,
    pub microphone_active: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct LockKeysSnapshot {
    pub caps_lock: bool,
    pub num_lock: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DndReason {
    #[default]
    None,
    Busy,
    FullscreenD3d,
    Presentation,
    QuietTime,
}

impl DndReason {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Busy => "DND",
            Self::FullscreenD3d => "GAME",
            Self::Presentation => "PRES",
            Self::QuietTime => "QUIET",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DndStatus {
    pub active: bool,
    pub reason: DndReason,
}

pub const SPECTRUM_BANDS: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct SpectrumSnapshot {
    pub active: bool,
    pub bands: [f32; SPECTRUM_BANDS],
    pub peak: f32,
}

impl Default for SpectrumSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            bands: [0.0; SPECTRUM_BANDS],
            peak: 0.0,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchTarget {
    pub title: String,
    pub subtitle: String,
    pub target: String,
    pub kind_badge: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LookupStatus {
    Idle,
    Loading,
    Found,
    NotFound,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupHistoryEntry {
    pub query: String,
    pub title: String,
    pub subtitle: String,
    pub definition: String,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LookupSnapshot {
    pub status: LookupStatus,
    pub query: String,
    pub title: String,
    pub subtitle: String,
    pub definition: String,
    pub example: String,
    pub source: String,
    pub recent: Vec<LookupHistoryEntry>,
}

impl Default for LookupSnapshot {
    fn default() -> Self {
        Self {
            status: LookupStatus::Idle,
            query: String::new(),
            title: String::new(),
            subtitle: String::new(),
            definition: String::new(),
            example: String::new(),
            source: String::new(),
            recent: Vec::new(),
        }
    }
}

/// Unified point-in-time snapshot bundle passed to the UI painter across all OS frontends.
#[derive(Clone, Debug)]
pub struct ExpandedSnapshots {
    pub media: MediaSnapshot,
    pub audio: AudioSnapshot,
    pub controls: ControlsSnapshot,
    pub brightness: BrightnessSnapshot,
    pub clipboard: ClipboardSnapshot,
    pub system: SystemSnapshot,
    pub privacy: PrivacySnapshot,
    pub spectrum: SpectrumSnapshot,
    pub weather: WeatherSnapshot,
    pub dnd: DndStatus,
    pub shelf_items: Vec<ShelfItem>,
}

impl Default for ExpandedSnapshots {
    fn default() -> Self {
        Self {
            media: MediaSnapshot::no_session(),
            audio: AudioSnapshot::unavailable(),
            controls: ControlsSnapshot::default(),
            brightness: BrightnessSnapshot::default(),
            clipboard: ClipboardSnapshot::default(),
            system: SystemSnapshot::default(),
            privacy: PrivacySnapshot::default(),
            spectrum: SpectrumSnapshot::default(),
            weather: WeatherSnapshot::default(),
            dnd: DndStatus::default(),
            shelf_items: Vec::new(),
        }
    }
}

// ---------------------------------------------------------------------------
// Bounded opt-in text clipboard buffer
// ---------------------------------------------------------------------------

pub const MAX_CLIPBOARD_ITEMS: usize = 4;
pub const MAX_CLIPBOARD_BYTES: usize = 2048;

#[derive(Clone, Debug, Default)]
pub struct ClipboardBuffer {
    pub enabled: bool,
    pub images_enabled: bool,
    pub items: VecDeque<String>,
    pub pinned: Vec<String>,
}

impl ClipboardBuffer {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.items.clear();
            self.pinned.clear();
        }
    }

    pub fn set_images_enabled(&mut self, enabled: bool) {
        self.images_enabled = enabled;
    }

    pub fn push_captured_text(&mut self, raw: &str) -> bool {
        if !self.enabled {
            return false;
        }
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut bounded = String::new();
        for ch in trimmed.chars() {
            if bounded.len() + ch.len_utf8() > MAX_CLIPBOARD_BYTES {
                break;
            }
            bounded.push(ch);
        }
        if self.items.front().is_some_and(|first| first == &bounded)
            || self.pinned.iter().any(|p| p == &bounded)
        {
            return false;
        }
        self.items.retain(|existing| existing != &bounded);
        self.items.push_front(bounded);
        self.items.truncate(MAX_CLIPBOARD_ITEMS);
        true
    }

    pub fn pin_item(&mut self, idx: usize) {
        if idx < self.items.len()
            && let Some(val) = self.items.remove(idx)
            && !self.pinned.iter().any(|p| p == &val)
        {
            self.pinned.clear();
            self.pinned.push(val);
        }
    }

    pub fn unpin_item(&mut self, idx: usize) {
        if idx < self.pinned.len() {
            self.pinned.remove(idx);
        }
    }

    pub fn delete_item(&mut self, idx: usize) {
        if idx < self.items.len() {
            self.items.remove(idx);
        }
    }

    pub fn clear_unpinned(&mut self) {
        self.items.clear();
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            enabled: self.enabled,
            images_enabled: self.images_enabled,
            items: self.items.iter().cloned().collect(),
            pinned: self.pinned.clone(),
            images: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS};

    #[test]
    fn shared_clipboard_buffer_is_opt_in_bounded_and_clears_on_disable() {
        let mut buf = ClipboardBuffer::default();
        assert!(!buf.push_captured_text("ignored"));
        buf.set_enabled(true);
        assert!(buf.push_captured_text("alpha"));
        assert!(!buf.push_captured_text("alpha"));
        for i in 0..8 {
            let _ = buf.push_captured_text(&format!("entry-{i}"));
        }
        assert_eq!(buf.items.len(), MAX_CLIPBOARD_ITEMS);
        let huge = "x".repeat(MAX_CLIPBOARD_BYTES + 128);
        assert!(buf.push_captured_text(&huge));
        assert!(buf.items[0].len() <= MAX_CLIPBOARD_BYTES);
        buf.pin_item(0);
        buf.clear_unpinned();
        assert_eq!(buf.pinned.len(), 1);
        buf.set_enabled(false);
        assert!(buf.pinned.is_empty());
    }
}
