use crate::audio::{AudioClient, AudioSnapshot};
use crate::backdrop::BackdropManager;
use crate::bluetooth::{self, BluetoothClient};
use crate::brightness::BrightnessClient;
use crate::capture::ColorPickResult;
use crate::clipboard::ClipboardClient;
use crate::controls::{ControlsClient, FocusQueue};
use crate::gpu::{CompositorRebuildBudget, GpuCompositor};
use crate::icons::IconCache;
use crate::launcher::{LaunchTarget, build_launch_index};
use crate::lookup::LookupClient;
use crate::media::{Availability, MediaClient, MediaSnapshot};
use crate::notifications::{self, NotificationClient};
use crate::privacy::PrivacyClient;
use crate::render::{Renderer, SpringValue, scale_for_dpi};
use crate::settings::{AnimationStyle, CollapsedPillMode, Settings};
use crate::shelf::FileShelf;
use crate::spectrum::SpectrumClient;
use crate::timer::{CountdownTimer, PomodoroTimer, Stopwatch};
use crate::ui::ExpandedSnapshots;
use crate::weather::{self, WeatherClient, WeatherStatus};
use crate::{
    dnd, i18n, startup,
    system::{self, SystemClient},
    theme,
};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{DeleteDC, DeleteObject, HBITMAP, HDC};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

pub(crate) const CLASS_NAME: &str = "SuperiorIslandOverlay";
pub(crate) const HOTKEY_ID: i32 = 1;
pub(crate) const HOTKEY_LOOKUP_ID: i32 = 2;
pub(crate) const HOTKEY_GAME_HUD_ID: i32 = 3;
pub(crate) const HOTKEY_MIC_MUTE_ID: i32 = 4;
pub(crate) const SHADOW_PAD: i32 = 12;
pub(crate) const COLLAPSED_WIDTH: i32 = 204;
pub(crate) const EXPANDED_WIDTH: i32 = 496;
pub(crate) const COLLAPSED_HEIGHT: i32 = 42;
pub(crate) const EXPANDED_HEIGHT: i32 = 304;
pub(crate) const SLIM_COLLAPSED_WIDTH: i32 = 144;
pub(crate) const SLIM_COLLAPSED_HEIGHT: i32 = 30;
pub(crate) const GAME_HUD_WIDTH: i32 = 272;
pub(crate) const GAME_HUD_HEIGHT: i32 = 42;
pub(crate) const NOTIFICATION_PILL_WIDTH: i32 = 304;
pub(crate) const TAB_MEDIA: u32 = 0;
pub(crate) const TAB_VOLUME: u32 = 1;
pub(crate) const TAB_CLIPBOARD: u32 = 2;
pub(crate) const TAB_TIMER: u32 = 3;
pub(crate) const TAB_SYSTEM: u32 = 4;
pub(crate) const TAB_PLAN: u32 = 5;
pub(crate) const TAB_SHELF: u32 = 6;
pub(crate) const TAB_TOOLS: u32 = 7;
pub(crate) const TAB_SETTINGS: u32 = 8;
pub(crate) const TAB_COUNT: i32 = 9;
pub(crate) const PROVIDER_TIMER_ID: usize = 2;
pub(crate) const COUNTDOWN_TIMER_ID: usize = 3;
pub(crate) const ANIMATION_TIMER_ID: usize = 5;
pub(crate) const AUDIO_ALERT_TIMER_ID: usize = 6;
pub(crate) const BT_ALERT_TIMER_ID: usize = 7;
pub(crate) const SPECTRUM_TIMER_ID: usize = 8;
pub(crate) const HOVER_OPEN_TIMER_ID: usize = 9;
pub(crate) const HOVER_CLOSE_TIMER_ID: usize = 10;
pub(crate) const TRIM_RAM_TIMER_ID: usize = 11;
pub(crate) const FOCUS_RECAP_TIMER_ID: usize = 12;
pub(crate) const HOVER_WATCH_TIMER_ID: usize = 13;
pub(crate) const HEARTBEAT_TIMER_ID: usize = 14;
pub(crate) const FRAME_STATS_TIMER_ID: usize = 15;
pub(crate) const CLOCK_ROLLOVER_TIMER_ID: usize = 16;
pub(crate) const NOTIF_ALERT_TIMER_ID: usize = 17;
pub(crate) const PROVIDER_REFRESH_MS: u32 = 750;
pub(crate) const SYSTEM_REFRESH_MS: u32 = 1000;
pub(crate) const SPECTRUM_REFRESH_MS: u32 = 40;
pub(crate) const HEARTBEAT_MS: u32 = 1000;
pub(crate) const MEDIA_COLLAPSED_POLL_MS: u32 = 2000;
pub(crate) const FRAME_STATS_FLUSH_MS: u32 = 10_000;
pub(crate) const FRAME_STATS_MAX_BYTES: usize = 64 * 1024;
pub(crate) const AUDIO_ALERT_MS: u32 = 2200;
pub(crate) const BT_ALERT_MS: u32 = 3200;
pub(crate) const NOTIF_ALERT_MS: u32 = 6000;
pub(crate) const WM_FOREGROUND_CHANGED: u32 = WM_APP + 1;
pub(crate) const WM_SHELF_OPEN_RESULT: u32 = WM_APP + 2;
pub(crate) const WM_TRAY_CALLBACK: u32 = WM_APP + 3;
pub(crate) const WM_ACTIVATE_EXISTING: u32 = WM_APP + 5;
pub(crate) const WM_PROVIDER_UPDATED: u32 = WM_APP + 6;
pub(crate) const WM_CAPTURE_FINISHED: u32 = WM_APP + 7;
pub(crate) const WM_SHELF_PICKED_PATHS: u32 = WM_APP + 8;
pub(crate) const WM_MOUSELEAVE: u32 = 0x02A3;
pub(crate) const TRAY_ICON_ID: u32 = 1;
pub(crate) const TRAY_SHOW_COMMAND: usize = 1001;
pub(crate) const TRAY_EXIT_COMMAND: usize = 1002;
pub(crate) const TRAY_FOCUS_COMMAND: usize = 1003;
pub(crate) const TRAY_CLICK_THROUGH_COMMAND: usize = 1004;
pub(crate) const TRAY_LOOKUP_COMMAND: usize = 1005;
pub(crate) const TRAY_GAME_HUD_COMMAND: usize = 1006;
pub(crate) const TRAY_PIN_COMMAND: usize = 1007;
pub(crate) const TRAY_HOVER_COMMAND: usize = 1008;
pub(crate) const TRAY_HIDE_ONLY_COMMAND: usize = 1009;
pub(crate) const TRAY_REMOVE_STARTUP_QUIT_COMMAND: usize = 1010;
pub(crate) const MENU_SCALE_BASE: usize = 1100;
pub(crate) const MENU_THEME_BASE: usize = 1200;
pub(crate) const MENU_SHAPE_BASE: usize = 1300;
pub(crate) const MENU_BACKDROP_BASE: usize = 1400;
pub(crate) const MENU_EDGE_BASE: usize = 1500;
pub(crate) const MENU_ANIM_BASE: usize = 1600;
pub(crate) const MENU_PILL_MODE_BASE: usize = 1700;
pub(crate) const MENU_TOP_GAP_BASE: usize = 1800;
pub(crate) const TIMER_MODE_COUNTDOWN: u32 = 0;
pub(crate) const TIMER_MODE_STOPWATCH: u32 = 1;
pub(crate) const TIMER_MODE_POMODORO: u32 = 2;
pub(crate) const TOOL_COLOR: u32 = 0;
pub(crate) const TOOL_SHOT_OCR: u32 = 1;
pub(crate) const TOOL_QR: u32 = 2;
pub(crate) const STYLE_PAGE_COLORS: u32 = 0;
pub(crate) const STYLE_PAGE_OPTIONS: u32 = 1;
pub(crate) const STYLE_PAGE_PREFS: u32 = 2;
pub(crate) const STYLE_PAGE_SHELL: u32 = 3;

