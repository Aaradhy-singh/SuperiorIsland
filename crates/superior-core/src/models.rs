use crate::agents::AgentsSnapshot;
use crate::lyrics::LyricsSnapshot;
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

impl SpectrumSnapshot {
    /// Generates smooth music-reactive 12-band spectrum levels when OS loopback audio is unavailable.
    pub fn synthesize_playing(phase_sec: f32) -> Self {
        let mut bands = [0.0f32; SPECTRUM_BANDS];
        let mut peak = 0.0f32;
        for (i, slot) in bands.iter_mut().enumerate() {
            let f = i as f32;
            let wave1 = (phase_sec * (3.1 + f * 0.43) + f * 0.85).sin() * 0.5 + 0.5;
            let wave2 = (phase_sec * (1.9 + f * 0.27) + f * 1.65).cos() * 0.5 + 0.5;
            let tilt = 1.0 - (f / SPECTRUM_BANDS as f32) * 0.35;
            let lvl = ((wave1 * 0.62 + wave2 * 0.38) * tilt).clamp(0.14, 0.94);
            *slot = lvl;
            if lvl > peak {
                peak = lvl;
            }
        }
        Self {
            active: true,
            bands,
            peak,
        }
    }
}

/// Decodes a PNG image in memory to `(width, height, straight_rgba8)`.
pub fn decode_png_rgba(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if png_bytes.len() > 16 * 1024 * 1024 {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let buf_size = reader.output_buffer_size()?;
    if buf_size > 64 * 1024 * 1024 {
        return None;
    }
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let w = info.width;
    let h = info.height;
    let raw = &buf[..info.buffer_size()];
    let pixel_count = (w as usize).checked_mul(h as usize)?;
    let rgba = match info.color_type {
        png::ColorType::Rgba if raw.len() >= pixel_count * 4 => raw[..pixel_count * 4].to_vec(),
        png::ColorType::Rgb if raw.len() >= pixel_count * 3 => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for chunk in raw[..pixel_count * 3].as_chunks::<3>().0 {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha if raw.len() >= pixel_count * 2 => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for chunk in raw[..pixel_count * 2].as_chunks::<2>().0 {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        png::ColorType::Grayscale if raw.len() >= pixel_count => {
            let mut out = Vec::with_capacity(pixel_count * 4);
            for &g in &raw[..pixel_count] {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        _ => return None,
    };
    Some((w, h, rgba))
}

/// Encodes straight RGBA8 pixels into lossless PNG bytes.
pub fn encode_rgba_to_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let expected = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if width == 0 || height == 0 || rgba.len() < expected {
        return None;
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&rgba[..expected]).ok()?;
    }
    Some(out)
}

/// Resizes straight RGBA8 image into top-down premultiplied PBGRA bytes matching `ThumbnailSpec`.
pub fn resize_rgba_to_pbgra(
    src_w: u32,
    src_h: u32,
    rgba: &[u8],
    max_w: u32,
    max_h: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let sw = src_w as usize;
    let sh = src_h as usize;
    if sw == 0 || sh == 0 || max_w == 0 || max_h == 0 || rgba.len() < sw.checked_mul(sh)? * 4 {
        return None;
    }
    let scale = (max_w as f32 / src_w as f32)
        .min(max_h as f32 / src_h as f32)
        .min(1.0);
    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, max_w);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, max_h);
    let mut pbgra = vec![0u8; (dst_w as usize) * (dst_h as usize) * 4];
    for dy in 0..dst_h {
        let sy = ((dy as u64 * src_h as u64) / dst_h as u64).min((src_h - 1) as u64) as usize;
        for dx in 0..dst_w {
            let sx = ((dx as u64 * src_w as u64) / dst_w as u64).min((src_w - 1) as u64) as usize;
            let s_idx = (sy * sw + sx) * 4;
            let d_idx = (dy as usize * dst_w as usize + dx as usize) * 4;
            let r = rgba[s_idx] as u32;
            let g = rgba[s_idx + 1] as u32;
            let b = rgba[s_idx + 2] as u32;
            let a = rgba[s_idx + 3] as u32;
            pbgra[d_idx] = ((b * a + 127) / 255) as u8;
            pbgra[d_idx + 1] = ((g * a + 127) / 255) as u8;
            pbgra[d_idx + 2] = ((r * a + 127) / 255) as u8;
            pbgra[d_idx + 3] = a as u8;
        }
    }
    Some((dst_w, dst_h, pbgra))
}

/// Computes a vibrant accent RGB from top-down BGRA thumbnail pixels.
pub fn extract_dominant_accent_bgra(bgra: &[u8]) -> u32 {
    let mut best_score = 0.0f32;
    let mut best_rgb = 0x7A_A2_F7u32;
    let mut sum_r = 0u64;
    let mut sum_g = 0u64;
    let mut sum_b = 0u64;
    let mut count = 0u64;
    for px in bgra.as_chunks::<4>().0.iter().step_by(3) {
        if px[3] < 48 {
            continue;
        }
        let b = px[0] as f32 / 255.0;
        let g = px[1] as f32 / 255.0;
        let r = px[2] as f32 / 255.0;
        sum_r += px[2] as u64;
        sum_g += px[1] as u64;
        sum_b += px[0] as u64;
        count += 1;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = if max_c > 0.05 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        if (0.14..=0.88).contains(&luma) {
            let score = sat * 2.4 + (1.0 - (luma - 0.55).abs());
            if score > best_score {
                best_score = score;
                best_rgb = ((px[2] as u32) << 16) | ((px[1] as u32) << 8) | (px[0] as u32);
            }
        }
    }
    if best_score > 0.45 {
        return best_rgb;
    }
    if let (Some(ar), Some(ag), Some(ab)) = (
        sum_r.checked_div(count),
        sum_g.checked_div(count),
        sum_b.checked_div(count),
    ) {
        return ((ar as u32) << 16) | ((ag as u32) << 8) | (ab as u32);
    }
    best_rgb
}

pub fn build_media_art_from_png(png_bytes: &[u8]) -> Option<MediaArt> {
    let (sw, sh, rgba) = decode_png_rgba(png_bytes)?;
    let (width, height, bgra) = resize_rgba_to_pbgra(sw, sh, &rgba, 66, 66)?;
    let accent_rgb = extract_dominant_accent_bgra(&bgra);
    Some(MediaArt {
        width,
        height,
        bgra,
        accent_rgb,
    })
}

pub fn build_clipboard_image_from_png(png_bytes: &[u8]) -> Option<ClipboardImage> {
    let (width, height, rgba) = decode_png_rgba(png_bytes)?;
    let (thumb_w, thumb_h, thumb_bgra) = resize_rgba_to_pbgra(width, height, &rgba, 56, 36)?;
    Some(ClipboardImage {
        width,
        height,
        thumb_w,
        thumb_h,
        thumb_bgra,
    })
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

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NotificationAccess {
    #[default]
    Disabled,
    RequiresPackageIdentity,
    PermissionDenied,
    Allowed,
    Unavailable,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AppNotification {
    pub id: u64,
    pub app: String,
    pub title: String,
    pub body: String,
}

impl AppNotification {
    pub fn banner_title(&self) -> String {
        let app = self.app.trim();
        let title = self.title.trim();
        let body = self.body.trim();
        if !app.is_empty() && !title.is_empty() && !body.is_empty() {
            format!("{app} · {title}")
        } else if !app.is_empty() {
            app.to_owned()
        } else if !title.is_empty() {
            title.to_owned()
        } else {
            "Notification".to_owned()
        }
    }

    pub fn banner_subtitle(&self) -> String {
        let body = self.body.trim();
        if !body.is_empty() {
            body.to_owned()
        } else {
            self.title.trim().to_owned()
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NotificationSnapshot {
    pub enabled: bool,
    pub access: NotificationAccess,
    pub items: Vec<AppNotification>,
    pub active_banner: Option<AppNotification>,
}

/// Unified point-in-time snapshot bundle passed to the UI painter across all OS frontends.
#[derive(Clone, Debug)]
pub struct ExpandedSnapshots {
    pub media: MediaSnapshot,
    pub lyrics: LyricsSnapshot,
    pub audio: AudioSnapshot,
    pub controls: ControlsSnapshot,
    pub brightness: BrightnessSnapshot,
    pub clipboard: ClipboardSnapshot,
    pub system: SystemSnapshot,
    pub agents: AgentsSnapshot,
    pub privacy: PrivacySnapshot,
    pub spectrum: SpectrumSnapshot,
    pub weather: WeatherSnapshot,
    pub dnd: DndStatus,
    pub notifications: NotificationSnapshot,
    pub shelf_items: Vec<ShelfItem>,
}

impl Default for ExpandedSnapshots {
    fn default() -> Self {
        Self {
            media: MediaSnapshot::no_session(),
            lyrics: LyricsSnapshot::default(),
            audio: AudioSnapshot::unavailable(),
            controls: ControlsSnapshot::default(),
            brightness: BrightnessSnapshot::default(),
            clipboard: ClipboardSnapshot::default(),
            system: SystemSnapshot::default(),
            agents: AgentsSnapshot::default(),
            privacy: PrivacySnapshot::default(),
            spectrum: SpectrumSnapshot::default(),
            weather: WeatherSnapshot::default(),
            dnd: DndStatus::default(),
            notifications: NotificationSnapshot::default(),
            shelf_items: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ClipboardFilterKind {
    #[default]
    All,
    Text,
    Images,
    Pinned,
}

impl ClipboardFilterKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Text => "TEXT",
            Self::Images => "IMG",
            Self::Pinned => "PIN",
        }
    }
}

/// Filters clipboard text entries case-insensitively while preserving original slot indices.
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

// ---------------------------------------------------------------------------
// Bounded opt-in text clipboard buffer
// ---------------------------------------------------------------------------

pub const MAX_CLIPBOARD_ITEMS: usize = 4;
pub const MAX_CLIPBOARD_BYTES: usize = 2048;
pub const MAX_CLIPBOARD_IMAGES: usize = 2;
pub const MAX_CLIPBOARD_IMAGE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default)]
pub struct ClipboardBuffer {
    pub enabled: bool,
    pub images_enabled: bool,
    pub items: VecDeque<String>,
    pub pinned: Vec<String>,
    pub images: VecDeque<(ClipboardImage, Vec<u8>)>,
}

impl ClipboardBuffer {
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.items.clear();
            self.pinned.clear();
            self.images.clear();
        }
    }

    pub fn set_images_enabled(&mut self, enabled: bool) {
        self.images_enabled = enabled;
        if !enabled {
            self.images.clear();
        }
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

    pub fn push_captured_png(&mut self, png_bytes: &[u8]) -> bool {
        if !self.enabled
            || !self.images_enabled
            || png_bytes.is_empty()
            || png_bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES
        {
            return false;
        }
        if self
            .images
            .front()
            .is_some_and(|(_, raw)| raw.as_slice() == png_bytes)
        {
            return false;
        }
        let Some(img) = build_clipboard_image_from_png(png_bytes) else {
            return false;
        };
        self.images.push_front((img, png_bytes.to_vec()));
        self.images.truncate(MAX_CLIPBOARD_IMAGES);
        true
    }

    pub fn image_png(&self, idx: usize) -> Option<&[u8]> {
        self.images.get(idx).map(|(_, raw)| raw.as_slice())
    }

    pub fn delete_image(&mut self, idx: usize) {
        if idx < self.images.len() {
            self.images.remove(idx);
        }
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
        self.images.clear();
    }

    pub fn snapshot(&self) -> ClipboardSnapshot {
        ClipboardSnapshot {
            enabled: self.enabled,
            images_enabled: self.images_enabled,
            items: self.items.iter().cloned().collect(),
            pinned: self.pinned.clone(),
            images: self.images.iter().map(|(img, _)| img.clone()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ClipboardBuffer, MAX_CLIPBOARD_BYTES, MAX_CLIPBOARD_ITEMS, SpectrumSnapshot,
        build_media_art_from_png, encode_rgba_to_png,
    };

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

        let rgba = [76u8, 201, 240, 255].repeat(16);
        let png = encode_rgba_to_png(4, 4, &rgba).unwrap();
        assert!(!buf.push_captured_png(&png));
        buf.set_images_enabled(true);
        assert!(buf.push_captured_png(&png));
        assert!(!buf.push_captured_png(&png));
        assert_eq!(buf.snapshot().images.len(), 1);
        assert_eq!(buf.image_png(0).unwrap(), png.as_slice());

        buf.pin_item(0);
        buf.clear_unpinned();
        assert_eq!(buf.pinned.len(), 1);
        assert!(buf.images.is_empty());
        buf.set_enabled(false);
        assert!(buf.pinned.is_empty());
    }

    #[test]
    fn png_media_art_builder_and_spectrum_synthesis_produce_valid_data() {
        let rgba = [240u8, 90, 40, 255].repeat(64);
        let png = encode_rgba_to_png(8, 8, &rgba).unwrap();
        let art = build_media_art_from_png(&png).unwrap();
        assert_eq!((art.width, art.height), (8, 8));
        assert_ne!(art.accent_rgb, 0);

        let spec = SpectrumSnapshot::synthesize_playing(0.75);
        assert!(spec.active);
        assert!(spec.peak > 0.1);
    }
}
