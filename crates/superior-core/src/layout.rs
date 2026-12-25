use crate::i18n;
use crate::models::{Availability, ExpandedSnapshots, MediaSnapshot, ensure_contrast_against_bg};
use crate::settings::{
    AccentMode, AnimatedBackground, AnimationStyle, CollapsedPillMode, Settings,
};
use crate::theme::Theme;
use crate::weather::WeatherStatus;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub const SHADOW_PAD: i32 = 12;
pub const COLLAPSED_WIDTH: i32 = 204;
pub const EXPANDED_WIDTH: i32 = 496;
pub const COLLAPSED_HEIGHT: i32 = 42;
pub const EXPANDED_HEIGHT: i32 = 304;
pub const SLIM_COLLAPSED_WIDTH: i32 = 144;
pub const SLIM_COLLAPSED_HEIGHT: i32 = 30;
pub const GAME_HUD_WIDTH: i32 = 272;
pub const GAME_HUD_HEIGHT: i32 = 42;
pub const NOTIFICATION_PILL_WIDTH: i32 = 304;

pub const TAB_MEDIA: u32 = 0;
pub const TAB_VOLUME: u32 = 1;
pub const TAB_CLIPBOARD: u32 = 2;
pub const TAB_TIMER: u32 = 3;
pub const TAB_SYSTEM: u32 = 4;
pub const TAB_PLAN: u32 = 5;
pub const TAB_SHELF: u32 = 6;
pub const TAB_TOOLS: u32 = 7;
pub const TAB_SETTINGS: u32 = 8;
pub const TAB_COUNT: i32 = 9;

pub const TIMER_MODE_COUNTDOWN: u32 = 0;
pub const TIMER_MODE_STOPWATCH: u32 = 1;
pub const TIMER_MODE_POMODORO: u32 = 2;
pub const TIMER_MODE_WATER: u32 = 3;

pub const PLAN_PAGE_CALENDAR: u32 = 0;
pub const PLAN_PAGE_TASKS: u32 = 1;
pub const PLAN_PAGE_NOTES: u32 = 2;

pub const TOOL_COLOR: u32 = 0;
pub const TOOL_SHOT_OCR: u32 = 1;
pub const TOOL_QR: u32 = 2;

pub const STYLE_PAGE_COLORS: u32 = 0;
pub const STYLE_PAGE_OPTIONS: u32 = 1;
pub const STYLE_PAGE_PREFS: u32 = 2;
pub const STYLE_PAGE_SHELL: u32 = 3;

pub const WEATHER_PRESET_CITIES: &[&str] = &[
    "Seattle", "New York", "London", "Tokyo", "Berlin", "Paris", "Delhi", "Sydney",
];

pub const THEME_GRID_COLS: i32 = 3;
pub const THEME_CARD_W: i32 = 144;
pub const THEME_CARD_H: i32 = 34;
pub const THEME_CARD_GAP_X: i32 = 6;
pub const THEME_CARD_STRIDE_X: i32 = THEME_CARD_W + THEME_CARD_GAP_X;
pub const THEME_CARD_GAP_Y: i32 = 6;
pub const THEME_CARD_STRIDE_Y: i32 = THEME_CARD_H + THEME_CARD_GAP_Y;
pub const THEME_VIEWPORT_TOP: i32 = 126;
pub const THEME_VIEWPORT_BOTTOM: i32 = 240;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ButtonRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ButtonRect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