pub(crate) const WEATHER_PRESET_CITIES: &[&str] = &[
    "Seattle", "New York", "London", "Tokyo", "Berlin", "Paris", "Delhi", "Sydney",
];

#[derive(Clone, Copy)]
pub(crate) struct ButtonRect {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

impl ButtonRect {
    pub(crate) const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub(crate) const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

pub(crate) const HEADER_THEME_BUTTON: ButtonRect = ButtonRect::new(20, 12, 30, 28);
pub(crate) const HEADER_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(56, 12, 30, 28);
pub(crate) const HEADER_GAP_BUTTON: ButtonRect = ButtonRect::new(318, 12, 28, 28);
pub(crate) const HEADER_SIZE_BUTTON: ButtonRect = ButtonRect::new(352, 12, 28, 28);
pub(crate) const PIN_BUTTON: ButtonRect = ButtonRect::new(386, 12, 28, 28);
pub(crate) const HIDE_BUTTON: ButtonRect = ButtonRect::new(420, 12, 28, 28);
pub(crate) const QUIT_BUTTON: ButtonRect = ButtonRect::new(454, 12, 28, 28);
pub(crate) const ONBOARDING_GOT_IT_BUTTON: ButtonRect = ButtonRect::new(408, 266, 68, 24);
pub(crate) const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 184, 26);
pub(crate) const CLIP_IMAGES_BUTTON: ButtonRect = ButtonRect::new(212, 92, 220, 26);
pub(crate) const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 26);
pub(crate) const SHELF_ADD_FILE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 134, 30);
pub(crate) const SHELF_ADD_APP_BUTTON: ButtonRect = ButtonRect::new(160, 92, 128, 30);
pub(crate) const SHELF_PASTE_BUTTON: ButtonRect = ButtonRect::new(294, 92, 140, 30);
pub(crate) const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 30);
pub(crate) const CAL_PREV_BUTTON: ButtonRect = ButtonRect::new(20, 92, 28, 22);
pub(crate) const CAL_NEXT_BUTTON: ButtonRect = ButtonRect::new(198, 92, 28, 22);
pub(crate) const PLAN_WEATHER_UNIT_BUTTON: ButtonRect = ButtonRect::new(438, 94, 34, 20);
pub(crate) const PLAN_WEATHER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(248, 174, 220, 26);
pub(crate) const PLAN_WEATHER_CITY_BUTTON: ButtonRect = ButtonRect::new(248, 250, 178, 26);
pub(crate) const PLAN_WEATHER_REFRESH_BUTTON: ButtonRect = ButtonRect::new(432, 250, 36, 26);
pub(crate) const LOOKUP_CLOSE_BUTTON: ButtonRect = ButtonRect::new(416, 12, 60, 28);
pub(crate) const LOOKUP_SEARCH_BUTTON: ButtonRect = ButtonRect::new(392, 52, 84, 30);
pub(crate) const LOOKUP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(400, 92, 76, 22);

