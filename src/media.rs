use std::collections::HashMap;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::DataReader;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows::core::{Interface, Result};

const PLAYING_STATUS: i32 = 4;
const PAUSED_STATUS: i32 = 5;
const MAX_THUMBNAIL_BYTES: u64 = 4 * 1024 * 1024;
const TARGET_ART_DIM: u32 = 64;
const DEFAULT_ACCENT_RGB: u32 = 0x4CC9F0;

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

impl PlaybackState {
    fn from_status(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> Self {
        Self::from_status_code(status.0)
    }

    pub fn from_status_code(status: i32) -> Self {
        match status {
            PLAYING_STATUS => Self::Playing,
            PAUSED_STATUS => Self::Paused,
            0..=3 => Self::Stopped,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RepeatMode {
    None,
    Track,
    List,
}

impl RepeatMode {
    fn from_winrt(mode: MediaPlaybackAutoRepeatMode) -> Self {
        match mode {
            MediaPlaybackAutoRepeatMode::Track => Self::Track,
            MediaPlaybackAutoRepeatMode::List => Self::List,
            _ => Self::None,
        }
    }

    fn to_winrt(self) -> MediaPlaybackAutoRepeatMode {
        match self {
            Self::None => MediaPlaybackAutoRepeatMode::None,
            Self::Track => MediaPlaybackAutoRepeatMode::Track,
            Self::List => MediaPlaybackAutoRepeatMode::List,
        }
    }
}

pub fn next_repeat_mode(current: Option<RepeatMode>) -> RepeatMode {
    match current.unwrap_or(RepeatMode::None) {
        RepeatMode::None => RepeatMode::List,
        RepeatMode::List => RepeatMode::Track,
        RepeatMode::Track => RepeatMode::None,
    }
}

/// Decoded album artwork thumbnail (top-down PBGRA bytes) and vibrant accent color.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaArt {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub accent_rgb: u32,
}

/// Summary of a live SMTC playback source for the multi-source dock.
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

    fn unavailable() -> Self {
        Self {
            availability: Availability::Unavailable,
            ..Self::no_session()
        }
    }
}

#[derive(Clone, Copy)]
pub enum TransportAction {
    Previous,
    TogglePlayback,
    Next,
    ToggleShuffle,
    CycleRepeat,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ToggleCommand {
    Play,
    Pause,
}

fn toggle_command(playback: PlaybackState) -> ToggleCommand {
    if playback == PlaybackState::Playing {
        ToggleCommand::Pause
    } else {
        ToggleCommand::Play
    }
}

enum WorkerCommand {
    Refresh,
    Transport(TransportAction),
    SeekMs(u64),
    SelectSource(Option<String>),
    Shutdown,
}

struct CachedArt {
    key: String,
    art: Option<Arc<MediaArt>>,
}

struct WorkerState {
    preferred_source: Option<String>,
    art_cache: Option<CachedArt>,
}

pub struct MediaClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<MediaSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl MediaClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(MediaSnapshot::no_session()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);

        let worker = crate::modules::spawn_isolated_worker(
            "media",
            "superior-media",
            notify_hwnd,
            notify_message,
            move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if let Err(error) = initialized.ok() {
                    eprintln!("Could not initialize the media worker COM apartment: {error}");
                    publish_and_notify(
                        &worker_snapshot,
                        MediaSnapshot::unavailable(),
                        notify_hwnd,
                        notify_message,
                    );
                    return;
                }

                let mut state = WorkerState {
                    preferred_source: None,
                    art_cache: None,
                };

                match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .and_then(|operation| operation.get())
                {
                    Ok(manager) => {
                        while let Ok(command) = receiver.recv() {
                            match command {
                                WorkerCommand::Refresh => {
                                    worker_refresh_queued.store(false, Ordering::SeqCst);
                                    publish_and_notify(
                                        &worker_snapshot,
                                        read_snapshot(&manager, &mut state),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                }
                                WorkerCommand::Transport(action) => {
                                    match send_transport(&manager, action, &state.preferred_source)
                                    {
                                        Ok(Some(false)) => {
                                            send_media_key_fallback(action);
                                            publish_and_notify(
                                                &worker_snapshot,
                                                read_snapshot(&manager, &mut state),
                                                notify_hwnd,
                                                notify_message,
                                            );
                                        }
                                        Ok(_) => publish_and_notify(
                                            &worker_snapshot,
                                            read_snapshot(&manager, &mut state),
                                            notify_hwnd,
                                            notify_message,
                                        ),
                                        Err(error) => {
                                            eprintln!("Media transport command failed: {error}");
                                            send_media_key_fallback(action);
                                            publish_and_notify(
                                                &worker_snapshot,
                                                read_snapshot(&manager, &mut state),
                                                notify_hwnd,
                                                notify_message,
                                            );
                                        }
                                    }
                                }
                                WorkerCommand::SeekMs(position_ms) => {
                                    if let Err(error) =
                                        send_seek(&manager, position_ms, &state.preferred_source)
                                    {
                                        eprintln!("Media seek command failed: {error}");
                                    }
                                    publish_and_notify(
                                        &worker_snapshot,
                                        read_snapshot(&manager, &mut state),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                }
                                WorkerCommand::SelectSource(aumid) => {
                                    state.preferred_source = aumid.filter(|s| !s.trim().is_empty());
                                    state.art_cache = None;
                                    publish_and_notify(
                                        &worker_snapshot,
                                        read_snapshot(&manager, &mut state),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                }
                                WorkerCommand::Shutdown => break,
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("Could not connect to Windows media sessions: {error}");
                        publish_and_notify(
                            &worker_snapshot,
                            MediaSnapshot::unavailable(),
                            notify_hwnd,
                            notify_message,
                        );
                    }
                }

                unsafe { CoUninitialize() };
            },
        );

        (
            Self {
                sender,
                snapshot,
                refresh_queued,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> MediaSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn refresh(&self) {
        if self
            .refresh_queued
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            && self.sender.send(WorkerCommand::Refresh).is_err()
        {
            self.refresh_queued.store(false, Ordering::SeqCst);
            self.mark_unavailable();
        }
    }

    pub fn transport(&self, action: TransportAction) {
        if self.sender.send(WorkerCommand::Transport(action)).is_err() {
            self.mark_unavailable();
        }
    }

    /// Requests seeking the active media session to `position_ms` from track start.
    pub fn seek_ms(&self, position_ms: u64) {
        if self
            .sender
            .send(WorkerCommand::SeekMs(position_ms))
            .is_err()
        {
            self.mark_unavailable();
        }
    }

    /// Locks playback display and controls to a specific source AUMID, or `None` for Auto.
    pub fn select_source(&self, aumid: Option<String>) {
        if self
            .sender
            .send(WorkerCommand::SelectSource(aumid))
            .is_err()
        {
            self.mark_unavailable();
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }

    fn mark_unavailable(&self) {
        let _ =
            crate::modules::publish_if_changed(&self.snapshot, MediaSnapshot::unavailable(), 0, 0);
    }
}

/// Returns current UTC time in Windows 100-nanosecond FILETIME ticks.
pub fn current_windows_ticks() -> i64 {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as i64)
}

/// Computes live track position in milliseconds, advancing smoothly while playing.
pub fn interpolated_position_ms(snapshot: &MediaSnapshot, now_ticks: i64) -> u64 {
    if snapshot.playback == PlaybackState::Playing
        && snapshot.duration_ms > 0
        && snapshot.last_updated_ticks > 0
        && now_ticks > snapshot.last_updated_ticks
    {
        let elapsed_ms = ((now_ticks - snapshot.last_updated_ticks) / 10_000).clamp(0, 86_400_000);
        return snapshot
            .position_ms
            .saturating_add(elapsed_ms as u64)
            .min(snapshot.duration_ms);
    }
    if snapshot.duration_ms > 0 {
        snapshot.position_ms.min(snapshot.duration_ms)
    } else {
        snapshot.position_ms
    }
}

/// Computes `0.0..=1.0` normalized scrubber fraction.
pub fn timeline_fraction(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 0.0;
    }
    (position_ms.min(duration_ms) as f32 / duration_ms as f32).clamp(0.0, 1.0)
}

/// Formats millisecond durations as `m:ss` or `h:mm:ss`.
pub fn format_duration_ms(ms: u64) -> String {
    let total_sec = ms / 1000;
    let hours = total_sec / 3600;
    let mins = (total_sec % 3600) / 60;
    let secs = total_sec % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins}:{secs:02}")
    }
}

/// Maps a Windows AUMID / executable id into a compact human-readable label.
pub fn source_display_name(aumid: &str) -> String {
    let lower = aumid.to_ascii_lowercase();
    let known = [
        ("spotify", "Spotify"),
        ("msedge", "Edge"),
        ("chrome", "Chrome"),
        ("brave", "Brave"),
        ("firefox", "Firefox"),
        ("vivaldi", "Vivaldi"),
        ("opera", "Opera"),
        ("arc", "Arc"),
        ("zen", "Zen"),
        ("vlc", "VLC"),
        ("foobar", "foobar2000"),
        ("zunemusic", "Media Player"),
        ("microsoft.music", "Media Player"),
        ("applemusic", "Apple Music"),
        ("itunes", "iTunes"),
        ("tidal", "TIDAL"),
        ("musicbee", "MusicBee"),
        ("cider", "Cider"),
        ("aimp", "AIMP"),
        ("potplayer", "PotPlayer"),
        ("mpv", "mpv"),
        ("discord", "Discord"),
        ("youtube", "YouTube"),
        ("plex", "Plex"),
    ];
    for (needle, label) in known {
        if lower.contains(needle) {
            return label.to_string();
        }
    }

    let head = aumid.split('!').next().unwrap_or(aumid);
    let tail = head
        .rsplit(['\\', '/', '.'])
        .find(|part| !part.is_empty() && !part.eq_ignore_ascii_case("exe"));
    let raw = tail.unwrap_or(head).trim();
    if raw.is_empty() {
        "Media".to_string()
    } else if looks_like_opaque_app_id(raw) {
        "Web App".to_string()
    } else {
        raw.chars().take(16).collect()
    }
}

fn looks_like_opaque_app_id(raw: &str) -> bool {
    let len = raw.len();
    if len < 10 {
        return false;
    }
    let all_upper_or_digit = raw
        .bytes()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
    if all_upper_or_digit && raw.bytes().any(|b| b.is_ascii_digit()) {
        return true;
    }
    // Windows Store / Chromium generated 12+ char alphanumeric IDs with mixed hex/base32 tokens
    let alnum = raw.bytes().all(|b| b.is_ascii_alphanumeric());
    let digits = raw.bytes().filter(|b| b.is_ascii_digit()).count();
    let uppers = raw.bytes().filter(|b| b.is_ascii_uppercase()).count();
    (all_upper_or_digit && len >= 12) || (alnum && len >= 14 && (digits >= 4 || uppers >= 8))
}

/// Samples a vibrant dominant `0xRRGGBB` accent color from top-down PBGRA pixel bytes.
pub fn sample_dominant_color(pbgra: &[u8], fallback_rgb: u32) -> u32 {
    if pbgra.len() < 4 {
        return fallback_rgb;
    }

    // Quantize into 12-bit RGB buckets (4 bits per channel) scored by chroma + luma.
    let mut bins: HashMap<u16, (f32, f32, f32, f32)> = HashMap::new();
    for px in pbgra.as_chunks::<4>().0 {
        let a = px[3];
        if a < 96 {
            continue;
        }
        // Un-premultiply roughly when alpha < 255
        let scale = if a < 255 { 255.0 / a as f32 } else { 1.0 };
        let b = (px[0] as f32 * scale).clamp(0.0, 255.0);
        let g = (px[1] as f32 * scale).clamp(0.0, 255.0);
        let r = (px[2] as f32 * scale).clamp(0.0, 255.0);

        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let chroma = (max_c - min_c) / 255.0;
        let luma = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;

        // Downweight pure black/white and nearly neutral pixels
        if luma < 0.08 || luma > 0.94 {
            continue;
        }
        let weight = if chroma >= 0.14 {
            0.25 + chroma * 2.5
        } else {
            0.05
        };

        let key = (((r as u16) >> 4) << 8) | (((g as u16) >> 4) << 4) | ((b as u16) >> 4);
        let entry = bins.entry(key).or_insert((0.0, 0.0, 0.0, 0.0));
        entry.0 += r * weight;
        entry.1 += g * weight;
        entry.2 += b * weight;
        entry.3 += weight;
    }

    let Some((_, (sum_r, sum_g, sum_b, total_w))) =
        bins.into_iter().max_by(|a, b| a.1.3.total_cmp(&b.1.3))
    else {
        return fallback_rgb;
    };
    if total_w <= 0.1 {
        return fallback_rgb;
    }

    let r = (sum_r / total_w).round().clamp(0.0, 255.0) as u32;
    let g = (sum_g / total_w).round().clamp(0.0, 255.0) as u32;
    let b = (sum_b / total_w).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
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

fn publish_and_notify(
    snapshot: &Mutex<MediaSnapshot>,
    next: MediaSnapshot,
    notify_hwnd: isize,
    notify_message: u32,
) {
    crate::modules::publish_if_changed(snapshot, next, notify_hwnd, notify_message);
}

fn pick_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_source: &Option<String>,
) -> (
    Option<GlobalSystemMediaTransportControlsSession>,
    Vec<MediaSourceEntry>,
) {
    let mut entries = Vec::new();
    let mut sessions = Vec::new();
    let mut seen_ids = Vec::new();

    if let Ok(list) = manager.GetSessions()
        && let Ok(count) = list.Size()
    {
        for idx in 0..count {
            if let Ok(sess) = list.GetAt(idx) {
                let aumid = sess
                    .SourceAppUserModelId()
                    .map(|s| s.to_string_lossy())
                    .unwrap_or_default();
                let playing = playback_state(&sess) == PlaybackState::Playing;
                if !aumid.is_empty() && !seen_ids.contains(&aumid) {
                    seen_ids.push(aumid.clone());
                    entries.push(MediaSourceEntry {
                        label: source_display_name(&aumid),
                        aumid: aumid.clone(),
                        playing,
                    });
                }
                sessions.push((aumid, playing, sess));
            }
        }
    }

    if let Some(pref) = preferred_source
        && let Some((_, _, sess)) = sessions.iter().find(|(id, _, _)| id == pref)
    {
        return (Some(sess.clone()), entries);
    }

    if let Ok(current) = manager.GetCurrentSession() {
        return (Some(current), entries);
    }

    if let Some((_, _, sess)) = sessions.into_iter().next() {
        return (Some(sess), entries);
    }

    (None, entries)
}

fn read_snapshot(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    state: &mut WorkerState,
) -> MediaSnapshot {
    let (session, sources) = pick_session(manager, &state.preferred_source);
    let Some(session) = session else {
        state.art_cache = None;
        return MediaSnapshot::no_session();
    };
    snapshot_for_session(&session, sources, state)
}

fn snapshot_for_session(
    session: &GlobalSystemMediaTransportControlsSession,
    sources: Vec<MediaSourceEntry>,
    state: &mut WorkerState,
) -> MediaSnapshot {
    let source_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let source_label = source_display_name(&source_id);
    let playback = playback_state(session);
    let (shuffle, repeat_mode) = read_playback_modes(session);
    let (position_ms, duration_ms, last_updated_ticks) = read_timeline(session);

    let properties = match session
        .TryGetMediaPropertiesAsync()
        .and_then(|operation| operation.get())
    {
        Ok(properties) => properties,
        Err(error) => {
            eprintln!("Could not read current media metadata: {error}");
            return MediaSnapshot {
                availability: Availability::Ready,
                playback,
                title: String::new(),
                artist: String::new(),
                album_title: String::new(),
                source_id,
                source_label,
                position_ms,
                duration_ms,
                last_updated_ticks,
                shuffle,
                repeat_mode,
                art: None,
                sources,
            };
        }
    };

    let title = properties
        .Title()
        .map(|title| title.to_string_lossy())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|artist| artist.to_string_lossy())
        .unwrap_or_default();
    let artist = if artist.is_empty() {
        properties
            .AlbumArtist()
            .map(|artist| artist.to_string_lossy())
            .unwrap_or_default()
    } else {
        artist
    };
    let album_title = properties
        .AlbumTitle()
        .map(|album| album.to_string_lossy())
        .unwrap_or_default();

    let cache_key = format!("{source_id}\n{title}\n{artist}\n{album_title}");
    let art = match state.art_cache.as_ref() {
        Some(cached) if cached.key == cache_key => cached.art.clone(),
        _ => {
            let decoded = properties
                .Thumbnail()
                .ok()
                .and_then(|thumb_ref| decode_thumbnail_art(&thumb_ref))
                .map(Arc::new);
            state.art_cache = Some(CachedArt {
                key: cache_key,
                art: decoded.clone(),
            });
            decoded
        }
    };

    MediaSnapshot {
        availability: Availability::Ready,
        playback,
        title,
        artist,
        album_title,
        source_id,
        source_label,
        position_ms,
        duration_ms,
        last_updated_ticks,
        shuffle,
        repeat_mode,
        art,
        sources,
    }
}

fn read_timeline(session: &GlobalSystemMediaTransportControlsSession) -> (u64, u64, i64) {
    let Ok(tl) = session.GetTimelineProperties() else {
        return (0, 0, 0);
    };
    let start_ticks = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
    let end_ticks = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
    let pos_ticks = tl.Position().map(|t| t.Duration).unwrap_or(0);
    let updated_ticks = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);

    let duration_ms = ((end_ticks - start_ticks).max(0) / 10_000) as u64;
    let position_ms = ((pos_ticks - start_ticks).max(0) / 10_000) as u64;
    (
        position_ms.min(duration_ms.max(position_ms)),
        duration_ms,
        updated_ticks,
    )
}

fn decode_thumbnail_art(
    thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<MediaArt> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_THUMBNAIL_BYTES {
        return None;
    }

    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 {
        return None;
    }
    let mut encoded = vec![0u8; loaded];
    reader.ReadBytes(&mut encoded).ok()?;

    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wic_stream = factory.CreateStream().ok()?;
        wic_stream.InitializeFromMemory(&encoded).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(
                &wic_stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        let (target_w, target_h, source): (u32, u32, IWICBitmapSource) =
            if src_w > TARGET_ART_DIM || src_h > TARGET_ART_DIM {
                let scale = (TARGET_ART_DIM as f32 / src_w as f32)
                    .min(TARGET_ART_DIM as f32 / src_h as f32);
                let w = ((src_w as f32 * scale).round() as u32).max(1);
                let h = ((src_h as f32 * scale).round() as u32).max(1);
                let scaler = factory.CreateBitmapScaler().ok()?;
                scaler
                    .Initialize(&frame, w, h, WICBitmapInterpolationModeFant)
                    .ok()?;
                (w, h, scaler.cast().ok()?)
            } else {
                (src_w, src_h, frame.cast().ok()?)
            };

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &source,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeMedianCut,
            )
            .ok()?;

        let stride = target_w.checked_mul(4)?;
        let len = (stride as usize).checked_mul(target_h as usize)?;
        let mut bgra = vec![0u8; len];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;

        let accent_rgb = sample_dominant_color(&bgra, DEFAULT_ACCENT_RGB);
        Some(MediaArt {
            width: target_w,
            height: target_h,
            bgra,
            accent_rgb,
        })
    }
}

fn playback_state(session: &GlobalSystemMediaTransportControlsSession) -> PlaybackState {
    session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(PlaybackState::from_status)
        .unwrap_or(PlaybackState::Unknown)
}

fn read_playback_modes(
    session: &GlobalSystemMediaTransportControlsSession,
) -> (Option<bool>, Option<RepeatMode>) {
    let Ok(info) = session.GetPlaybackInfo() else {
        return (None, None);
    };
    let shuffle = info.IsShuffleActive().ok().and_then(|r| r.Value().ok());
    let repeat_mode = info
        .AutoRepeatMode()
        .ok()
        .and_then(|r| r.Value().ok())
        .map(RepeatMode::from_winrt);
    (shuffle, repeat_mode)
}

fn send_transport(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    action: TransportAction,
    preferred_source: &Option<String>,
) -> Result<Option<bool>> {
    let (Some(session), _) = pick_session(manager, preferred_source) else {
        send_media_key_fallback(action);
        return Ok(None);
    };
    let operation = match action {
        TransportAction::Previous => session.TrySkipPreviousAsync()?,
        TransportAction::Next => session.TrySkipNextAsync()?,
        TransportAction::TogglePlayback => match toggle_command(playback_state(&session)) {
            ToggleCommand::Pause => session.TryPauseAsync()?,
            ToggleCommand::Play => session.TryPlayAsync()?,
        },
        TransportAction::ToggleShuffle => {
            let (cur, _) = read_playback_modes(&session);
            session.TryChangeShuffleActiveAsync(!cur.unwrap_or(false))?
        }
        TransportAction::CycleRepeat => {
            let (_, cur) = read_playback_modes(&session);
            session.TryChangeAutoRepeatModeAsync(next_repeat_mode(cur).to_winrt())?
        }
    };
    operation.get().map(Some)
}

fn send_media_key_fallback(action: TransportAction) {
    let vk: VIRTUAL_KEY = match action {
        TransportAction::Previous => VK_MEDIA_PREV_TRACK,
        TransportAction::TogglePlayback => VK_MEDIA_PLAY_PAUSE,
        TransportAction::Next => VK_MEDIA_NEXT_TRACK,
        TransportAction::ToggleShuffle | TransportAction::CycleRepeat => return,
    };
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn send_seek(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    position_ms: u64,
    preferred_source: &Option<String>,
) -> Result<Option<bool>> {
    let (Some(session), _) = pick_session(manager, preferred_source) else {
        return Ok(None);
    };
    let start_ticks = session
        .GetTimelineProperties()
        .and_then(|tl| tl.StartTime())
        .map(|t| t.Duration)
        .unwrap_or(0);
    let requested_ticks = start_ticks.saturating_add((position_ms as i64).saturating_mul(10_000));
    session
        .TryChangePlaybackPositionAsync(requested_ticks)?
        .get()
        .map(Some)
}

#[cfg(test)]
mod tests {
    use super::{
        Availability, MediaSnapshot, PlaybackState, ToggleCommand, ensure_contrast_against_bg,
        format_duration_ms, interpolated_position_ms, relative_luminance, sample_dominant_color,
        source_display_name, timeline_fraction, toggle_command,
    };

    #[test]
    fn playback_status_codes_map_to_safe_ui_states() {
        assert_eq!(PlaybackState::from_status_code(4), PlaybackState::Playing);
        assert_eq!(PlaybackState::from_status_code(5), PlaybackState::Paused);
        assert_eq!(PlaybackState::from_status_code(3), PlaybackState::Stopped);
        assert_eq!(PlaybackState::from_status_code(99), PlaybackState::Unknown);
    }

    #[test]
    fn no_session_has_explicit_empty_metadata() {
        let snapshot = MediaSnapshot::no_session();
        assert_eq!(snapshot.availability, Availability::NoSession);
        assert_eq!(snapshot.playback, PlaybackState::Unknown);
        assert_eq!(snapshot.shuffle, None);
        assert_eq!(snapshot.repeat_mode, None);
        assert!(snapshot.title.is_empty());
        assert!(snapshot.artist.is_empty());
        assert!(snapshot.sources.is_empty());
        assert!(snapshot.art.is_none());
        assert_eq!(super::next_repeat_mode(None), super::RepeatMode::List);
        assert_eq!(
            super::next_repeat_mode(Some(super::RepeatMode::List)),
            super::RepeatMode::Track
        );
        assert_eq!(
            super::next_repeat_mode(Some(super::RepeatMode::Track)),
            super::RepeatMode::None
        );
    }

    #[test]
    fn unavailable_provider_does_not_masquerade_as_a_session() {
        let snapshot = MediaSnapshot::unavailable();
        assert_eq!(snapshot.availability, Availability::Unavailable);
        assert!(snapshot.title.is_empty());
        assert!(snapshot.artist.is_empty());
    }

    #[test]
    fn toggle_command_pauses_only_a_playing_session() {
        assert_eq!(toggle_command(PlaybackState::Playing), ToggleCommand::Pause);
        assert_eq!(toggle_command(PlaybackState::Paused), ToggleCommand::Play);
        assert_eq!(toggle_command(PlaybackState::Unknown), ToggleCommand::Play);
    }

    #[test]
    fn timeline_interpolates_when_playing_and_clamps_to_duration() {
        let mut snap = MediaSnapshot::no_session();
        snap.availability = Availability::Ready;
        snap.playback = PlaybackState::Playing;
        snap.position_ms = 10_000;
        snap.duration_ms = 30_000;
        snap.last_updated_ticks = 1_000_000_000;

        assert_eq!(
            interpolated_position_ms(&snap, 1_000_000_000 + 5_000 * 10_000),
            15_000
        );
        assert_eq!(
            interpolated_position_ms(&snap, 1_000_000_000 + 50_000 * 10_000),
            30_000
        );

        snap.playback = PlaybackState::Paused;
        assert_eq!(
            interpolated_position_ms(&snap, 1_000_000_000 + 5_000 * 10_000),
            10_000
        );
        assert_eq!(timeline_fraction(15_000, 30_000), 0.5);
        assert_eq!(timeline_fraction(15_000, 0), 0.0);
        assert_eq!(format_duration_ms(125_000), "2:05");
        assert_eq!(format_duration_ms(3_665_000), "1:01:05");
    }

    #[test]
    fn source_display_name_maps_known_and_custom_aumids() {
        assert_eq!(
            source_display_name("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"),
            "Spotify"
        );
        assert_eq!(source_display_name("msedge.exe"), "Edge");
        assert_eq!(source_display_name("CustomPlayer.exe"), "CustomPlayer");
        assert_eq!(source_display_name("CWPAFOGOPCPKV6U6"), "Web App");
        assert_eq!(source_display_name("CWPAFOGOPCPKV6U6!App"), "Web App");
    }

    #[test]
    fn dominant_color_prefers_vivid_pixels_and_enforces_contrast() {
        // 3 dark gray pixels + 2 vivid cyan-ish pixels [B, G, R, A]
        let pixels = [
            20, 20, 20, 255, // gray
            22, 22, 22, 255, // gray
            24, 24, 24, 255, // gray
            240, 200, 60, 255, // vivid cyan-blue (#3CC8F0)
            242, 202, 62, 255,
        ];
        let dominant = sample_dominant_color(&pixels, 0x4CC9F0);
        assert_eq!(dominant & 0xF0F0F0, 0x30C0F0);

        let dark_adj = ensure_contrast_against_bg(0x181840, 0x0A0A0D);
        let dark_lum = relative_luminance(dark_adj);
        let bg_dark_lum = relative_luminance(0x0A0A0D);
        assert!((dark_lum + 0.05) / (bg_dark_lum + 0.05) >= 3.2);

        let light_adj = ensure_contrast_against_bg(0xE0F0F8, 0xF5F6F8);
        let light_lum = relative_luminance(light_adj);
        let bg_light_lum = relative_luminance(0xF5F6F8);
        assert!((bg_light_lum + 0.05) / (light_lum + 0.05) >= 3.2);
    }
}