pub const HEADER_THEME_BUTTON: ButtonRect = ButtonRect::new(20, 12, 30, 28);
pub const HEADER_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(56, 12, 30, 28);
pub const HEADER_GAP_BUTTON: ButtonRect = ButtonRect::new(318, 12, 28, 28);
pub const HEADER_SIZE_BUTTON: ButtonRect = ButtonRect::new(352, 12, 28, 28);
pub const PIN_BUTTON: ButtonRect = ButtonRect::new(386, 12, 28, 28);
pub const HIDE_BUTTON: ButtonRect = ButtonRect::new(420, 12, 28, 28);
pub const QUIT_BUTTON: ButtonRect = ButtonRect::new(454, 12, 28, 28);
pub const ONBOARDING_GOT_IT_BUTTON: ButtonRect = ButtonRect::new(408, 266, 68, 24);
pub const MEDIA_AUTO_BUTTON: ButtonRect = ButtonRect::new(96, 92, 56, 26);
pub const MEDIA_LYRICS_BUTTON: ButtonRect = ButtonRect::new(394, 92, 82, 26);
pub const MEDIA_LYR_BACK_BUTTON: ButtonRect = ButtonRect::new(20, 92, 74, 26);
pub const MEDIA_LYR_ENABLE_BUTTON: ButtonRect = ButtonRect::new(100, 92, 118, 26);
pub const MEDIA_LYR_OFFSET_DOWN_BUTTON: ButtonRect = ButtonRect::new(224, 92, 54, 26);
pub const MEDIA_LYR_OFFSET_UP_BUTTON: ButtonRect = ButtonRect::new(362, 92, 54, 26);
pub const MEDIA_LYR_REFRESH_BUTTON: ButtonRect = ButtonRect::new(422, 92, 54, 26);
pub const MEDIA_LYR_SCROLL_UP_BUTTON: ButtonRect = ButtonRect::new(442, 148, 26, 22);
pub const MEDIA_LYR_SCROLL_DOWN_BUTTON: ButtonRect = ButtonRect::new(442, 222, 26, 22);

pub const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 126, 24);
pub const CLIP_IMAGES_BUTTON: ButtonRect = ButtonRect::new(152, 92, 122, 24);
pub const CLIP_SEARCH_BOX: ButtonRect = ButtonRect::new(280, 92, 154, 24);
pub const CLIP_SEARCH_CLEAR_BUTTON: ButtonRect = ButtonRect::new(412, 92, 22, 24);
pub const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 24);
pub const CLIP_FILTER_ALL_BUTTON: ButtonRect = ButtonRect::new(20, 120, 62, 20);
pub const CLIP_FILTER_TEXT_BUTTON: ButtonRect = ButtonRect::new(88, 120, 62, 20);
pub const CLIP_FILTER_IMAGES_BUTTON: ButtonRect = ButtonRect::new(156, 120, 62, 20);
pub const CLIP_FILTER_PINNED_BUTTON: ButtonRect = ButtonRect::new(224, 120, 62, 20);

pub const WATER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(20, 166, 144, 30);
pub const WATER_INTERVAL_BUTTON: ButtonRect = ButtonRect::new(176, 166, 144, 30);
pub const WATER_RESET_BUTTON: ButtonRect = ButtonRect::new(332, 166, 144, 30);
pub const WATER_PRIMARY_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 38);
pub const WATER_SNOOZE_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 38);

pub const SHELF_ADD_FILE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 134, 30);
pub const SHELF_ADD_APP_BUTTON: ButtonRect = ButtonRect::new(160, 92, 128, 30);
pub const SHELF_PASTE_BUTTON: ButtonRect = ButtonRect::new(294, 92, 140, 30);
pub const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 30);

pub const PLAN_CALENDAR_BUTTON: ButtonRect = ButtonRect::new(20, 88, 146, 24);
pub const PLAN_TASKS_BUTTON: ButtonRect = ButtonRect::new(175, 88, 146, 24);
pub const PLAN_NOTES_BUTTON: ButtonRect = ButtonRect::new(330, 88, 146, 24);
pub const CAL_PREV_BUTTON: ButtonRect = ButtonRect::new(20, 122, 28, 20);
pub const CAL_NEXT_BUTTON: ButtonRect = ButtonRect::new(198, 122, 28, 20);
pub const PLAN_WEATHER_UNIT_BUTTON: ButtonRect = ButtonRect::new(438, 122, 34, 20);
pub const PLAN_WEATHER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(248, 184, 220, 26);
pub const PLAN_WEATHER_CITY_BUTTON: ButtonRect = ButtonRect::new(248, 222, 178, 24);
pub const PLAN_WEATHER_REFRESH_BUTTON: ButtonRect = ButtonRect::new(432, 222, 36, 24);
pub const PLAN_SUMMARY_TASKS_BUTTON: ButtonRect = ButtonRect::new(248, 254, 220, 24);
pub const TASK_INPUT_BOX: ButtonRect = ButtonRect::new(20, 118, 212, 24);
pub const TASK_DUE_PRESET_BUTTON: ButtonRect = ButtonRect::new(238, 118, 94, 24);
pub const TASK_ADD_SAVE_BUTTON: ButtonRect = ButtonRect::new(338, 118, 66, 24);
pub const TASK_CLEAR_DONE_BUTTON: ButtonRect = ButtonRect::new(410, 118, 66, 24);
pub const PLAN_POPOUT_EDITOR_BUTTON: ButtonRect = ButtonRect::new(340, 264, 136, 22);
pub const NOTE_NEW_BUTTON: ButtonRect = ButtonRect::new(20, 264, 68, 22);
pub const NOTE_DEL_BUTTON: ButtonRect = ButtonRect::new(92, 264, 68, 22);
pub const NOTE_EDITOR_BOX: ButtonRect = ButtonRect::new(168, 118, 308, 140);