pub(crate) const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(20, 92, 108, 26);
pub(crate) const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(136, 92, 108, 26);
pub(crate) const STYLE_PREFS_BUTTON: ButtonRect = ButtonRect::new(252, 92, 108, 26);
pub(crate) const STYLE_SHELL_BUTTON: ButtonRect = ButtonRect::new(368, 92, 108, 26);
pub(crate) const STYLE_ACCENT_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 248, 108, 28);
pub(crate) const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(136, 248, 108, 28);
pub(crate) const STYLE_BACKDROP_BUTTON: ButtonRect = ButtonRect::new(252, 248, 108, 28);
pub(crate) const STYLE_ANIM_BUTTON: ButtonRect = ButtonRect::new(368, 248, 108, 28);

pub(crate) const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(20, 134, 222, 28);
pub(crate) const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(254, 134, 222, 28);
pub(crate) const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(20, 170, 222, 28);
pub(crate) const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(254, 170, 222, 28);
pub(crate) const STYLE_SPECTRUM_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
pub(crate) const STYLE_GAME_HUD_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
pub(crate) const STYLE_DND_BUTTON: ButtonRect = ButtonRect::new(20, 242, 222, 28);
pub(crate) const STYLE_WEATHER_BUTTON: ButtonRect = ButtonRect::new(254, 242, 222, 28);

pub(crate) const PREFS_MOTION_BUTTON: ButtonRect = ButtonRect::new(20, 134, 222, 28);
pub(crate) const PREFS_CLICK_THROUGH_BUTTON: ButtonRect = ButtonRect::new(254, 134, 222, 28);
pub(crate) const PREFS_FOLLOW_BUTTON: ButtonRect = ButtonRect::new(20, 170, 222, 28);
pub(crate) const PREFS_LANG_BUTTON: ButtonRect = ButtonRect::new(254, 170, 222, 28);
pub(crate) const PREFS_SHELF_PERSIST_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
pub(crate) const PREFS_ANIMATED_BG_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
pub(crate) const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(20, 242, 107, 28);
pub(crate) const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(135, 242, 107, 28);
pub(crate) const PREFS_WEEKDAY_BUTTON: ButtonRect = ButtonRect::new(254, 242, 107, 28);
pub(crate) const PREFS_CLOCK_24H_BUTTON: ButtonRect = ButtonRect::new(369, 242, 107, 28);

pub(crate) const SHELL_TOP_GAP_BUTTON: ButtonRect = ButtonRect::new(340, 130, 136, 26);
pub(crate) const SHELL_EDGE_BUTTON: ButtonRect = ButtonRect::new(20, 166, 146, 28);
pub(crate) const SHELL_HOVER_BUTTON: ButtonRect = ButtonRect::new(175, 166, 146, 28);
pub(crate) const SHELL_SLIM_MAX_BUTTON: ButtonRect = ButtonRect::new(330, 166, 146, 28);
pub(crate) const SHELL_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 202, 146, 28);
pub(crate) const SHELL_FOCUS_BUTTON: ButtonRect = ButtonRect::new(175, 202, 146, 28);
pub(crate) const SHELL_NOTIF_BUTTON: ButtonRect = ButtonRect::new(330, 202, 146, 28);
pub(crate) const SHELL_HIDE_NOW_BUTTON: ButtonRect = ButtonRect::new(20, 240, 146, 28);
pub(crate) const SHELL_REMOVE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(175, 240, 146, 28);
pub(crate) const SHELL_QUIT_NOW_BUTTON: ButtonRect = ButtonRect::new(330, 240, 146, 28);

pub(crate) static EXPANDED: AtomicBool = AtomicBool::new(false);
pub(crate) static ACTIVE_TAB: AtomicU32 = AtomicU32::new(TAB_MEDIA);
pub(crate) static DPI: AtomicU32 = AtomicU32::new(96);
pub(crate) static FOREGROUND_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
pub(crate) static FULLSCREEN_SUPPRESSED: AtomicBool = AtomicBool::new(false);
pub(crate) static WAS_VISIBLE_BEFORE_FULLSCREEN: AtomicBool = AtomicBool::new(false);
pub(crate) static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
pub(crate) static WAS_VISIBLE_BEFORE_LOCK: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS: OnceLock<Mutex<Settings>> = OnceLock::new();
pub(crate) static RENDERER: OnceLock<Mutex<Renderer>> = OnceLock::new();
pub(crate) static MEDIA: OnceLock<MediaClient> = OnceLock::new();
pub(crate) static SPECTRUM: OnceLock<SpectrumClient> = OnceLock::new();
pub(crate) static WEATHER: OnceLock<WeatherClient> = OnceLock::new();
pub(crate) static LOOKUP: OnceLock<LookupClient> = OnceLock::new();
pub(crate) static BLUETOOTH: OnceLock<BluetoothClient> = OnceLock::new();
pub(crate) static BACKDROP: OnceLock<Mutex<Option<BackdropManager>>> = OnceLock::new();
pub(crate) static AUDIO: OnceLock<AudioClient> = OnceLock::new();
pub(crate) static CONTROLS: OnceLock<ControlsClient> = OnceLock::new();
pub(crate) static FOCUS_QUEUE: OnceLock<Mutex<FocusQueue>> = OnceLock::new();
pub(crate) static LAUNCH_INDEX: OnceLock<Vec<LaunchTarget>> = OnceLock::new();
pub(crate) static STYLE_THEME_SCROLL_PX: AtomicI32 = AtomicI32::new(0);
pub(crate) static SHELF_APP_PICKER_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static SHELF_APP_SCROLL: AtomicI32 = AtomicI32::new(0);
pub(crate) static MODAL_FILE_PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static PENDING_SHELF_PATHS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
pub(crate) static NEEDS_PRESENT: AtomicBool = AtomicBool::new(false);
pub(crate) static HAS_GPU_COMPOSITOR: AtomicBool = AtomicBool::new(false);
pub(crate) static GPU_WAITABLE_HANDLE: AtomicIsize = AtomicIsize::new(0);
pub(crate) static GPU_REBUILD_PENDING: AtomicBool = AtomicBool::new(false);
pub(crate) static FALLBACK_ADDED_LAYERED_STYLE: AtomicBool = AtomicBool::new(false);
pub(crate) static GPU_REBUILD_BUDGET: OnceLock<Mutex<CompositorRebuildBudget>> = OnceLock::new();
pub(crate) static LAST_BODY_ORIGIN_OFFSET: OnceLock<Mutex<(i32, i32)>> = OnceLock::new();
pub(crate) static LAST_BODY_SCREEN_RECT: OnceLock<Mutex<RECT>> = OnceLock::new();
pub(crate) static MONITOR_CACHE: OnceLock<Mutex<Option<CachedMonitorInfo>>> = OnceLock::new();

#[derive(Clone)]
pub(crate) struct CachedMonitorInfo {
    pub(crate) hmon: isize,
    pub(crate) work: RECT,
    pub(crate) device: String,
    pub(crate) hz: u32,
    pub(crate) captured_at: Instant,
}
pub(crate) static BRIGHTNESS: OnceLock<BrightnessClient> = OnceLock::new();
pub(crate) static CLIPBOARD: OnceLock<ClipboardClient> = OnceLock::new();
pub(crate) static FILE_SHELF: OnceLock<Mutex<FileShelf>> = OnceLock::new();
pub(crate) static ICON_CACHE: OnceLock<IconCache> = OnceLock::new();
pub(crate) static SYSTEM: OnceLock<SystemClient> = OnceLock::new();
pub(crate) static PRIVACY: OnceLock<PrivacyClient> = OnceLock::new();
pub(crate) static COUNTDOWN: OnceLock<Mutex<CountdownTimer>> = OnceLock::new();
pub(crate) static POMODORO: OnceLock<Mutex<PomodoroTimer>> = OnceLock::new();
pub(crate) static STOPWATCH: OnceLock<Mutex<Stopwatch>> = OnceLock::new();
pub(crate) static TIMER_MODE: AtomicU32 = AtomicU32::new(TIMER_MODE_COUNTDOWN);
pub(crate) static STYLE_PAGE: AtomicU32 = AtomicU32::new(STYLE_PAGE_COLORS);
pub(crate) static CLIPBOARD_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_SAVE_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static STARTUP_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static SHELF_OPEN_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static TRAY_ICON_ADDED: AtomicBool = AtomicBool::new(false);
pub(crate) static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);

pub(crate) static ANIM_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static HIGH_RES_TIMER_ON: AtomicBool = AtomicBool::new(false);
pub(crate) static HEARTBEAT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static HAS_FROZEN_SHADER_TIME: AtomicBool = AtomicBool::new(false);
pub(crate) static CLOCK_ROLLOVER_ARMED: AtomicBool = AtomicBool::new(false);
pub(crate) static SYSTEM_SUSPENDED: AtomicBool = AtomicBool::new(false);
pub(crate) static FROZEN_SHADER_TIME_BITS: AtomicU32 = AtomicU32::new(0x3F40_0000);
pub(crate) static LAST_MEDIA_POLL_MS: AtomicU64 = AtomicU64::new(0);
pub(crate) static FRAME_STATS_ENABLED: OnceLock<bool> = OnceLock::new();
pub(crate) static FRAMES_PRESENTED_COUNT: AtomicU64 = AtomicU64::new(0);
pub(crate) static HEARTBEAT_TICKS_COUNT: AtomicU64 = AtomicU64::new(0);
pub(crate) static LAST_FLUSHED_FRAMES: AtomicU64 = AtomicU64::new(0);
pub(crate) static LAST_FLUSHED_HEARTBEAT: AtomicU64 = AtomicU64::new(0);
pub(crate) static ANIM_CURRENT_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
pub(crate) static ANIM_CURRENT_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
pub(crate) static ANIM_WIDTH_BITS: AtomicU32 = AtomicU32::new((COLLAPSED_WIDTH as f32).to_bits());
pub(crate) static ANIM_HEIGHT_BITS: AtomicU32 = AtomicU32::new((COLLAPSED_HEIGHT as f32).to_bits());
pub(crate) static CACHED_MONITOR_HZ: AtomicU32 = AtomicU32::new(60);
pub(crate) static PINNED_EXPANDED: AtomicBool = AtomicBool::new(false);
pub(crate) static HOVER_OPEN_ARMED: AtomicBool = AtomicBool::new(false);
pub(crate) static HOVER_CLOSE_ARMED: AtomicBool = AtomicBool::new(false);
pub(crate) static MENU_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static HOVER_POS: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();
pub(crate) static SPRING_RIG: OnceLock<Mutex<SpringRig>> = OnceLock::new();
pub(crate) static LAYERED_BUFFER: OnceLock<Mutex<LayeredSurfaceCache>> = OnceLock::new();
pub(crate) static GPU_COMPOSITOR: OnceLock<Mutex<Option<GpuCompositor>>> = OnceLock::new();
pub(crate) static CACHED_SNAPS: OnceLock<Mutex<Arc<ExpandedSnapshots>>> = OnceLock::new();
pub(crate) static LAST_HWND_RECT: OnceLock<Mutex<(i32, i32, i32, i32)>> = OnceLock::new();
pub(crate) static START_INSTANT: OnceLock<Instant> = OnceLock::new();