pub const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(20, 92, 108, 26);
pub const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(136, 92, 108, 26);
pub const STYLE_PREFS_BUTTON: ButtonRect = ButtonRect::new(252, 92, 108, 26);
pub const STYLE_SHELL_BUTTON: ButtonRect = ButtonRect::new(368, 92, 108, 26);
pub const STYLE_ACCENT_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 248, 108, 28);
pub const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(136, 248, 108, 28);
pub const STYLE_BACKDROP_BUTTON: ButtonRect = ButtonRect::new(252, 248, 108, 28);
pub const STYLE_ANIM_BUTTON: ButtonRect = ButtonRect::new(368, 248, 108, 28);

pub const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(20, 130, 146, 28);
pub const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(175, 130, 146, 28);
pub const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(330, 130, 146, 28);
pub const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(20, 166, 146, 28);
pub const STYLE_SPECTRUM_BUTTON: ButtonRect = ButtonRect::new(175, 166, 146, 28);
pub const STYLE_GAME_HUD_BUTTON: ButtonRect = ButtonRect::new(330, 166, 146, 28);
pub const STYLE_DND_BUTTON: ButtonRect = ButtonRect::new(20, 202, 146, 28);
pub const STYLE_WEATHER_BUTTON: ButtonRect = ButtonRect::new(175, 202, 146, 28);
pub const STYLE_LYRICS_BUTTON: ButtonRect = ButtonRect::new(330, 202, 146, 28);
pub const STYLE_WATER_BUTTON: ButtonRect = ButtonRect::new(20, 238, 146, 28);
pub const STYLE_AGENTS_BUTTON: ButtonRect = ButtonRect::new(175, 238, 146, 28);

pub const PREFS_MOTION_BUTTON: ButtonRect = ButtonRect::new(20, 134, 222, 28);
pub const PREFS_CLICK_THROUGH_BUTTON: ButtonRect = ButtonRect::new(254, 134, 222, 28);
pub const PREFS_FOLLOW_BUTTON: ButtonRect = ButtonRect::new(20, 170, 222, 28);
pub const PREFS_LANG_BUTTON: ButtonRect = ButtonRect::new(254, 170, 222, 28);
pub const PREFS_SHELF_PERSIST_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
pub const PREFS_ANIMATED_BG_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
pub const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(20, 242, 107, 28);
pub const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(135, 242, 107, 28);
pub const PREFS_WEEKDAY_BUTTON: ButtonRect = ButtonRect::new(254, 242, 107, 28);
pub const PREFS_CLOCK_24H_BUTTON: ButtonRect = ButtonRect::new(369, 242, 107, 28);

pub const SHELL_TOP_GAP_BUTTON: ButtonRect = ButtonRect::new(340, 130, 136, 26);
pub const SHELL_EDGE_BUTTON: ButtonRect = ButtonRect::new(20, 166, 146, 28);
pub const SHELL_HOVER_BUTTON: ButtonRect = ButtonRect::new(175, 166, 146, 28);
pub const SHELL_SLIM_MAX_BUTTON: ButtonRect = ButtonRect::new(330, 166, 146, 28);
pub const SHELL_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 202, 146, 28);
pub const SHELL_FOCUS_BUTTON: ButtonRect = ButtonRect::new(175, 202, 146, 28);
pub const SHELL_NOTIF_BUTTON: ButtonRect = ButtonRect::new(330, 202, 146, 28);
pub const SHELL_HIDE_NOW_BUTTON: ButtonRect = ButtonRect::new(20, 240, 146, 28);
pub const SHELL_REMOVE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(175, 240, 146, 28);
pub const SHELL_QUIT_NOW_BUTTON: ButtonRect = ButtonRect::new(330, 240, 146, 28);

pub fn scale_for_dpi(value: i32, dpi: u32) -> i32 {
    ((value as f32) * (dpi.max(96) as f32 / 96.0)).round() as i32
}