pub(crate) struct SpringRig {
    pub(crate) width: SpringValue,
    pub(crate) height: SpringValue,
    pub(crate) expand_mix: SpringValue,
    pub(crate) hover_glow: SpringValue,
    pub(crate) tab_pill_slot: SpringValue,
    pub(crate) tab_slide_px: SpringValue,
    pub(crate) last_tick: Instant,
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
    pub(crate) fn has_hover_glow_settling(&self) -> bool {
        self.hover_glow.is_settling()
    }

    pub(crate) fn has_active_transition(&self) -> bool {
        self.width.is_settling()
            || self.height.is_settling()
            || self.expand_mix.is_settling()
            || self.tab_pill_slot.is_settling()
            || self.tab_slide_px.is_settling()
    }

    pub(crate) fn step(&mut self, dt_sec: f32, style: AnimationStyle) -> bool {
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

#[derive(Default)]
pub(crate) struct LayeredSurfaceCache {
    pub(crate) dc: isize,
    pub(crate) dib: isize,
    pub(crate) width: i32,
    pub(crate) height: i32,
}

impl Drop for LayeredSurfaceCache {
    fn drop(&mut self) {
        unsafe {
            if self.dib != 0 {
                let _ = DeleteObject(HBITMAP(self.dib as *mut c_void));
            }
            if self.dc != 0 {
                let _ = DeleteDC(HDC(self.dc as *mut c_void));
            }
        }
    }
}

pub(crate) static LAST_AUDIO_EVENT_SEQ: AtomicU64 = AtomicU64::new(0);
pub(crate) static AUDIO_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static AUDIO_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static BT_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static BT_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static LAST_BT_ALERT_KEY: OnceLock<Mutex<Option<bluetooth::BluetoothAlert>>> =
    OnceLock::new();
pub(crate) static NOTIFICATIONS: OnceLock<NotificationClient> = OnceLock::new();
pub(crate) static NOTIF_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static NOTIF_ALERT_DATA: OnceLock<Mutex<Option<notifications::AppNotification>>> =
    OnceLock::new();
pub(crate) static NOTIF_BASELINE_SEEDED: AtomicBool = AtomicBool::new(false);
pub(crate) static SEEN_NOTIF_KEYS: OnceLock<Mutex<Vec<notifications::AppNotification>>> =
    OnceLock::new();
pub(crate) static IS_SCRUBBING: AtomicBool = AtomicBool::new(false);
pub(crate) static LOOKUP_UI_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static LOOKUP_INPUT: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static CALENDAR_OFFSET_MONTHS: AtomicI32 = AtomicI32::new(0);
pub(crate) static TOOL_PAGE: AtomicU32 = AtomicU32::new(TOOL_COLOR);
pub(crate) static LAST_COLOR_PICK: OnceLock<Mutex<Option<ColorPickResult>>> = OnceLock::new();
pub(crate) static LAST_OCR_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static LAST_SHOT_MSG: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static QR_USE_CUSTOM: AtomicBool = AtomicBool::new(false);
pub(crate) static SPARK_CPU: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
pub(crate) static SPARK_GPU: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
pub(crate) static SPARK_NET: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
pub(crate) static OPENED_BY_HOVER: AtomicBool = AtomicBool::new(false);
pub(crate) static HOVER_OUTSIDE_TICKS: AtomicU32 = AtomicU32::new(0);
pub(crate) static MAXIMIZED_SLIM: AtomicBool = AtomicBool::new(false);
pub(crate) static SHELF_DRAG_CANDIDATE: OnceLock<Mutex<Option<(usize, i32, i32)>>> =
    OnceLock::new();
pub(crate) static FOCUS_RECAP_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static FOCUS_RECAP_TEXT: OnceLock<Mutex<String>> = OnceLock::new();

pub(crate) fn wstr(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

pub(crate) fn with_focus_queue<T>(update: impl FnOnce(&mut FocusQueue) -> T) -> T {
    let queue = FOCUS_QUEUE.get_or_init(|| Mutex::new(FocusQueue::default()));
    let mut guard = queue.lock().unwrap_or_else(|p| p.into_inner());
    update(&mut guard)
}

pub(crate) fn push_spark_sample(slot: &OnceLock<Mutex<VecDeque<u8>>>, val: u8) {
    let buf = slot.get_or_init(|| Mutex::new(VecDeque::with_capacity(24)));
    let mut guard = buf.lock().unwrap_or_else(|p| p.into_inner());
    if guard.len() >= 24 {
        guard.pop_front();
    }
    guard.push_back(val.min(100));
}

pub(crate) fn spark_samples(slot: &OnceLock<Mutex<VecDeque<u8>>>) -> Vec<u8> {
    slot.get()
        .map(|m| {
            m.lock()
                .unwrap_or_else(|p| p.into_inner())
                .iter()
                .copied()
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn update_system_sparklines(sys: &system::SystemSnapshot) {
    push_spark_sample(&SPARK_CPU, sys.cpu_percent.unwrap_or(0));
    push_spark_sample(&SPARK_GPU, sys.gpu_percent.unwrap_or(0));
    let net_total = sys
        .download_bytes_per_second
        .unwrap_or(0)
        .saturating_add(sys.upload_bytes_per_second.unwrap_or(0));
    // Log-scaled 0..100 ceiling around ~10 MB/s so idle/burst traffic reads clearly
    let net_norm = ((net_total as f64 / 100_000.0).sqrt() * 10.0)
        .round()
        .clamp(0.0, 100.0) as u8;
    push_spark_sample(&SPARK_NET, net_norm);
}

pub(crate) fn launch_index() -> &'static [LaunchTarget] {
    LAUNCH_INDEX.get_or_init(build_launch_index)
}

pub(crate) fn dnd_suppresses_alerts() -> bool {
    settings_snapshot().is_some_and(|s| s.respect_dnd) && dnd::query_dnd_status().active
}

pub(crate) fn eff_dpi() -> u32 {
    let base_dpi = DPI.load(Ordering::SeqCst).max(96);
    let scale_pct = settings_snapshot()
        .map(|s| s.scale_percent.clamp(75, 150))
        .unwrap_or(100);
    ((base_dpi * scale_pct + 50) / 100).max(72)
}

pub(crate) fn dip(value: i32) -> i32 {
    scale_for_dpi(value, eff_dpi())
}

pub(crate) fn unscale(value: i32) -> i32 {
    let d = eff_dpi() as i64;
    ((value as i64 * 96 + (d / 2)) / d) as i32
}

pub(crate) fn effective_pill_mode(settings: &Settings) -> CollapsedPillMode {
    if settings.game_overlay_enabled {
        CollapsedPillMode::Telemetry
    } else {
        settings.pill_mode
    }
}

pub(crate) fn compute_idle_width_dip(
    settings: &Settings,
    weather: &weather::WeatherSnapshot,
    dnd_active: bool,
) -> i32 {
    if settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst) {
        return SLIM_COLLAPSED_WIDTH;
    }
    match effective_pill_mode(settings) {
        CollapsedPillMode::Telemetry => return GAME_HUD_WIDTH,
        CollapsedPillMode::NetSpeed => return 228,
        CollapsedPillMode::Weather => return 224,
        CollapsedPillMode::Battery => return 208,
        CollapsedPillMode::ClockMedia => {}
    }
    let mut w = COLLAPSED_WIDTH;
    if settings.weather_enabled && weather.status == WeatherStatus::Ready {
        w += 48;
    }
    if settings.respect_dnd && dnd_active {
        w += 18;
    }
    w.clamp(COLLAPSED_WIDTH, 280)
}

pub(crate) fn active_collapsed_dims() -> (i32, i32) {
    let settings = settings_snapshot().unwrap_or_default();
    if settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst) {
        return (SLIM_COLLAPSED_WIDTH, SLIM_COLLAPSED_HEIGHT);
    }
    if effective_pill_mode(&settings) == CollapsedPillMode::Telemetry {
        return (GAME_HUD_WIDTH, GAME_HUD_HEIGHT);
    }
    let weather = WEATHER
        .get()
        .map(WeatherClient::snapshot)
        .unwrap_or_default();
    let dnd_active = settings.respect_dnd && dnd::query_dnd_status().active;
    (
        compute_idle_width_dip(&settings, &weather, dnd_active),
        COLLAPSED_HEIGHT,
    )
}

pub(crate) fn tab_at(x: i32, y: i32) -> Option<u32> {
    if !(46..=78).contains(&y) {
        return None;
    }
    let rel = x - 20;
    if rel < 0 {
        return None;
    }
    let idx = rel / 51;
    let in_slot = rel % 51;
    if idx < TAB_COUNT && in_slot < 48 {
        Some(idx as u32)
    } else {
        None
    }
}

pub(crate) fn cycle_tab(delta: i32) -> u32 {
    let cur = ACTIVE_TAB.load(Ordering::SeqCst) as i32;
    let next = (cur + delta).rem_euclid(TAB_COUNT) as u32;
    ACTIVE_TAB.store(next, Ordering::SeqCst);
    next
}

pub(crate) fn set_hover_pos(pos: Option<(i32, i32)>) -> bool {
    let slot = HOVER_POS.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
    if *guard != pos {
        *guard = pos;
        true
    } else {
        false
    }
}

pub(crate) fn is_cursor_hovering(rect: ButtonRect) -> bool {
    HOVER_POS
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| *g))
        .is_some_and(|(x, y)| rect.contains(x, y))
}

pub(crate) fn is_modal_edit_active() -> bool {
    LOOKUP_UI_OPEN.load(Ordering::SeqCst)
        || IS_SCRUBBING.load(Ordering::SeqCst)
        || MENU_OPEN.load(Ordering::SeqCst)
        || MODAL_FILE_PICKER_ACTIVE.load(Ordering::SeqCst)
}

pub(crate) fn media_title(snapshot: &MediaSnapshot, strings: &i18n::Strings) -> String {
    let title = match snapshot.availability {
        Availability::NoSession => strings.no_media,
        Availability::Unavailable => strings.media_unavailable,
        Availability::Ready if snapshot.title.is_empty() => "Title unavailable",
        Availability::Ready => &snapshot.title,
    };
    truncate_text(title, 36)
}

pub(crate) fn truncate_text(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let mut text = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        text.push_str("...");
    }
    text
}

pub(crate) const THEME_GRID_COLS: i32 = 3;
pub(crate) const THEME_CARD_W: i32 = 144;
pub(crate) const THEME_CARD_H: i32 = 34;
pub(crate) const THEME_CARD_GAP_X: i32 = 6;
pub(crate) const THEME_CARD_STRIDE_X: i32 = THEME_CARD_W + THEME_CARD_GAP_X;
pub(crate) const THEME_CARD_GAP_Y: i32 = 6;
pub(crate) const THEME_CARD_STRIDE_Y: i32 = THEME_CARD_H + THEME_CARD_GAP_Y;
pub(crate) const THEME_VIEWPORT_TOP: i32 = 126;
pub(crate) const THEME_VIEWPORT_BOTTOM: i32 = 240;

pub(crate) fn max_theme_scroll_px() -> i32 {
    let rows = (theme::Theme::PRESET_NAMES.len() as i32 + THEME_GRID_COLS - 1) / THEME_GRID_COLS;
    let content_h = rows * THEME_CARD_STRIDE_Y - THEME_CARD_GAP_Y;
    let viewport_h = THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP;
    (content_h - viewport_h).max(0)
}

pub(crate) fn settings_palette_index_at(x: i32, y: i32, scroll_px: i32) -> Option<usize> {
    if !(20..=20 + THEME_CARD_STRIDE_X * THEME_GRID_COLS - THEME_CARD_GAP_X).contains(&x)
        || !(THEME_VIEWPORT_TOP..=THEME_VIEWPORT_BOTTOM).contains(&y)
    {
        return None;
    }
    let rel_x = x - 20;
    let col = rel_x / THEME_CARD_STRIDE_X;
    if rel_x % THEME_CARD_STRIDE_X >= THEME_CARD_W || col >= THEME_GRID_COLS {
        return None;
    }
    let rel_y = y - THEME_VIEWPORT_TOP + scroll_px.max(0);
    if rel_y < 0 {
        return None;
    }
    let row = rel_y / THEME_CARD_STRIDE_Y;
    if rel_y % THEME_CARD_STRIDE_Y >= THEME_CARD_H {
        return None;
    }
    let idx = (row * THEME_GRID_COLS + col) as usize;
    (idx < theme::Theme::PRESET_NAMES.len()).then_some(idx)
}