pub fn effective_dpi(base_dpi: u32, scale_percent: u32) -> u32 {
    let clamped_scale = scale_percent.clamp(70, 150) as f32 / 100.0;
    ((base_dpi.max(96) as f32) * clamped_scale)
        .round()
        .max(72.0) as u32
}

pub fn adaptive_frame_interval_ms(monitor_hz: u32, target_fps: u32) -> u32 {
    let fps = target_fps.clamp(15, 240).min(monitor_hz.max(30));
    (1000 / fps).max(4)
}

#[derive(Clone, Copy, Debug)]
pub struct SpringValue {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
}

impl SpringValue {
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    pub fn is_settling(self) -> bool {
        (self.value - self.target).abs() >= 0.02 || self.velocity.abs() >= 0.15
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn step(&mut self, dt_sec: f32, stiffness: f32, damping: f32) -> bool {
        let mut remaining = dt_sec.clamp(0.0005, 0.04);
        let max_step = 0.002_f32;
        while remaining > 0.0 {
            let dt = remaining.min(max_step);
            let disp = self.value - self.target;
            let accel = -stiffness * disp - damping * self.velocity;
            self.velocity += accel * dt;
            self.value += self.velocity * dt;
            remaining -= dt;
        }
        if (self.value - self.target).abs() < 0.02 && self.velocity.abs() < 0.15 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

pub struct SpringRig {
    pub width: SpringValue,
    pub height: SpringValue,
    pub expand_mix: SpringValue,
    pub hover_glow: SpringValue,
    pub tab_pill_slot: SpringValue,
    pub tab_slide_px: SpringValue,
    pub last_tick: Instant,
}

impl Default for SpringRig {
    fn default() -> Self {
        Self {
            width: SpringValue::new(COLLAPSED_WIDTH as f32),
            height: SpringValue::new(COLLAPSED_HEIGHT as f32),
            expand_mix: SpringValue::new(0.0),
            hover_glow: SpringValue::new(0.0),
            tab_pill_slot: SpringValue::new(0.0),
            tab_slide_px: SpringValue::new(0.0),
            last_tick: Instant::now(),
        }
    }
}

impl SpringRig {
    pub fn has_hover_glow_settling(&self) -> bool {
        self.hover_glow.is_settling()
    }

    pub fn has_active_transition(&self) -> bool {
        self.width.is_settling()
            || self.height.is_settling()
            || self.expand_mix.is_settling()
            || self.tab_pill_slot.is_settling()
            || self.tab_slide_px.is_settling()
    }

    pub fn step(&mut self, dt_sec: f32, style: AnimationStyle) -> bool {
        let (stiff, damp) = style.spring_params();
        let mut active = false;
        active |= self.width.step(dt_sec, stiff, damp);
        active |= self.height.step(dt_sec, stiff, damp);
        active |= self.expand_mix.step(dt_sec, stiff * 0.98, damp * 1.05);
        active |= self.hover_glow.step(dt_sec, 480.0, 38.0);
        active |= self.tab_pill_slot.step(dt_sec, 500.0, 44.0);
        active |= self.tab_slide_px.step(dt_sec, 540.0, 46.0);
        active
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameDriveMode {
    Drive,
    Heartbeat,
    Stopped,
}

#[derive(Clone, Copy, Debug)]
pub struct FrameDriveInputs {
    pub anim_active: bool,
    pub reduced_motion: bool,
    pub shader_animated: bool,
    pub expanded: bool,
    pub spectrum_ready: bool,
    pub media_playing: bool,
    pub spectrum_enabled: bool,
    pub on_media_tab: bool,
    pub pill_shows_media: bool,
    pub lookup_open: bool,
    pub pointer_over_island: bool,
    pub hover_glow_settling: bool,
    pub transition_running: bool,
    pub animated_background: AnimatedBackground,
}

pub fn visualizer_visible(inputs: FrameDriveInputs) -> bool {
    if !inputs.spectrum_ready
        || !inputs.media_playing
        || !inputs.spectrum_enabled
        || inputs.lookup_open
    {
        return false;
    }
    if inputs.expanded {
        inputs.on_media_tab
    } else {
        inputs.pill_shows_media
    }
}

/// Caps collapsed passive visualizer rendering at 30 fps while preserving `configured_target_fps`
/// for open/hover/spring transitions so idle media playback uses half the GPU/CPU work.
pub fn effective_drive_target_fps(inputs: FrameDriveInputs, configured_target_fps: u32) -> u32 {
    if !inputs.anim_active
        && !inputs.transition_running
        && !inputs.hover_glow_settling
        && !inputs.expanded
        && !inputs.pointer_over_island
        && !inputs.lookup_open
        && visualizer_visible(inputs)
    {
        configured_target_fps.min(30)
    } else {
        configured_target_fps
    }
}

pub fn decide_frame_drive(inputs: FrameDriveInputs) -> FrameDriveMode {
    if inputs.anim_active || inputs.transition_running || inputs.hover_glow_settling {
        return FrameDriveMode::Drive;
    }
    if visualizer_visible(inputs) {
        return FrameDriveMode::Drive;
    }
    if inputs.reduced_motion || !inputs.shader_animated {
        return FrameDriveMode::Stopped;
    }
    match inputs.animated_background {
        AnimatedBackground::Always => FrameDriveMode::Drive,
        AnimatedBackground::Off => FrameDriveMode::Stopped,
        AnimatedBackground::ActiveOnly => {
            if inputs.expanded || inputs.pointer_over_island {
                FrameDriveMode::Drive
            } else {
                FrameDriveMode::Heartbeat
            }
        }
    }
}

pub fn effective_pill_mode(settings: &Settings) -> CollapsedPillMode {
    if settings.game_overlay_enabled {
        CollapsedPillMode::Telemetry
    } else {
        settings.pill_mode
    }
}

pub fn compute_idle_width_dip(
    settings: &Settings,
    weather: &crate::weather::WeatherSnapshot,
    dnd_active: bool,
) -> i32 {
    match effective_pill_mode(settings) {
        CollapsedPillMode::Telemetry => GAME_HUD_WIDTH,
        CollapsedPillMode::NetSpeed => 244,
        CollapsedPillMode::Weather => {
            if settings.weather_enabled && weather.status == WeatherStatus::Ready {
                246
            } else {
                224
            }
        }
        CollapsedPillMode::Battery => COLLAPSED_WIDTH,
        CollapsedPillMode::ClockMedia => {
            if (settings.weather_enabled && weather.status == WeatherStatus::Ready) || dnd_active {
                252
            } else {
                COLLAPSED_WIDTH
            }
        }
    }
}

pub fn active_collapsed_dims_from_snaps(
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    slim_maximized: bool,
) -> (i32, i32) {
    if settings.slim_on_maximized && slim_maximized {
        return (SLIM_COLLAPSED_WIDTH, SLIM_COLLAPSED_HEIGHT);
    }
    if snaps.notifications.active_banner.is_some() {
        return (NOTIFICATION_PILL_WIDTH, COLLAPSED_HEIGHT);
    }
    if effective_pill_mode(settings) == CollapsedPillMode::Telemetry {
        return (GAME_HUD_WIDTH, GAME_HUD_HEIGHT);
    }
    let dnd_active = settings.respect_dnd && snaps.dnd.active;
    (
        compute_idle_width_dip(settings, &snaps.weather, dnd_active),
        COLLAPSED_HEIGHT,
    )
}

pub fn tab_at(x: i32, y: i32) -> Option<u32> {
    if !(44..=78).contains(&y) || x < 20 {
        return None;
    }
    let rel = x - 20;
    let slot = rel / 51;
    let offset = rel % 51;
    if (0..TAB_COUNT).contains(&slot) && offset < 48 {
        Some(slot as u32)
    } else {
        None
    }
}

pub fn max_theme_scroll_px() -> i32 {
    let rows = (Theme::PRESET_NAMES.len() as i32 + THEME_GRID_COLS - 1) / THEME_GRID_COLS;
    let total_h = rows * THEME_CARD_STRIDE_Y - THEME_CARD_GAP_Y;
    let view_h = THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP;
    (total_h - view_h).max(0)
}

pub fn settings_palette_index_at(x: i32, y: i32, scroll_px: i32) -> Option<usize> {
    if !(THEME_VIEWPORT_TOP..=THEME_VIEWPORT_BOTTOM).contains(&y) || x < 20 {
        return None;
    }
    let rel_x = x - 20;
    let col = rel_x / THEME_CARD_STRIDE_X;
    let col_off = rel_x % THEME_CARD_STRIDE_X;
    if col >= THEME_GRID_COLS || col_off >= THEME_CARD_W {
        return None;
    }
    let rel_y = y - THEME_VIEWPORT_TOP + scroll_px.clamp(0, max_theme_scroll_px());
    if rel_y < 0 {
        return None;
    }
    let row = rel_y / THEME_CARD_STRIDE_Y;
    let row_off = rel_y % THEME_CARD_STRIDE_Y;
    if row_off >= THEME_CARD_H {
        return None;
    }
    let idx = (row * THEME_GRID_COLS + col) as usize;
    if idx < Theme::PRESET_NAMES.len() {
        Some(idx)
    } else {
        None
    }
}

pub fn media_title(snapshot: &MediaSnapshot, strings: &i18n::Strings) -> String {
    if !snapshot.title.is_empty() {
        truncate_text(&snapshot.title, 28)
    } else {
        match snapshot.availability {
            Availability::Ready => strings.now_playing.to_owned(),
            Availability::NoSession => strings.no_media.to_owned(),
            Availability::Unavailable => strings.media_unavailable.to_owned(),
        }
    }
}

pub fn truncate_text(value: &str, max_chars: usize) -> String {
    let clean = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = clean.chars().count();
    if count <= max_chars || max_chars <= 3 {
        return clean.chars().take(max_chars).collect();
    }
    let mut out: String = clean.chars().take(max_chars - 3).collect();
    out.push_str("...");
    out
}

pub fn format_timer(seconds: u64) -> String {
    let mins = seconds / 60;
    let secs = seconds % 60;
    format!("{mins:02}:{secs:02}")
}

pub fn format_stopwatch(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

pub fn format_network_rate(bytes_per_second: u64) -> String {
    if bytes_per_second >= 1024 * 1024 {
        format!("{:.1} MB/s", bytes_per_second as f64 / (1024.0 * 1024.0))
    } else if bytes_per_second >= 1024 {
        format!("{:.0} KB/s", bytes_per_second as f64 / 1024.0)
    } else {
        format!("{bytes_per_second} B/s")
    }
}

pub fn current_100ns_ticks() -> i64 {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (d.as_secs() as i64).saturating_mul(10_000_000) + (d.subsec_nanos() as i64 / 100)
}

pub fn interpolated_position_ms(snapshot: &MediaSnapshot, now_ticks: i64) -> u64 {
    if snapshot.playback == crate::models::PlaybackState::Playing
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

pub fn timeline_fraction(position_ms: u64, duration_ms: u64) -> f32 {
    if duration_ms == 0 {
        return 0.0;
    }
    (position_ms.min(duration_ms) as f32 / duration_ms as f32).clamp(0.0, 1.0)
}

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

pub fn resolve_accent_color(
    settings: &Settings,
    media: &MediaSnapshot,
    system_accent: Option<u32>,
) -> u32 {
    let raw = match settings.accent_mode {
        AccentMode::AutoMedia => media
            .art
            .as_ref()
            .map(|art| art.accent_rgb)
            .unwrap_or(settings.theme.accent),
        AccentMode::Theme => settings.theme.accent,
        AccentMode::System => system_accent.unwrap_or(settings.theme.accent),
    };
    ensure_contrast_against_bg(raw, settings.theme.surface)
}

pub fn effective_theme(
    settings: &Settings,
    media: &MediaSnapshot,
    system_accent: Option<u32>,
) -> Theme {
    let mut theme = settings.theme;
    theme.accent = resolve_accent_color(settings, media, system_accent);
    theme
}

pub fn cycle_weather_city(current: &str) -> String {
    let trimmed = current.trim();
    if let Some(pos) = WEATHER_PRESET_CITIES
        .iter()
        .position(|c| c.eq_ignore_ascii_case(trimmed))
    {
        return WEATHER_PRESET_CITIES[(pos + 1) % WEATHER_PRESET_CITIES.len()].to_owned();
    }
    WEATHER_PRESET_CITIES[0].to_owned()
}

#[cfg(test)]
mod tests {
    use super::{
        COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH, FrameDriveInputs,
        FrameDriveMode, SpringRig, TAB_MEDIA, TAB_PLAN, TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM,
        TAB_TOOLS, decide_frame_drive, max_theme_scroll_px, settings_palette_index_at, tab_at,
        visualizer_visible,
    };
    use crate::settings::{AnimatedBackground, AnimationStyle};

    #[test]
    fn tab_hit_targets_fit_without_overlapping() {
        assert_eq!(tab_at(20, 46), Some(TAB_MEDIA));
        assert_eq!(tab_at(67, 78), Some(TAB_MEDIA));
        assert_eq!(tab_at(224, 60), Some(TAB_SYSTEM));
        assert_eq!(tab_at(275, 60), Some(TAB_PLAN));
        assert_eq!(tab_at(326, 60), Some(TAB_SHELF));
        assert_eq!(tab_at(377, 60), Some(TAB_TOOLS));
        assert_eq!(tab_at(428, 60), Some(TAB_SETTINGS));
        assert_eq!(tab_at(68, 60), None);
        assert_eq!(tab_at(224, 79), None);
    }

    #[test]
    fn spring_rig_transitions_smoothly_and_handles_reversals() {
        let mut rig = SpringRig::default();
        rig.width.set_target(EXPANDED_WIDTH as f32);
        rig.height.set_target(EXPANDED_HEIGHT as f32);
        rig.tab_pill_slot.set_target(400.0);
        for _ in 0..8 {
            let _ = rig.step(0.016, AnimationStyle::Fluid);
        }
        assert!(rig.width.value > COLLAPSED_WIDTH as f32);
        assert!(rig.width.velocity > 0.0);
        rig.width.set_target(COLLAPSED_WIDTH as f32);
        rig.height.set_target(COLLAPSED_HEIGHT as f32);
        for _ in 0..140 {
            let _ = rig.step(0.016, AnimationStyle::Fluid);
        }
        assert!((rig.width.value - COLLAPSED_WIDTH as f32).abs() < 0.25);
        assert!((rig.tab_pill_slot.value - 400.0).abs() < 0.25);
    }

    #[test]
    fn decide_frame_drive_covers_idle_hover_visualizer_and_modes() {
        let base = FrameDriveInputs {
            anim_active: false,
            reduced_motion: false,
            shader_animated: true,
            expanded: false,
            spectrum_ready: false,
            media_playing: false,
            spectrum_enabled: true,
            on_media_tab: false,
            pill_shows_media: true,
            lookup_open: false,
            pointer_over_island: false,
            hover_glow_settling: false,
            transition_running: false,
            animated_background: AnimatedBackground::ActiveOnly,
        };
        assert_eq!(decide_frame_drive(base), FrameDriveMode::Heartbeat);
        assert_eq!(
            decide_frame_drive(FrameDriveInputs {
                pointer_over_island: true,
                ..base
            }),
            FrameDriveMode::Drive
        );
        assert_eq!(
            decide_frame_drive(FrameDriveInputs {
                spectrum_ready: true,
                media_playing: true,
                ..base
            }),
            FrameDriveMode::Drive
        );
        assert!(!visualizer_visible(FrameDriveInputs {
            spectrum_ready: true,
            media_playing: true,
            pill_shows_media: false,
            ..base
        }));
        assert_eq!(
            decide_frame_drive(FrameDriveInputs {
                animated_background: AnimatedBackground::Always,
                ..base
            }),
            FrameDriveMode::Drive
        );
        assert_eq!(
            decide_frame_drive(FrameDriveInputs {
                animated_background: AnimatedBackground::Off,
                ..base
            }),
            FrameDriveMode::Stopped
        );
        assert_eq!(
            decide_frame_drive(FrameDriveInputs {
                reduced_motion: true,
                ..base
            }),
            FrameDriveMode::Stopped
        );
    }

    #[test]
    fn theme_palette_hit_testing_scrolls_cleanly() {
        assert_eq!(settings_palette_index_at(24, 130, 0), Some(0));
        assert_eq!(settings_palette_index_at(174, 130, 0), Some(1));
        assert!(max_theme_scroll_px() > 0);
        assert_eq!(
            settings_palette_index_at(24, 236, max_theme_scroll_px()),
            Some(15)
        );
        assert_eq!(
            super::effective_drive_target_fps(
                FrameDriveInputs {
                    anim_active: false,
                    reduced_motion: false,
                    shader_animated: true,
                    expanded: false,
                    spectrum_ready: true,
                    media_playing: true,
                    spectrum_enabled: true,
                    on_media_tab: false,
                    pill_shows_media: true,
                    lookup_open: false,
                    pointer_over_island: false,
                    hover_glow_settling: false,
                    transition_running: false,
                    animated_background: AnimatedBackground::ActiveOnly,
                },
                60
            ),
            30
        );
    }
}