pub(crate) fn settings_palette_index(x: i32, y: i32) -> Option<usize> {
    settings_palette_index_at(x, y, STYLE_THEME_SCROLL_PX.load(Ordering::SeqCst))
}

pub(crate) fn with_countdown<T>(update: impl FnOnce(&mut CountdownTimer) -> T) -> T {
    let countdown = COUNTDOWN.get_or_init(|| Mutex::new(CountdownTimer::default()));
    let mut countdown = countdown
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut countdown)
}

pub(crate) fn with_file_shelf<T>(update: impl FnOnce(&mut FileShelf) -> T) -> T {
    let shelf = FILE_SHELF.get_or_init(|| {
        let persist = settings_snapshot().is_some_and(|s| s.shelf_persist);
        Mutex::new(FileShelf::load_persisted(persist))
    });
    let mut shelf = shelf
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut shelf)
}

pub(crate) fn save_shelf_state() {
    let persist = settings_snapshot().is_some_and(|s| s.shelf_persist);
    with_file_shelf(|shelf| shelf.save_if_enabled(persist));
}

pub(crate) fn with_stopwatch<T>(update: impl FnOnce(&mut Stopwatch) -> T) -> T {
    let stopwatch = STOPWATCH.get_or_init(|| Mutex::new(Stopwatch::default()));
    let mut stopwatch = stopwatch
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut stopwatch)
}

pub(crate) fn with_pomodoro<T>(update: impl FnOnce(&mut PomodoroTimer) -> T) -> T {
    let pomodoro = POMODORO.get_or_init(|| Mutex::new(PomodoroTimer::default()));
    let mut pomodoro = pomodoro
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut pomodoro)
}

pub(crate) fn countdown_status(now: Instant) -> (u64, bool, bool) {
    with_countdown(|countdown| {
        (
            countdown.remaining_seconds(now),
            countdown.is_running(),
            countdown.is_finished(),
        )
    })
}

pub(crate) fn stopwatch_status(now: Instant) -> (u64, bool) {
    with_stopwatch(|stopwatch| (stopwatch.elapsed_seconds(now), stopwatch.is_running()))
}

pub(crate) fn format_timer(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

pub(crate) fn format_stopwatch(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

pub(crate) fn format_network_rate(bytes_per_second: u64) -> String {
    if bytes_per_second >= 1024 * 1024 {
        format!("{:.1} MB/s", bytes_per_second as f64 / (1024.0 * 1024.0))
    } else if bytes_per_second >= 1024 {
        format!("{:.0} KB/s", bytes_per_second as f64 / 1024.0)
    } else {
        format!("{bytes_per_second} B/s")
    }
}

pub(crate) fn save_startup_setting(enabled: bool) -> bool {
    let previous = settings_snapshot()
        .map(|settings| settings.start_with_windows)
        .unwrap_or(false);
    if let Err(code) = startup::set_enabled(enabled) {
        eprintln!("Could not update the Windows startup entry (error {code}).");
        STARTUP_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
    if update_saved_settings(|settings| settings.start_with_windows = enabled) {
        STARTUP_SETTING_ERROR.store(false, Ordering::SeqCst);
        return true;
    }
    if let Err(code) = startup::set_enabled(previous) {
        eprintln!("Could not restore the previous Windows startup entry (error {code}).");
    }
    STARTUP_SETTING_ERROR.store(true, Ordering::SeqCst);
    false
}

pub(crate) fn settings_snapshot() -> Option<Settings> {
    SETTINGS.get().map(|settings| {
        settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    })
}

pub(crate) fn update_saved_settings(update: impl FnOnce(&mut Settings)) -> bool {
    let Some(settings) = SETTINGS.get() else {
        SETTINGS_SAVE_ERROR.store(true, Ordering::SeqCst);
        return false;
    };
    let mut settings = settings
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let previous = settings.clone();
    update(&mut settings);
    if let Err(error) = settings.save() {
        eprintln!("Could not save SuperiorIsland settings: {error}");
        *settings = previous;
        SETTINGS_SAVE_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
    SETTINGS_SAVE_ERROR.store(false, Ordering::SeqCst);
    true
}

pub(crate) fn save_clipboard_setting(enabled: bool) -> bool {
    let Some(clipboard) = CLIPBOARD.get() else {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    };
    if !update_saved_settings(|settings| {
        settings.clipboard_enabled = enabled;
        if enabled {
            settings.clipboard_images_enabled = true;
        }
    }) {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
    clipboard.set_enabled(enabled);
    if enabled {
        clipboard.set_images_enabled(true);
    }
    CLIPBOARD_SETTING_ERROR.store(false, Ordering::SeqCst);
    true
}

pub(crate) fn save_clipboard_images_setting(enabled: bool) -> bool {
    let Some(clipboard) = CLIPBOARD.get() else {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    };
    if !update_saved_settings(|settings| settings.clipboard_images_enabled = enabled) {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
    clipboard.set_images_enabled(enabled);
    CLIPBOARD_SETTING_ERROR.store(false, Ordering::SeqCst);
    true
}

pub(crate) fn build_snapshots_now() -> ExpandedSnapshots {
    ExpandedSnapshots {
        media: MEDIA
            .get()
            .map(MediaClient::snapshot)
            .unwrap_or_else(MediaSnapshot::no_session),
        audio: AUDIO
            .get()
            .map(AudioClient::snapshot)
            .unwrap_or_else(AudioSnapshot::unavailable),
        controls: CONTROLS
            .get()
            .map(ControlsClient::snapshot)
            .unwrap_or_default(),
        brightness: BRIGHTNESS
            .get()
            .map(BrightnessClient::snapshot)
            .unwrap_or_default(),
        clipboard: CLIPBOARD
            .get()
            .map(ClipboardClient::snapshot)
            .unwrap_or_default(),
        system: SYSTEM.get().map(SystemClient::snapshot).unwrap_or_default(),
        privacy: PRIVACY
            .get()
            .map(PrivacyClient::snapshot)
            .unwrap_or_default(),
        spectrum: SPECTRUM
            .get()
            .map(SpectrumClient::snapshot)
            .unwrap_or_default(),
        weather: WEATHER
            .get()
            .map(WeatherClient::snapshot)
            .unwrap_or_default(),
        dnd: dnd::query_dnd_status(),
        notifications: NOTIFICATIONS
            .get()
            .map(NotificationClient::snapshot)
            .unwrap_or_default(),
        shelf_items: with_file_shelf(|shelf| shelf.items().to_vec()),
    }
}

pub(crate) fn refresh_cached_snapshots() {
    let snap = Arc::new(build_snapshots_now());
    if let Some(cell) = CACHED_SNAPS.get() {
        *cell.lock().unwrap_or_else(|p| p.into_inner()) = snap;
    } else {
        let _ = CACHED_SNAPS.set(Mutex::new(snap));
    }
}

pub(crate) fn cached_snapshots() -> Arc<ExpandedSnapshots> {
    if let Some(cell) = CACHED_SNAPS.get() {
        return Arc::clone(&*cell.lock().unwrap_or_else(|p| p.into_inner()));
    }
    refresh_cached_snapshots();
    CACHED_SNAPS
        .get()
        .map(|c| Arc::clone(&*c.lock().unwrap_or_else(|p| p.into_inner())))
        .unwrap_or_else(|| Arc::new(build_snapshots_now()))
}

pub(crate) fn active_collapsed_dims_from_snaps(
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) -> (i32, i32) {
    if settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst) {
        return (SLIM_COLLAPSED_WIDTH, SLIM_COLLAPSED_HEIGHT);
    }
    if NOTIF_ALERT_ACTIVE.load(Ordering::SeqCst) {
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
