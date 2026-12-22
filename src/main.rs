#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agents;
mod audio;
mod backdrop;
mod bluetooth;
mod brightness;
mod calendar;
mod capture;
mod clipboard;
mod controls;
mod dnd;
mod gpu;
mod i18n;
mod icons;
mod launcher;
mod lookup;
#[cfg(test)]
mod lyrics;
mod media;
mod modules;
mod net;
mod notifications;
mod privacy;
mod qr;
mod render;
mod settings;
mod shelf;
mod spectrum;
mod startup;
mod system;
#[cfg(test)]
mod tasks;
mod theme;
mod timer;
mod tools;
mod ui;
mod weather;

use agents::sample_local_agents;
use audio::{AudioAction, AudioClient, AudioSnapshot};
use backdrop::{BackdropManager, BackdropSyncSpec};
use bluetooth::BluetoothClient;
use brightness::{BrightnessAction, BrightnessClient};
use capture::{
    CaptureMode, CaptureOutcome, ColorPickResult, start_capture_session, take_latest_outcome,
};
use clipboard::ClipboardClient;
use controls::{ControlsAction, ControlsClient, FocusQueue};
use gpu::{GpuCompositor, ShaderBmpSpec, ShaderFrameParams, render_shader_bmp};
use icons::IconCache;
use launcher::{LaunchTarget, build_launch_index, execute_target, search_targets};
use lookup::{LookupClient, LookupStatus};
use media::{
    Availability, MediaClient, MediaSnapshot, PlaybackState, TransportAction,
    ensure_contrast_against_bg,
};
use modules::with_watchdog;
use notifications::NotificationClient;
use privacy::{PrivacyClient, read_lock_keys};
use render::{
    Renderer, SpringValue, adaptive_frame_interval_ms, colorref, render_to_bmp, rgb_from_colorref,
    scale_for_dpi,
};
use settings::{
    AccentMode, AnimationStyle, BackdropMaterial, CollapsedPillMode, EdgePosition,
    MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings, SpectrumStyle, TOP_GAP_PRESETS,
    next_scale_percent, next_top_gap_dip,
};
use shelf::{FileShelf, MAX_SHELF_ITEMS, ShelfItem, start_file_drag};
use spectrum::SpectrumClient;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use system::{BatteryStatus, SystemClient};
use timer::{CountdownTimer, FocusPhase, PomodoroTimer, Stopwatch};
use tools::{convert_text_query, evaluate_expression, format_calc_result};
#[cfg(test)]
use ui::paint_layered_overlay;
use ui::{
    ExpandedSnapshots, effective_theme, paint_layered_overlay_with_snaps, paint_morph_overlay,
    paint_overlay_surface_with_snaps,
};
use weather::{WeatherClient, WeatherSnapshot, WeatherStatus};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard,
    RemoveClipboardFormatListener, SetClipboardData,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT, OleInitialize, OleUninitialize};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, INFINITE, WaitForSingleObjectEx,
};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::Dialogs::{
    CC_RGBINIT, CHOOSECOLORW, ChooseColorW, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
    OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD,
    NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS_NAME: &str = "SuperiorIslandOverlay";
const HOTKEY_ID: i32 = 1;
const HOTKEY_LOOKUP_ID: i32 = 2;
const HOTKEY_GAME_HUD_ID: i32 = 3;
const HOTKEY_MIC_MUTE_ID: i32 = 4;
pub(crate) const SHADOW_PAD: i32 = 12;
pub(crate) const COLLAPSED_WIDTH: i32 = 204;
pub(crate) const EXPANDED_WIDTH: i32 = 496;
pub(crate) const COLLAPSED_HEIGHT: i32 = 42;
pub(crate) const EXPANDED_HEIGHT: i32 = 304;
pub(crate) const SLIM_COLLAPSED_WIDTH: i32 = 144;
const SLIM_COLLAPSED_HEIGHT: i32 = 30;
const GAME_HUD_WIDTH: i32 = 272;
const GAME_HUD_HEIGHT: i32 = 42;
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
const PROVIDER_TIMER_ID: usize = 2;
const COUNTDOWN_TIMER_ID: usize = 3;
const ANIMATION_TIMER_ID: usize = 5;
const AUDIO_ALERT_TIMER_ID: usize = 6;
const BT_ALERT_TIMER_ID: usize = 7;
const SPECTRUM_TIMER_ID: usize = 8;
const HOVER_OPEN_TIMER_ID: usize = 9;
const HOVER_CLOSE_TIMER_ID: usize = 10;
const TRIM_RAM_TIMER_ID: usize = 11;
const FOCUS_RECAP_TIMER_ID: usize = 12;
const HOVER_WATCH_TIMER_ID: usize = 13;
const PROVIDER_REFRESH_MS: u32 = 750;
const SYSTEM_REFRESH_MS: u32 = 1000;
const SPECTRUM_REFRESH_MS: u32 = 40;
const AUDIO_ALERT_MS: u32 = 2200;
const BT_ALERT_MS: u32 = 3200;
const WM_FOREGROUND_CHANGED: u32 = WM_APP + 1;
const WM_SHELF_OPEN_RESULT: u32 = WM_APP + 2;
const WM_TRAY_CALLBACK: u32 = WM_APP + 3;
const WM_ACTIVATE_EXISTING: u32 = WM_APP + 5;
const WM_PROVIDER_UPDATED: u32 = WM_APP + 6;
const WM_CAPTURE_FINISHED: u32 = WM_APP + 7;
const WM_SHELF_PICKED_PATHS: u32 = WM_APP + 8;
const WM_MOUSELEAVE: u32 = 0x02A3;
const TRAY_ICON_ID: u32 = 1;
const TRAY_SHOW_COMMAND: usize = 1001;
const TRAY_EXIT_COMMAND: usize = 1002;
const TRAY_FOCUS_COMMAND: usize = 1003;
const TRAY_CLICK_THROUGH_COMMAND: usize = 1004;
const TRAY_LOOKUP_COMMAND: usize = 1005;
const TRAY_GAME_HUD_COMMAND: usize = 1006;
const TRAY_PIN_COMMAND: usize = 1007;
const TRAY_HOVER_COMMAND: usize = 1008;
const TRAY_HIDE_ONLY_COMMAND: usize = 1009;
const TRAY_REMOVE_STARTUP_QUIT_COMMAND: usize = 1010;
const MENU_SCALE_BASE: usize = 1100;
const MENU_THEME_BASE: usize = 1200;
const MENU_SHAPE_BASE: usize = 1300;
const MENU_BACKDROP_BASE: usize = 1400;
const MENU_EDGE_BASE: usize = 1500;
const MENU_ANIM_BASE: usize = 1600;
const MENU_PILL_MODE_BASE: usize = 1700;
const MENU_TOP_GAP_BASE: usize = 1800;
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

const WEATHER_PRESET_CITIES: &[&str] = &[
    "Seattle", "New York", "London", "Tokyo", "Berlin", "Paris", "Delhi", "Sydney",
];

#[derive(Clone, Copy)]
struct ButtonRect {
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
pub(crate) const PREFS_NOTIF_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
pub(crate) const PREFS_SHELF_PERSIST_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
pub(crate) const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(20, 242, 107, 28);
pub(crate) const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(135, 242, 107, 28);
pub(crate) const PREFS_WEEKDAY_BUTTON: ButtonRect = ButtonRect::new(254, 242, 107, 28);
pub(crate) const PREFS_CLOCK_24H_BUTTON: ButtonRect = ButtonRect::new(369, 242, 107, 28);

pub(crate) const SHELL_TOP_GAP_BUTTON: ButtonRect = ButtonRect::new(340, 130, 136, 26);
pub(crate) const SHELL_EDGE_BUTTON: ButtonRect = ButtonRect::new(20, 166, 146, 28);
pub(crate) const SHELL_HOVER_BUTTON: ButtonRect = ButtonRect::new(175, 166, 146, 28);
pub(crate) const SHELL_SLIM_MAX_BUTTON: ButtonRect = ButtonRect::new(330, 166, 146, 28);
pub(crate) const SHELL_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 202, 146, 28);
pub(crate) const SHELL_AGENTS_BUTTON: ButtonRect = ButtonRect::new(175, 202, 146, 28);
pub(crate) const SHELL_FOCUS_BUTTON: ButtonRect = ButtonRect::new(330, 202, 146, 28);
pub(crate) const SHELL_HIDE_NOW_BUTTON: ButtonRect = ButtonRect::new(20, 240, 146, 28);
pub(crate) const SHELL_REMOVE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(175, 240, 146, 28);
pub(crate) const SHELL_QUIT_NOW_BUTTON: ButtonRect = ButtonRect::new(330, 240, 146, 28);

pub(crate) static EXPANDED: AtomicBool = AtomicBool::new(false);
pub(crate) static ACTIVE_TAB: AtomicU32 = AtomicU32::new(TAB_MEDIA);
static DPI: AtomicU32 = AtomicU32::new(96);
static FOREGROUND_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static FULLSCREEN_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_LOCK: AtomicBool = AtomicBool::new(false);
static SETTINGS: OnceLock<Mutex<Settings>> = OnceLock::new();
static RENDERER: OnceLock<Mutex<Renderer>> = OnceLock::new();
static MEDIA: OnceLock<MediaClient> = OnceLock::new();
static SPECTRUM: OnceLock<SpectrumClient> = OnceLock::new();
static WEATHER: OnceLock<WeatherClient> = OnceLock::new();
pub(crate) static LOOKUP: OnceLock<LookupClient> = OnceLock::new();
static BLUETOOTH: OnceLock<BluetoothClient> = OnceLock::new();
static BACKDROP: OnceLock<Mutex<Option<BackdropManager>>> = OnceLock::new();
static AUDIO: OnceLock<AudioClient> = OnceLock::new();
static CONTROLS: OnceLock<ControlsClient> = OnceLock::new();
static FOCUS_QUEUE: OnceLock<Mutex<FocusQueue>> = OnceLock::new();
static LAUNCH_INDEX: OnceLock<Vec<LaunchTarget>> = OnceLock::new();
pub(crate) static STYLE_THEME_SCROLL_PX: AtomicI32 = AtomicI32::new(0);
pub(crate) static SHELF_APP_PICKER_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static SHELF_APP_SCROLL: AtomicI32 = AtomicI32::new(0);
static MODAL_FILE_PICKER_ACTIVE: AtomicBool = AtomicBool::new(false);
static PENDING_SHELF_PATHS: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
static NEEDS_PRESENT: AtomicBool = AtomicBool::new(false);
static HAS_GPU_COMPOSITOR: AtomicBool = AtomicBool::new(false);
pub(crate) static LAST_BODY_ORIGIN_OFFSET: OnceLock<Mutex<(i32, i32)>> = OnceLock::new();
static LAST_BODY_SCREEN_RECT: OnceLock<Mutex<RECT>> = OnceLock::new();
static MONITOR_CACHE: OnceLock<Mutex<Option<CachedMonitorInfo>>> = OnceLock::new();

#[derive(Clone)]
struct CachedMonitorInfo {
    hmon: isize,
    work: RECT,
    device: String,
    hz: u32,
    captured_at: Instant,
}
static BRIGHTNESS: OnceLock<BrightnessClient> = OnceLock::new();
static CLIPBOARD: OnceLock<ClipboardClient> = OnceLock::new();
static FILE_SHELF: OnceLock<Mutex<FileShelf>> = OnceLock::new();
pub(crate) static ICON_CACHE: OnceLock<IconCache> = OnceLock::new();
static SYSTEM: OnceLock<SystemClient> = OnceLock::new();
static PRIVACY: OnceLock<PrivacyClient> = OnceLock::new();
static NOTIFICATIONS: OnceLock<NotificationClient> = OnceLock::new();
static COUNTDOWN: OnceLock<Mutex<CountdownTimer>> = OnceLock::new();
static POMODORO: OnceLock<Mutex<PomodoroTimer>> = OnceLock::new();
static STOPWATCH: OnceLock<Mutex<Stopwatch>> = OnceLock::new();
pub(crate) static TIMER_MODE: AtomicU32 = AtomicU32::new(TIMER_MODE_COUNTDOWN);
pub(crate) static STYLE_PAGE: AtomicU32 = AtomicU32::new(STYLE_PAGE_COLORS);
pub(crate) static CLIPBOARD_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static SETTINGS_SAVE_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static STARTUP_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
pub(crate) static SHELF_OPEN_ERROR: AtomicBool = AtomicBool::new(false);
static TRAY_ICON_ADDED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);

static ANIM_ACTIVE: AtomicBool = AtomicBool::new(false);
static HIGH_RES_TIMER_ON: AtomicBool = AtomicBool::new(false);
static ANIM_CURRENT_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
static ANIM_CURRENT_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
static ANIM_WIDTH_BITS: AtomicU32 = AtomicU32::new((COLLAPSED_WIDTH as f32).to_bits());
static ANIM_HEIGHT_BITS: AtomicU32 = AtomicU32::new((COLLAPSED_HEIGHT as f32).to_bits());
static CACHED_MONITOR_HZ: AtomicU32 = AtomicU32::new(60);
pub(crate) static PINNED_EXPANDED: AtomicBool = AtomicBool::new(false);
static HOVER_OPEN_ARMED: AtomicBool = AtomicBool::new(false);
static HOVER_CLOSE_ARMED: AtomicBool = AtomicBool::new(false);
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static HOVER_POS: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();
pub(crate) static SPRING_RIG: OnceLock<Mutex<SpringRig>> = OnceLock::new();
static LAYERED_BUFFER: OnceLock<Mutex<LayeredSurfaceCache>> = OnceLock::new();
static GPU_COMPOSITOR: OnceLock<Mutex<Option<GpuCompositor>>> = OnceLock::new();
static CACHED_SNAPS: OnceLock<Mutex<Arc<ExpandedSnapshots>>> = OnceLock::new();
static LAST_HWND_RECT: OnceLock<Mutex<(i32, i32, i32, i32)>> = OnceLock::new();
static START_INSTANT: OnceLock<Instant> = OnceLock::new();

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
    fn step(&mut self, dt_sec: f32, style: AnimationStyle) -> bool {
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
struct LayeredSurfaceCache {
    dc: isize,
    dib: isize,
    width: i32,
    height: i32,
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

static LAST_AUDIO_EVENT_SEQ: AtomicU64 = AtomicU64::new(0);
pub(crate) static AUDIO_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static AUDIO_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
pub(crate) static BT_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static BT_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static LAST_BT_ALERT_KEY: OnceLock<Mutex<Option<bluetooth::BluetoothAlert>>> = OnceLock::new();
static IS_SCRUBBING: AtomicBool = AtomicBool::new(false);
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
static OPENED_BY_HOVER: AtomicBool = AtomicBool::new(false);
static HOVER_OUTSIDE_TICKS: AtomicU32 = AtomicU32::new(0);
pub(crate) static MAXIMIZED_SLIM: AtomicBool = AtomicBool::new(false);
static SHELF_DRAG_CANDIDATE: OnceLock<Mutex<Option<(usize, i32, i32)>>> = OnceLock::new();
pub(crate) static FOCUS_RECAP_ACTIVE: AtomicBool = AtomicBool::new(false);
pub(crate) static FOCUS_RECAP_TEXT: OnceLock<Mutex<String>> = OnceLock::new();

fn wstr(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn with_focus_queue<T>(update: impl FnOnce(&mut FocusQueue) -> T) -> T {
    let queue = FOCUS_QUEUE.get_or_init(|| Mutex::new(FocusQueue::default()));
    let mut guard = queue.lock().unwrap_or_else(|p| p.into_inner());
    update(&mut guard)
}

fn should_display_alert_with_focus(hwnd: HWND, label: &str, urgent: bool) -> bool {
    if dnd_suppresses_alerts() {
        return false;
    }
    let allow = with_focus_queue(|queue| queue.should_display_or_defer(label, urgent));
    let count = with_focus_queue(|queue| queue.deferred_count());
    let active = with_focus_queue(|queue| queue.is_active());
    if let Some(controls) = CONTROLS.get() {
        controls.sync_focus_state(active, count);
    }
    let _ = hwnd;
    allow
}

fn toggle_focus_mode(hwnd: HWND) {
    let next = !settings_snapshot().is_some_and(|s| s.focus_mode);
    let _ = update_saved_settings(|s| s.focus_mode = next);
    let recap = with_focus_queue(|queue| queue.set_active(next));
    if let Some(controls) = CONTROLS.get() {
        controls.sync_focus_state(next, with_focus_queue(|q| q.deferred_count()));
    }
    if let Some(msg) = recap {
        *FOCUS_RECAP_TEXT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = msg;
        FOCUS_RECAP_ACTIVE.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetTimer(hwnd, FOCUS_RECAP_TIMER_ID, 3_500, None);
        }
    }
}

fn push_spark_sample(slot: &OnceLock<Mutex<VecDeque<u8>>>, val: u8) {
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

fn update_system_sparklines(sys: &system::SystemSnapshot) {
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

fn open_shelf_file_picker(hwnd: HWND) {
    if MODAL_FILE_PICKER_ACTIVE.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let filter: Vec<u16> = "All Files & Apps (*.*)\0*.*\0Documents\0*.docx;*.doc;*.pdf;*.pptx;*.ppt;*.xlsx;*.txt\0Media & Images\0*.png;*.jpg;*.jpeg;*.webp;*.bmp;*.mp3;*.wav;*.mp4;*.mkv\0Apps & Shortcuts\0*.exe;*.lnk;*.appref-ms;*.bat;*.cmd;*.url\0\0"
            .encode_utf16()
            .collect();
        let mut buf = vec![0u16; 8192];
        let title = wstr("Select Files or Apps for Shelf");
        let mut ofn = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: HWND::default(),
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NODEREFERENCELINKS,
            ..Default::default()
        };
        let picked = if unsafe { GetOpenFileNameW(&mut ofn) }.as_bool() {
            parse_ofn_multiselect_paths(&buf)
        } else {
            Vec::new()
        };
        MODAL_FILE_PICKER_ACTIVE.store(false, Ordering::SeqCst);
        if !picked.is_empty() {
            PENDING_SHELF_PATHS
                .get_or_init(|| Mutex::new(Vec::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .extend(picked);
            unsafe {
                let _ = PostMessageW(
                    HWND(hwnd_raw as *mut c_void),
                    WM_SHELF_PICKED_PATHS,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    });
}

fn parse_ofn_multiselect_paths(buf: &[u16]) -> Vec<PathBuf> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    while start < buf.len() {
        let len = buf[start..].iter().position(|&c| c == 0).unwrap_or(0);
        if len == 0 {
            break;
        }
        parts.push(String::from_utf16_lossy(&buf[start..start + len]));
        start += len + 1;
    }
    if parts.is_empty() {
        return Vec::new();
    }
    if parts.len() == 1 {
        return vec![PathBuf::from(&parts[0])];
    }
    let dir = PathBuf::from(&parts[0]);
    parts[1..].iter().map(|name| dir.join(name)).collect()
}

fn dnd_suppresses_alerts() -> bool {
    settings_snapshot().is_some_and(|s| s.respect_dnd) && dnd::query_dnd_status().active
}

unsafe fn choose_custom_accent(hwnd: HWND, initial: u32) -> Option<u32> {
    let mut custom_colors = [COLORREF(0); 16];
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: hwnd,
        rgbResult: colorref(initial),
        lpCustColors: custom_colors.as_mut_ptr(),
        Flags: CC_RGBINIT,
        ..Default::default()
    };
    if unsafe { ChooseColorW(&mut dialog) }.as_bool() {
        Some(rgb_from_colorref(dialog.rgbResult))
    } else {
        None
    }
}

fn eff_dpi() -> u32 {
    let base_dpi = DPI.load(Ordering::SeqCst).max(96);
    let scale_pct = settings_snapshot()
        .map(|s| s.scale_percent.clamp(75, 150))
        .unwrap_or(100);
    ((base_dpi * scale_pct + 50) / 100).max(72)
}

fn dip(value: i32) -> i32 {
    scale_for_dpi(value, eff_dpi())
}

fn unscale(value: i32) -> i32 {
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

fn compute_idle_width_dip(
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

fn active_collapsed_dims() -> (i32, i32) {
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

fn window_height(expanded: bool) -> i32 {
    if expanded {
        EXPANDED_HEIGHT
    } else if settings_snapshot().is_some_and(|s| s.slim_on_maximized)
        && MAXIMIZED_SLIM.load(Ordering::SeqCst)
    {
        SLIM_COLLAPSED_HEIGHT
    } else {
        COLLAPSED_HEIGHT
    }
}

fn window_width(expanded: bool) -> i32 {
    if expanded {
        EXPANDED_WIDTH
    } else {
        active_collapsed_dims().0
    }
}

fn current_dimensions_dip_f() -> (f32, f32) {
    if ANIM_ACTIVE.load(Ordering::SeqCst) {
        (
            f32::from_bits(ANIM_WIDTH_BITS.load(Ordering::SeqCst)),
            f32::from_bits(ANIM_HEIGHT_BITS.load(Ordering::SeqCst)),
        )
    } else {
        let (w, h) = current_dimensions_dip();
        (w as f32, h as f32)
    }
}

fn current_dimensions_dip() -> (i32, i32) {
    if ANIM_ACTIVE.load(Ordering::SeqCst) {
        (
            ANIM_CURRENT_W.load(Ordering::SeqCst),
            ANIM_CURRENT_H.load(Ordering::SeqCst),
        )
    } else {
        let expanded = EXPANDED.load(Ordering::SeqCst);
        if expanded {
            (EXPANDED_WIDTH, EXPANDED_HEIGHT)
        } else {
            active_collapsed_dims()
        }
    }
}

fn rect_covers_monitor(window: RECT, monitor: RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

fn is_shell_desktop_class(class_name: &str) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .iter()
    .any(|shell_class| class_name.eq_ignore_ascii_case(shell_class))
}

fn should_suppress_for_fullscreen(
    suppression_enabled: bool,
    shell_desktop_foreground: bool,
    foreground_covers_monitor: bool,
) -> bool {
    suppression_enabled && !shell_desktop_foreground && foreground_covers_monitor
}

fn compute_overlay_origin_for_edge(
    work: RECT,
    width_px: i32,
    height_px: i32,
    edge: EdgePosition,
    inset_px: i32,
    offset_px: i32,
) -> (i32, i32) {
    match edge {
        EdgePosition::Top => {
            let min_x = work.left;
            let max_x = (work.right - width_px).max(work.left);
            let centered = work.left + (work.right - work.left - width_px).max(0) / 2;
            (
                (centered + offset_px).clamp(min_x, max_x),
                work.top + inset_px,
            )
        }
        EdgePosition::Bottom => {
            let min_x = work.left;
            let max_x = (work.right - width_px).max(work.left);
            let centered = work.left + (work.right - work.left - width_px).max(0) / 2;
            (
                (centered + offset_px).clamp(min_x, max_x),
                (work.bottom - height_px - inset_px).max(work.top),
            )
        }
        EdgePosition::Left => {
            let min_y = work.top;
            let max_y = (work.bottom - height_px).max(work.top);
            let centered_y = work.top + (work.bottom - work.top - height_px).max(0) / 2;
            (
                work.left + inset_px,
                (centered_y + offset_px).clamp(min_y, max_y),
            )
        }
        EdgePosition::Right => {
            let min_y = work.top;
            let max_y = (work.bottom - height_px).max(work.top);
            let centered_y = work.top + (work.bottom - work.top - height_px).max(0) / 2;
            (
                (work.right - width_px - inset_px).max(work.left),
                (centered_y + offset_px).clamp(min_y, max_y),
            )
        }
    }
}

#[cfg(test)]
fn compute_overlay_origin(
    work: RECT,
    width_px: i32,
    top_offset_px: i32,
    x_offset_px: i32,
) -> (i32, i32) {
    compute_overlay_origin_for_edge(
        work,
        width_px,
        COLLAPSED_HEIGHT,
        EdgePosition::Top,
        top_offset_px,
        x_offset_px,
    )
}

fn invalidate_monitor_cache() {
    if let Some(slot) = MONITOR_CACHE.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = None;
    }
}

unsafe fn target_monitor_info(
    overlay: HWND,
    follow_mode: MonitorFollowMode,
) -> Option<(RECT, String, u32)> {
    unsafe {
        let monitor = match follow_mode {
            MonitorFollowMode::MouseCursor => {
                let mut cursor = POINT::default();
                if GetCursorPos(&mut cursor).is_ok() {
                    MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
                } else {
                    MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
                }
            }
            MonitorFollowMode::ForegroundWindow => {
                let foreground = GetForegroundWindow();
                if foreground.0.is_null() || foreground == overlay {
                    MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
                } else {
                    MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
                }
            }
        };
        if monitor.0.is_null() {
            return None;
        }
        let hmon = monitor.0 as isize;
        let cache_slot = MONITOR_CACHE.get_or_init(|| Mutex::new(None));
        if let Ok(guard) = cache_slot.lock()
            && let Some(ref cached) = *guard
            && cached.hmon == hmon
            && cached.captured_at.elapsed() < Duration::from_secs(1)
        {
            return Some((cached.work, cached.device.clone(), cached.hz));
        }

        let mut info = MONITORINFOEXW {
            monitorInfo: MONITORINFO {
                cbSize: size_of::<MONITORINFOEXW>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, (&mut info as *mut MONITORINFOEXW).cast()).as_bool() {
            return None;
        }
        let device_len = info
            .szDevice
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(info.szDevice.len());
        let device_name = String::from_utf16_lossy(&info.szDevice[..device_len]);
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let hz = if !device_name.is_empty() {
            let wide_dev = wstr(&device_name);
            if EnumDisplaySettingsW(PCWSTR(wide_dev.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode)
                .as_bool()
            {
                mode.dmDisplayFrequency
            } else {
                60
            }
        } else {
            60
        };
        if let Ok(mut guard) = cache_slot.lock() {
            *guard = Some(CachedMonitorInfo {
                hmon,
                work: info.monitorInfo.rcWork,
                device: device_name.clone(),
                hz,
                captured_at: Instant::now(),
            });
        }
        Some((info.monitorInfo.rcWork, device_name, hz))
    }
}

fn set_high_res_timer(enable: bool) {
    let was = HIGH_RES_TIMER_ON.swap(enable, Ordering::SeqCst);
    if enable && !was {
        unsafe {
            let _ = timeBeginPeriod(1);
        }
    } else if !enable && was {
        unsafe {
            let _ = timeEndPeriod(1);
        }
    }
}

fn shader_time_seconds() -> f32 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_secs_f32()
}

fn should_drive_vsync_frames(settings: &Settings) -> bool {
    if ANIM_ACTIVE.load(Ordering::SeqCst) {
        return true;
    }
    if !settings.reduced_motion && settings.theme.effect.is_animated() {
        return true;
    }
    let expanded = EXPANDED.load(Ordering::SeqCst);
    SPECTRUM.get().is_some()
        && MEDIA
            .get()
            .is_some_and(|m| m.snapshot().playback == PlaybackState::Playing)
        && settings.spectrum_style != SpectrumStyle::Off
        && (!expanded || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA)
}

unsafe fn origin_from_monitor(
    monitor_info: Option<&(RECT, String, u32)>,
    settings: &Settings,
    w_px: i32,
    h_px: i32,
) -> (i32, i32) {
    let top_offset = dip(settings.effective_top_gap_dip());
    monitor_info
        .map(|(work, device, _)| {
            let offset_px = dip(settings.monitor_offset_dip(device));
            compute_overlay_origin_for_edge(*work, w_px, h_px, settings.edge, top_offset, offset_px)
        })
        .unwrap_or_else(|| unsafe { ((GetSystemMetrics(SM_CXSCREEN) - w_px) / 2, top_offset) })
}

unsafe fn present_overlay(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    let snaps = cached_snapshots();
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let anim_active = ANIM_ACTIVE.load(Ordering::SeqCst);
    let (body_w_f, body_h_f) = current_dimensions_dip_f();
    let body_w_dip = body_w_f.round() as i32;
    let body_h_dip = body_h_f.round() as i32;

    // Keep HWND + DComp canvas constant-sized across morphs (ZERO per-frame SetWindowPos stalls).
    let use_fixed_canvas = HAS_GPU_COMPOSITOR.load(Ordering::Acquire)
        && (anim_active || expanded || LOOKUP_UI_OPEN.load(Ordering::SeqCst));
    let (coll_w_dip, coll_h_dip) = active_collapsed_dims_from_snaps(&settings, &snaps);
    let (canvas_w_dip, canvas_h_dip) = if use_fixed_canvas {
        (
            EXPANDED_WIDTH.max(coll_w_dip).max(body_w_dip),
            EXPANDED_HEIGHT.max(coll_h_dip).max(body_h_dip),
        )
    } else {
        (body_w_dip, body_h_dip)
    };

    let total_w_dip = canvas_w_dip + SHADOW_PAD * 2;
    let total_h_dip = canvas_h_dip + SHADOW_PAD * 2;
    let eff = eff_dpi();
    let scale = eff as f32 / 96.0;
    let win_w = scale_for_dpi(total_w_dip, eff).max(1);
    let win_h = scale_for_dpi(total_h_dip, eff).max(1);
    let pad_px = scale_for_dpi(SHADOW_PAD, eff);
    let canvas_w_px = scale_for_dpi(canvas_w_dip, eff).max(1);
    let canvas_h_px = scale_for_dpi(canvas_h_dip, eff).max(1);
    let body_w_px = (body_w_f * scale).max(1.0);
    let body_h_px = (body_h_f * scale).max(1.0);

    let mon_info = unsafe { target_monitor_info(hwnd, settings.follow_mode) };
    let (canvas_body_x, canvas_body_y) =
        unsafe { origin_from_monitor(mon_info.as_ref(), &settings, canvas_w_px, canvas_h_px) };
    let win_x = canvas_body_x - pad_px;
    let win_y = canvas_body_y - pad_px;
    let (body_x, body_y) = unsafe {
        origin_from_monitor(
            mon_info.as_ref(),
            &settings,
            body_w_px.round() as i32,
            body_h_px.round() as i32,
        )
    };
    let rel_body_x_px = (body_x - win_x) as f32;
    let rel_body_y_px = (body_y - win_y) as f32;
    let delta_dip_x = unscale(body_x - canvas_body_x);
    let delta_dip_y = unscale(body_y - canvas_body_y);

    *LAST_BODY_ORIGIN_OFFSET
        .get_or_init(|| Mutex::new((0, 0)))
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = (delta_dip_x, delta_dip_y);
    *LAST_BODY_SCREEN_RECT
        .get_or_init(|| Mutex::new(RECT::default()))
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = RECT {
        left: body_x,
        top: body_y,
        right: body_x + body_w_px.round() as i32,
        bottom: body_y + body_h_px.round() as i32,
    };

    let mut gpu_rendered = false;
    if let Some(gpu_slot) = GPU_COMPOSITOR.get()
        && let Ok(mut guard) = gpu_slot.lock()
        && let Some(ref mut gpu) = *guard
        && gpu.ensure_capacity(win_w as u32, win_h as u32)
    {
        let (cap_w, cap_h) = gpu.capacity();
        let (expand_mix, hover_glow) = SPRING_RIG
            .get()
            .and_then(|m| {
                m.lock().ok().map(|r| {
                    (
                        (r.expand_mix.value / 100.0).clamp(0.0, 1.0),
                        (r.hover_glow.value / 100.0).clamp(0.0, 1.0),
                    )
                })
            })
            .unwrap_or((if expanded { 1.0 } else { 0.0 }, 0.0));
        let theme = effective_theme(&settings, &snaps.media);
        let radius_dip = (settings.shape.corner_radius_dip() as f32).min(body_h_f * 0.5);
        let radius_px = radius_dip * scale;
        let glass_alpha = if settings.backdrop_material == BackdropMaterial::None {
            theme.glass_alpha()
        } else {
            (theme.glass_alpha() - 0.10).clamp(0.42, 0.86)
        };
        let params = ShaderFrameParams::build(
            cap_w,
            cap_h,
            win_w,
            win_h,
            rel_body_x_px,
            rel_body_y_px,
            body_w_px,
            body_h_px,
            radius_px,
            shader_time_seconds(),
            expand_mix,
            hover_glow,
            snaps.spectrum.peak.clamp(0.0, 1.0),
            settings.shape == OverlayShape::Notch && settings.edge == EdgePosition::Top,
            theme,
            Some(glass_alpha),
        );

        let rect_slot = LAST_HWND_RECT.get_or_init(|| Mutex::new((0, 0, 0, 0)));
        let (rect_changed, growing) = {
            let mut prev = rect_slot.lock().unwrap_or_else(|p| p.into_inner());
            let changed = *prev != (win_x, win_y, win_w, win_h);
            let grow = win_w > prev.2 || win_h > prev.3;
            *prev = (win_x, win_y, win_w, win_h);
            (changed, grow)
        };
        let swp_flags =
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW | SWP_NOCOPYBITS | SWP_NOSENDCHANGING;

        // Grow window bounds BEFORE presenting so expanding edges are never clipped.
        if rect_changed && growing {
            unsafe {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, win_w, win_h, swp_flags);
            }
        }
        let origin_x_dip = (SHADOW_PAD + delta_dip_x) as f32;
        let origin_y_dip = (SHADOW_PAD + delta_dip_y) as f32;
        let ok = gpu
            .render_and_present(eff, &params, |surface| {
                surface.set_origin(origin_x_dip, origin_y_dip);
                paint_morph_overlay(
                    surface, body_w_dip, body_h_dip, expand_mix, &settings, &snaps, theme,
                );
            })
            .is_ok();
        // Shrink window bounds AFTER presenting so the old wide buffer is never cropped first.
        if ok && rect_changed && !growing {
            unsafe {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, win_w, win_h, swp_flags);
            }
        }
        gpu_rendered = ok;
    }

    if !gpu_rendered {
        let cache = LAYERED_BUFFER.get_or_init(|| Mutex::new(LayeredSurfaceCache::default()));
        let mut cache = cache.lock().unwrap_or_else(|p| p.into_inner());
        unsafe {
            if cache.dc == 0 {
                let mem = CreateCompatibleDC(HDC::default());
                cache.dc = mem.0 as isize;
            }
            if cache.dc == 0 {
                return;
            }
            let mem_dc = HDC(cache.dc as *mut c_void);
            if cache.width != win_w || cache.height != win_h || cache.dib == 0 {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: win_w,
                        biHeight: -win_h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits: *mut c_void = std::ptr::null_mut();
                if let Ok(new_dib) =
                    CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                {
                    let old_obj = SelectObject(mem_dc, new_dib);
                    if cache.dib != 0 {
                        let _ = DeleteObject(HBITMAP(cache.dib as *mut c_void));
                    } else if !old_obj.0.is_null() {
                        let _ = old_obj;
                    }
                    cache.dib = new_dib.0 as isize;
                    cache.width = win_w;
                    cache.height = win_h;
                }
            }
            if cache.dib == 0 {
                return;
            }
            {
                let renderer = RENDERER.get_or_init(|| Mutex::new(Renderer::default()));
                let mut renderer = renderer.lock().unwrap_or_else(|p| p.into_inner());
                renderer.render_hdc(mem_dc, total_w_dip, total_h_dip, eff, |surface| {
                    paint_layered_overlay_with_snaps(
                        surface, body_w_dip, body_h_dip, SHADOW_PAD, expanded, &settings, &snaps,
                    );
                });
            }
            let pt_dst = POINT { x: win_x, y: win_y };
            let sz = SIZE {
                cx: win_w,
                cy: win_h,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&pt_dst),
                Some(&sz),
                mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
        drop(cache);
    }
    let body_w_px = body_w_px.round() as i32;
    let body_h_px = body_h_px.round() as i32;
    unsafe {
        sync_backdrop(hwnd, body_x, body_y, body_w_px, body_h_px);
    }
}

unsafe fn repaint_overlay(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd).as_bool() } {
        if HAS_GPU_COMPOSITOR.load(Ordering::Acquire) {
            NEEDS_PRESENT.store(true, Ordering::Release);
        } else {
            unsafe { present_overlay(hwnd) };
        }
    }
}

unsafe fn sync_backdrop(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
    let Some(holder) = BACKDROP.get() else {
        return;
    };
    let Ok(mut guard) = holder.lock() else {
        return;
    };
    let Some(manager) = guard.as_mut() else {
        return;
    };
    let settings = settings_snapshot().unwrap_or_default();
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() }
        && !FULLSCREEN_SUPPRESSED.load(Ordering::SeqCst)
        && !SESSION_LOCKED.load(Ordering::SeqCst);
    // Keep DWM SetWindowRgn / companion blur off while animating so open/close stays 60+ FPS,
    // and keep Liquid Glass purely DComp-translucent unless the user picks Blur/Acrylic.
    let live_mat = if ANIM_ACTIVE.load(Ordering::SeqCst) {
        BackdropMaterial::None
    } else {
        settings.backdrop_material
    };
    let rect = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    manager.sync(BackdropSyncSpec {
        overlay_hwnd: hwnd,
        rect,
        dpi: eff_dpi(),
        shape: settings.shape,
        material: live_mat,
        tint_rgb: settings.theme.surface,
        visible,
    });
}

unsafe fn position_overlay(hwnd: HWND) {
    unsafe { present_overlay(hwnd) };
}

unsafe fn set_window_shape(_hwnd: HWND, _expanded: bool) {}

unsafe fn update_click_through_style(hwnd: HWND) {
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let lookup_open = LOOKUP_UI_OPEN.load(Ordering::SeqCst);
    let settings = settings_snapshot().unwrap_or_default();
    let slim_max = settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst);
    let click_through = !expanded && !lookup_open && (settings.click_through_collapsed || slim_max);
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let next = if click_through {
            current | WS_EX_TRANSPARENT.0
        } else {
            current & !WS_EX_TRANSPARENT.0
        };
        if next != current {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
        }
    }
}

unsafe fn kick_animation(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    if settings.reduced_motion {
        let expanded = EXPANDED.load(Ordering::SeqCst);
        let tw = window_width(expanded);
        let th = window_height(expanded);
        {
            let mut rig = SPRING_RIG
                .get_or_init(|| Mutex::new(SpringRig::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            rig.width.snap(tw as f32);
            rig.height.snap(th as f32);
            rig.expand_mix.snap(if expanded { 100.0 } else { 0.0 });
            rig.tab_pill_slot
                .snap(ACTIVE_TAB.load(Ordering::SeqCst) as f32 * 100.0);
            rig.tab_slide_px.snap(0.0);
            rig.last_tick = Instant::now();
        }
        ANIM_ACTIVE.store(false, Ordering::SeqCst);
        ANIM_CURRENT_W.store(tw, Ordering::SeqCst);
        ANIM_CURRENT_H.store(th, Ordering::SeqCst);
        ANIM_WIDTH_BITS.store((tw as f32).to_bits(), Ordering::SeqCst);
        ANIM_HEIGHT_BITS.store((th as f32).to_bits(), Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
            present_overlay(hwnd);
        }
        return;
    }

    if !ANIM_ACTIVE.swap(true, Ordering::SeqCst) {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        rig.last_tick = Instant::now();
    }
    let has_gpu = GPU_COMPOSITOR
        .get()
        .is_some_and(|m| m.lock().is_ok_and(|g| g.is_some()));
    if has_gpu {
        set_high_res_timer(true);
    } else {
        let monitor_hz = unsafe { target_monitor_info(hwnd, settings.follow_mode) }
            .map(|(_, _, hz)| hz)
            .unwrap_or(60);
        let interval_ms = adaptive_frame_interval_ms(monitor_hz, settings.target_fps);
        unsafe {
            let _ = SetTimer(hwnd, ANIMATION_TIMER_ID, interval_ms, None);
        }
    }
}

unsafe fn trigger_tab_transition(hwnd: HWND, prev_tab: u32, next_tab: u32) {
    let dir = if next_tab >= prev_tab {
        1.0_f32
    } else {
        -1.0_f32
    };
    {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        rig.tab_pill_slot.set_target(next_tab as f32 * 100.0);
        rig.tab_slide_px.value = dir * 28.0;
        rig.tab_slide_px.velocity = 0.0;
        rig.tab_slide_px.set_target(0.0);
    }
    unsafe { kick_animation(hwnd) };
}

unsafe fn trigger_subpage_slide(hwnd: HWND, dir: i32) {
    let d = if dir >= 0 { 1.0_f32 } else { -1.0_f32 };
    {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        rig.tab_slide_px.value = d * 22.0;
        rig.tab_slide_px.velocity = 0.0;
        rig.tab_slide_px.set_target(0.0);
    }
    unsafe { kick_animation(hwnd) };
}

unsafe fn cursor_inside_overlay_body(hwnd: HWND, margin_dip: i32) -> bool {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
        let pad = dip(margin_dip);
        if let Some(slot) = LAST_BODY_SCREEN_RECT.get()
            && let Ok(guard) = slot.lock()
            && guard.right > guard.left
            && guard.bottom > guard.top
        {
            return pt.x >= guard.left - pad
                && pt.x < guard.right + pad
                && pt.y >= guard.top - pad
                && pt.y < guard.bottom + pad;
        }
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return false;
        }
        let sp = dip(SHADOW_PAD).saturating_sub(pad);
        pt.x >= wr.left + sp && pt.x < wr.right - sp && pt.y >= wr.top + sp && pt.y < wr.bottom - sp
    }
}

unsafe fn begin_expand_transition(hwnd: HWND, target_expanded: bool) {
    EXPANDED.store(target_expanded, Ordering::SeqCst);
    HOVER_OUTSIDE_TICKS.store(0, Ordering::SeqCst);
    if !target_expanded {
        OPENED_BY_HOVER.store(false, Ordering::SeqCst);
        PINNED_EXPANDED.store(false, Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(hwnd, HOVER_WATCH_TIMER_ID);
            let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
            HOVER_CLOSE_ARMED.store(false, Ordering::SeqCst);
            let _ = SetTimer(hwnd, TRIM_RAM_TIMER_ID, 3_000, None);
        }
    } else {
        unsafe {
            let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
            let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
            HOVER_CLOSE_ARMED.store(false, Ordering::SeqCst);
            let _ = SetTimer(hwnd, HOVER_WATCH_TIMER_ID, 80, None);
        }
    }
    unsafe {
        update_click_through_style(hwnd);
    }
    let target_w = window_width(target_expanded);
    let target_h = window_height(target_expanded);
    {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        rig.width.set_target(target_w as f32);
        rig.height.set_target(target_h as f32);
        rig.expand_mix
            .set_target(if target_expanded { 100.0 } else { 0.0 });
        if !target_expanded {
            rig.hover_glow.set_target(0.0);
        }
        rig.tab_pill_slot
            .set_target(ACTIVE_TAB.load(Ordering::SeqCst) as f32 * 100.0);
    }
    unsafe { kick_animation(hwnd) };
}

unsafe fn step_expand_animation(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    let (cur_w, cur_h, cur_wf, cur_hf, still_moving) = if ANIM_ACTIVE.load(Ordering::SeqCst) {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let dt = now.duration_since(rig.last_tick).as_secs_f32();
        rig.last_tick = now;
        let moving = rig.step(dt, settings.animation_style);
        let wf = rig.width.value.clamp(40.0, 900.0);
        let hf = rig.height.value.clamp(24.0, 600.0);
        (wf.round() as i32, hf.round() as i32, wf, hf, moving)
    } else {
        let expanded = EXPANDED.load(Ordering::SeqCst);
        let w = window_width(expanded);
        let h = window_height(expanded);
        (w, h, w as f32, h as f32, false)
    };
    ANIM_CURRENT_W.store(cur_w, Ordering::SeqCst);
    ANIM_CURRENT_H.store(cur_h, Ordering::SeqCst);
    ANIM_WIDTH_BITS.store(cur_wf.to_bits(), Ordering::SeqCst);
    ANIM_HEIGHT_BITS.store(cur_hf.to_bits(), Ordering::SeqCst);
    if !still_moving && ANIM_ACTIVE.load(Ordering::SeqCst) {
        ANIM_ACTIVE.store(false, Ordering::SeqCst);
        let tw = window_width(EXPANDED.load(Ordering::SeqCst));
        let th = window_height(EXPANDED.load(Ordering::SeqCst));
        ANIM_CURRENT_W.store(tw, Ordering::SeqCst);
        ANIM_CURRENT_H.store(th, Ordering::SeqCst);
        ANIM_WIDTH_BITS.store((tw as f32).to_bits(), Ordering::SeqCst);
        ANIM_HEIGHT_BITS.store((th as f32).to_bits(), Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
        }
    }
    if !should_drive_vsync_frames(&settings) {
        set_high_res_timer(false);
    }
    unsafe { present_overlay(hwnd) };
}

unsafe fn foreground_is_fullscreen(overlay: HWND) -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() || foreground == overlay {
            return false;
        }
        if foreground == GetDesktopWindow() || foreground == GetShellWindow() {
            return false;
        }
        let mut class_buffer = [0u16; 64];
        let class_length = GetClassNameW(foreground, &mut class_buffer);
        let shell_class = class_length > 0
            && is_shell_desktop_class(&String::from_utf16_lossy(
                &class_buffer[..class_length as usize],
            ));
        let monitor = MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let mut client = RECT::default();
        let mut origin = POINT::default();
        let covers_monitor = GetMonitorInfoW(monitor, &mut info).as_bool()
            && GetClientRect(foreground, &mut client).is_ok()
            && ClientToScreen(foreground, &mut origin).as_bool()
            && rect_covers_monitor(
                RECT {
                    left: client.left + origin.x,
                    top: client.top + origin.y,
                    right: client.right + origin.x,
                    bottom: client.bottom + origin.y,
                },
                info.rcMonitor,
            );
        should_suppress_for_fullscreen(true, shell_class, covers_monitor)
    }
}

unsafe fn foreground_is_maximized(overlay: HWND) -> bool {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() || foreground == overlay {
            return false;
        }
        if foreground == GetDesktopWindow() || foreground == GetShellWindow() {
            return false;
        }
        let mut class_buffer = [0u16; 64];
        let class_length = GetClassNameW(foreground, &mut class_buffer);
        if class_length > 0
            && is_shell_desktop_class(&String::from_utf16_lossy(
                &class_buffer[..class_length as usize],
            ))
        {
            return false;
        }
        let mut wp = WINDOWPLACEMENT {
            length: size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        GetWindowPlacement(foreground, &mut wp).is_ok() && wp.showCmd == SW_SHOWMAXIMIZED.0 as u32
    }
}

unsafe fn update_fullscreen_state(hwnd: HWND) {
    unsafe {
        let max_slim = settings_snapshot().is_some_and(|s| s.slim_on_maximized)
            && foreground_is_maximized(hwnd);
        if MAXIMIZED_SLIM.swap(max_slim, Ordering::SeqCst) != max_slim
            && !EXPANDED.load(Ordering::SeqCst)
        {
            update_click_through_style(hwnd);
            set_window_shape(hwnd, false);
        }
        let suppress = settings_snapshot()
            .map(|settings| settings.fullscreen_hidden)
            .unwrap_or(true)
            && foreground_is_fullscreen(hwnd);
        if suppress {
            if !FULLSCREEN_SUPPRESSED.swap(true, Ordering::SeqCst) {
                WAS_VISIBLE_BEFORE_FULLSCREEN
                    .store(IsWindowVisible(hwnd).as_bool(), Ordering::SeqCst);
            }
            if IsWindowVisible(hwnd).as_bool() {
                update_active_provider_timer(hwnd, false);
                sync_spectrum_gate(hwnd, false);
                let _ = ShowWindow(hwnd, SW_HIDE);
                sync_backdrop(hwnd, 0, 0, 1, 1);
            }
            return;
        }

        position_overlay(hwnd);
        if FULLSCREEN_SUPPRESSED.swap(false, Ordering::SeqCst)
            && WAS_VISIBLE_BEFORE_FULLSCREEN.swap(false, Ordering::SeqCst)
        {
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        }
    }
}

unsafe fn update_session_lock_state(hwnd: HWND, locked: bool) {
    unsafe {
        if locked {
            if !SESSION_LOCKED.swap(true, Ordering::SeqCst) {
                WAS_VISIBLE_BEFORE_LOCK.store(IsWindowVisible(hwnd).as_bool(), Ordering::SeqCst);
            }
            if IsWindowVisible(hwnd).as_bool() {
                update_active_provider_timer(hwnd, false);
                sync_spectrum_gate(hwnd, false);
                let _ = ShowWindow(hwnd, SW_HIDE);
                sync_backdrop(hwnd, 0, 0, 1, 1);
            }
        } else if SESSION_LOCKED.swap(false, Ordering::SeqCst)
            && WAS_VISIBLE_BEFORE_LOCK.swap(false, Ordering::SeqCst)
        {
            position_overlay(hwnd);
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            update_fullscreen_state(hwnd);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        }
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let raw_hwnd = FOREGROUND_HOOK_HWND.load(Ordering::SeqCst);
        let relevant = event == EVENT_SYSTEM_FOREGROUND
            || (event == EVENT_OBJECT_LOCATIONCHANGE
                && object == OBJID_WINDOW.0
                && child == CHILDID_SELF as i32
                && unsafe { window == GetForegroundWindow() });
        if raw_hwnd != 0 && relevant {
            unsafe {
                let hwnd = HWND(raw_hwnd as *mut c_void);
                let _ = PostMessageW(hwnd, WM_FOREGROUND_CHANGED, WPARAM(0), LPARAM(0));
            }
        }
    }));
}

unsafe fn update_active_provider_timer(hwnd: HWND, enabled: bool) {
    unsafe {
        let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
        let settings = settings_snapshot().unwrap_or_default();
        let pill_mode = effective_pill_mode(&settings);
        let collapsed_sys = !enabled
            && matches!(
                pill_mode,
                CollapsedPillMode::Telemetry | CollapsedPillMode::NetSpeed
            );
        let collapsed_weather = !enabled && pill_mode == CollapsedPillMode::Weather;
        let provider_active = matches!(active_tab, TAB_MEDIA | TAB_VOLUME | TAB_SYSTEM | TAB_PLAN);
        if ((enabled && provider_active) || collapsed_sys || collapsed_weather)
            && IsWindowVisible(hwnd).as_bool()
        {
            let interval = if active_tab == TAB_SYSTEM || collapsed_sys {
                SYSTEM_REFRESH_MS
            } else {
                PROVIDER_REFRESH_MS
            };
            if SetTimer(hwnd, PROVIDER_TIMER_ID, interval, None) == 0 {
                eprintln!("Could not start the provider refresh timer.");
            }
            refresh_active_provider(hwnd);
        } else {
            let _ = KillTimer(hwnd, PROVIDER_TIMER_ID);
        }
        sync_spectrum_gate(hwnd, enabled);
    }
}

unsafe fn sync_spectrum_gate(hwnd: HWND, expanded: bool) {
    let settings = settings_snapshot().unwrap_or_default();
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() }
        && !FULLSCREEN_SUPPRESSED.load(Ordering::SeqCst)
        && !SESSION_LOCKED.load(Ordering::SeqCst);
    let playing = MEDIA
        .get()
        .is_some_and(|m| m.snapshot().playback == PlaybackState::Playing);
    let tab_wants = !expanded || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA;
    let active = visible
        && playing
        && tab_wants
        && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
        && effective_pill_mode(&settings) == CollapsedPillMode::ClockMedia
        && settings.spectrum_style != SpectrumStyle::Off;
    if let Some(spectrum) = SPECTRUM.get() {
        spectrum.set_active(active);
    }
    let has_gpu = GPU_COMPOSITOR
        .get()
        .is_some_and(|m| m.lock().is_ok_and(|g| g.is_some()));
    unsafe {
        if active && !has_gpu {
            let _ = SetTimer(hwnd, SPECTRUM_TIMER_ID, SPECTRUM_REFRESH_MS, None);
        } else {
            let _ = KillTimer(hwnd, SPECTRUM_TIMER_ID);
        }
    }
    if should_drive_vsync_frames(&settings) {
        set_high_res_timer(true);
    } else if !ANIM_ACTIVE.load(Ordering::SeqCst) {
        set_high_res_timer(false);
    }
}

fn window_monitor_id(hwnd: HWND) -> isize {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize }
}

fn refresh_active_provider(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    if !EXPANDED.load(Ordering::SeqCst) {
        match effective_pill_mode(&settings) {
            CollapsedPillMode::Telemetry | CollapsedPillMode::NetSpeed => {
                if let Some(system) = SYSTEM.get() {
                    system.refresh();
                }
                return;
            }
            CollapsedPillMode::Weather => {
                if let Some(weather) = WEATHER.get() {
                    weather.configure(true, &settings.weather_city);
                }
                return;
            }
            CollapsedPillMode::Battery => {
                if let Some(system) = SYSTEM.get() {
                    system.refresh();
                }
                return;
            }
            CollapsedPillMode::ClockMedia => {}
        }
    }
    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => {
            if let Some(media) = MEDIA.get() {
                media.refresh();
            }
        }
        TAB_VOLUME => {
            if let Some(audio) = AUDIO.get() {
                audio.refresh();
            }
            if let Some(controls) = CONTROLS.get() {
                controls.refresh();
            }
            if let Some(brightness) = BRIGHTNESS.get() {
                brightness.refresh(window_monitor_id(hwnd));
            }
        }
        TAB_SYSTEM => {
            if let Some(system) = SYSTEM.get() {
                system.refresh();
            }
            if let Some(bt) = BLUETOOTH.get() {
                bt.refresh();
            }
            if let Some(notifications) = NOTIFICATIONS.get() {
                notifications.refresh();
            }
        }
        TAB_PLAN => {
            if let Some(weather) = WEATHER.get() {
                weather.configure(settings.weather_enabled, &settings.weather_city);
            }
        }
        TAB_CLIPBOARD | TAB_TIMER | TAB_TOOLS | TAB_SHELF | TAB_SETTINGS => {}
        _ => ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst),
    }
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

fn cycle_tab(delta: i32) -> u32 {
    let cur = ACTIVE_TAB.load(Ordering::SeqCst) as i32;
    let next = (cur + delta).rem_euclid(TAB_COUNT) as u32;
    ACTIVE_TAB.store(next, Ordering::SeqCst);
    next
}

fn set_hover_pos(pos: Option<(i32, i32)>) -> bool {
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

fn is_modal_edit_active() -> bool {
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
const THEME_CARD_GAP_X: i32 = 6;
pub(crate) const THEME_CARD_STRIDE_X: i32 = THEME_CARD_W + THEME_CARD_GAP_X;
const THEME_CARD_GAP_Y: i32 = 6;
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

fn with_countdown<T>(update: impl FnOnce(&mut CountdownTimer) -> T) -> T {
    let countdown = COUNTDOWN.get_or_init(|| Mutex::new(CountdownTimer::default()));
    let mut countdown = countdown
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut countdown)
}

fn with_file_shelf<T>(update: impl FnOnce(&mut FileShelf) -> T) -> T {
    let shelf = FILE_SHELF.get_or_init(|| {
        let persist = settings_snapshot().is_some_and(|s| s.shelf_persist);
        Mutex::new(FileShelf::load_persisted(persist))
    });
    let mut shelf = shelf
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut shelf)
}

fn save_shelf_state() {
    let persist = settings_snapshot().is_some_and(|s| s.shelf_persist);
    with_file_shelf(|shelf| shelf.save_if_enabled(persist));
}

unsafe fn dropped_paths(drop: HDROP) -> Vec<PathBuf> {
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) }.min(MAX_SHELF_ITEMS as u32);
    (0..count)
        .filter_map(|index| {
            let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
            if length == 0 {
                return None;
            }
            let mut buffer = vec![0; length + 1];
            let copied = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) } as usize;
            (copied > 0 && copied <= length)
                .then(|| PathBuf::from(OsString::from_wide(&buffer[..copied])))
        })
        .collect()
}

fn copy_unicode_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
    let wide = wstr(text);
    let byte_len = wide.len() * size_of::<u16>();
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return false;
        }
        if EmptyClipboard().is_err() {
            let _ = CloseClipboard();
            return false;
        }
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr().cast::<u8>(), ptr.cast::<u8>(), byte_len);
        let _ = GlobalUnlock(hmem);
        let res = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(hmem.0));
        let _ = CloseClipboard();
        res.is_ok()
    }
}

fn paste_into_shelf(hwnd: HWND) {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return;
        }
        if let Ok(hdrop) = GetClipboardData(CF_HDROP.0 as u32)
            && !hdrop.0.is_null()
        {
            let paths = dropped_paths(HDROP(hdrop.0));
            let _ = CloseClipboard();
            if !paths.is_empty() {
                with_file_shelf(|shelf| {
                    shelf.add(paths);
                });
                save_shelf_state();
            }
            return;
        }
        let text_opt = GetClipboardData(CF_UNICODETEXT.0 as u32)
            .ok()
            .and_then(|h| {
                let hglobal = HGLOBAL(h.0);
                let ptr = GlobalLock(hglobal);
                if ptr.is_null() {
                    return None;
                }
                let wide_ptr = ptr.cast::<u16>();
                let mut len = 0usize;
                while len < 4096 && *wide_ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(wide_ptr, len);
                let s = String::from_utf16_lossy(slice);
                let _ = GlobalUnlock(hglobal);
                Some(s)
            });
        let _ = CloseClipboard();
        if let Some(text) = text_opt
            && with_file_shelf(|shelf| shelf.add_snippet(&text))
        {
            save_shelf_state();
        }
    }
}

fn open_shelf_item(hwnd: HWND, index: usize) {
    let item = with_file_shelf(|shelf| shelf.items().get(index).cloned());
    match item {
        Some(ShelfItem::File(path)) => {
            let hwnd = hwnd.0 as isize;
            std::thread::spawn(move || {
                let file = path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect::<Vec<_>>();
                // Null verb invokes the OS default shell handler across all docs, media, folders, .exe, .lnk, .appref-ms, .url.
                let instance = unsafe {
                    ShellExecuteW(
                        HWND::default(),
                        PCWSTR::null(),
                        PCWSTR(file.as_ptr()),
                        PCWSTR::null(),
                        PCWSTR::null(),
                        SW_SHOWNORMAL,
                    )
                };
                let failed = (instance.0 as isize) <= 32;
                let hwnd = HWND(hwnd as *mut c_void);
                let _ = unsafe {
                    PostMessageW(
                        hwnd,
                        WM_SHELF_OPEN_RESULT,
                        WPARAM(if failed { 1 } else { 0 }),
                        LPARAM(0),
                    )
                };
            });
        }
        Some(ShelfItem::Snippet(text)) => {
            let ok = copy_unicode_text_to_clipboard(hwnd, &text);
            SHELF_OPEN_ERROR.store(!ok, Ordering::SeqCst);
        }
        Some(ShelfItem::Shortcut { target, .. }) => {
            let ok = execute_target(&target);
            SHELF_OPEN_ERROR.store(!ok, Ordering::SeqCst);
        }
        None => {}
    }
}

fn load_app_icon(small: bool) -> std::result::Result<HICON, windows::core::Error> {
    let instance = unsafe { GetModuleHandleW(None) }.unwrap_or_default();
    let (cx, cy) = unsafe {
        if small {
            (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON))
        } else {
            (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CYICON))
        }
    };
    if let Ok(handle) = unsafe {
        LoadImageW(
            instance,
            PCWSTR::from_raw(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            cx,
            cy,
            LR_DEFAULTCOLOR | LR_SHARED,
        )
    } && !handle.is_invalid()
    {
        return Ok(HICON(handle.0));
    }
    unsafe { LoadIconW(None, IDI_APPLICATION) }
}

fn add_tray_icon(hwnd: HWND) -> bool {
    let icon = match load_app_icon(true) {
        Ok(icon) => icon,
        Err(error) => {
            eprintln!("Could not load the tray icon: {error}");
            return false;
        }
    };
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_CALLBACK,
        hIcon: icon,
        ..Default::default()
    };
    let tip = wstr("SuperiorIsland");
    data.szTip[..tip.len()].copy_from_slice(&tip);
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &data) }.as_bool();
    TRAY_ICON_ADDED.store(added, Ordering::SeqCst);
    if !added {
        eprintln!("Could not add the SuperiorIsland notification-area icon.");
    }
    added
}

fn remove_tray_icon(hwnd: HWND) {
    if !TRAY_ICON_ADDED.swap(false, Ordering::SeqCst) {
        return;
    }
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    if !unsafe { Shell_NotifyIconW(NIM_DELETE, &data) }.as_bool() {
        eprintln!("Could not remove the SuperiorIsland notification-area icon.");
    }
}

unsafe fn toggle_overlay(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
            update_active_provider_timer(hwnd, false);
            sync_spectrum_gate(hwnd, false);
            let _ = ShowWindow(hwnd, SW_HIDE);
            sync_backdrop(hwnd, 0, 0, 1, 1);
        } else {
            present_overlay(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            present_overlay(hwnd);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
            update_fullscreen_state(hwnd);
        }
    }
}

unsafe fn open_quick_lookup(hwnd: HWND) {
    if !settings_snapshot().is_some_and(|s| s.quick_lookup_enabled) {
        return;
    }
    unsafe {
        reveal_overlay(hwnd);
        LOOKUP_UI_OPEN.store(true, Ordering::SeqCst);
        *LOOKUP_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = String::new();
        if let Some(lookup) = LOOKUP.get() {
            lookup.reset_view();
        }
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, true);
        let _ = SetForegroundWindow(hwnd);
        repaint_overlay(hwnd);
    }
}

unsafe fn close_quick_lookup(hwnd: HWND) {
    LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
    unsafe {
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, false);
        update_active_provider_timer(hwnd, false);
        update_countdown_timer(hwnd);
        repaint_overlay(hwnd);
    }
}

unsafe fn submit_quick_lookup(hwnd: HWND) {
    let query = LOOKUP_INPUT
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .trim()
        .to_string();
    if query.is_empty() {
        return;
    }
    if let Some(expr) = query.strip_prefix('=') {
        let trimmed = expr.trim();
        if let Some(conv) = convert_text_query(trimmed) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &conv);
            unsafe { close_quick_lookup(hwnd) };
            return;
        }
        if let Ok(val) = evaluate_expression(trimmed) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &format_calc_result(val));
            unsafe { close_quick_lookup(hwnd) };
            return;
        }
    }
    if let Some(app_q) = query.strip_prefix('>') {
        let matches = search_targets(launch_index(), app_q, 1);
        if let Some(first) = matches.first() {
            let _ = execute_target(&first.target);
            unsafe { close_quick_lookup(hwnd) };
        }
        return;
    }
    if let Some(city_raw) = query
        .strip_prefix("@city ")
        .or_else(|| query.strip_prefix("@weather "))
    {
        let city = city_raw.trim().to_string();
        if !city.is_empty()
            && update_saved_settings(|s| {
                s.weather_city = city.clone();
                s.weather_enabled = true;
            })
            && let Some(weather) = WEATHER.get()
        {
            weather.configure(true, &city);
        }
        unsafe { close_quick_lookup(hwnd) };
        ACTIVE_TAB.store(TAB_PLAN, Ordering::SeqCst);
        unsafe {
            begin_expand_transition(hwnd, true);
            update_active_provider_timer(hwnd, true);
        }
        return;
    }
    if let Some(lookup) = LOOKUP.get() {
        lookup.lookup(&query);
    }
    unsafe { repaint_overlay(hwnd) };
}

unsafe fn toggle_game_hud(hwnd: HWND) {
    let cur_mode = settings_snapshot()
        .map(|s| effective_pill_mode(&s))
        .unwrap_or_default();
    let next_mode = if cur_mode == CollapsedPillMode::Telemetry {
        CollapsedPillMode::ClockMedia
    } else {
        CollapsedPillMode::Telemetry
    };
    if update_saved_settings(|s| {
        s.pill_mode = next_mode;
        s.game_overlay_enabled = next_mode == CollapsedPillMode::Telemetry;
    }) {
        if next_mode == CollapsedPillMode::Telemetry {
            EXPANDED.store(false, Ordering::SeqCst);
            LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
        }
        unsafe {
            update_click_through_style(hwnd);
            begin_expand_transition(hwnd, EXPANDED.load(Ordering::SeqCst));
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        }
    }
}

unsafe fn reveal_overlay(hwnd: HWND) {
    unsafe {
        if settings_snapshot().is_some_and(|s| s.click_through_collapsed) {
            let _ = update_saved_settings(|s| s.click_through_collapsed = false);
            update_click_through_style(hwnd);
        }
        present_overlay(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        update_countdown_timer(hwnd);
        update_fullscreen_state(hwnd);
        repaint_overlay(hwnd);
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    MENU_OPEN.store(true, Ordering::SeqCst);
    let settings = settings_snapshot().unwrap_or_default();
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let pinned = PINNED_EXPANDED.load(Ordering::SeqCst);
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            MENU_OPEN.store(false, Ordering::SeqCst);
            return;
        };

        let append_item = |target: HMENU, checked: bool, cmd: usize, title: &str| -> bool {
            let w = wstr(title);
            let flags = if checked {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(target, flags, cmd, PCWSTR(w.as_ptr())).is_ok()
        };
        let append_sub = |target: HMENU, sub: HMENU, title: &str| -> bool {
            let w = wstr(title);
            AppendMenuW(target, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr())).is_ok()
        };

        let _ = append_item(
            menu,
            expanded,
            TRAY_FOCUS_COMMAND,
            if expanded {
                "Expand / Keep Open"
            } else {
                "Expand Island"
            },
        );
        let _ = append_item(menu, pinned, TRAY_PIN_COMMAND, "Pin Expanded (Stay Open)");
        let _ = append_item(
            menu,
            settings.hover_open,
            TRAY_HOVER_COMMAND,
            "Auto-Expand on Hover",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());

        if let Ok(size_menu) = CreatePopupMenu() {
            for (idx, pct) in SCALE_PRESETS.iter().enumerate() {
                let tag = match pct {
                    85 => "Compact (85%)",
                    100 => "Standard (100%)",
                    115 => "Large (115%)",
                    _ => "Extra Large (130%)",
                };
                let _ = append_item(
                    size_menu,
                    settings.scale_percent == *pct,
                    MENU_SCALE_BASE + idx,
                    tag,
                );
            }
            let _ = append_sub(menu, size_menu, "Size");
        }

        if let Ok(theme_menu) = CreatePopupMenu() {
            let cur_preset = settings.theme.preset_name();
            for (idx, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
                let _ = append_item(
                    theme_menu,
                    cur_preset == Some(*name),
                    MENU_THEME_BASE + idx,
                    theme::Theme::display_label(name),
                );
            }
            let _ = append_sub(menu, theme_menu, "Themes (18)");
        }

        if let Ok(pill_menu) = CreatePopupMenu() {
            let active_mode = effective_pill_mode(&settings);
            for (idx, mode) in CollapsedPillMode::ALL.iter().enumerate() {
                let _ = append_item(
                    pill_menu,
                    active_mode == *mode,
                    MENU_PILL_MODE_BASE + idx,
                    mode.label(),
                );
            }
            let _ = append_sub(menu, pill_menu, "Collapsed Pill View");
        }

        if let Ok(gap_menu) = CreatePopupMenu() {
            for (idx, gap) in TOP_GAP_PRESETS.iter().enumerate() {
                let _ = append_item(
                    gap_menu,
                    settings.top_gap_dip == *gap,
                    MENU_TOP_GAP_BASE + idx,
                    &format!("{gap} DIP Space"),
                );
            }
            let _ = append_sub(menu, gap_menu, "Top Edge Spacing");
        }

        if let Ok(shape_menu) = CreatePopupMenu() {
            let shapes = [
                (OverlayShape::Pill, "Pill"),
                (OverlayShape::Rounded, "Rounded"),
                (OverlayShape::Floating, "Floating"),
                (OverlayShape::Notch, "Notch"),
                (OverlayShape::Square, "Square"),
            ];
            for (idx, (sh, label)) in shapes.iter().enumerate() {
                let _ = append_item(
                    shape_menu,
                    settings.shape == *sh,
                    MENU_SHAPE_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, shape_menu, "Shape");
        }

        if let Ok(mat_menu) = CreatePopupMenu() {
            let mats = [
                (BackdropMaterial::None, "Layered Glass"),
                (BackdropMaterial::Blur, "Frosted Blur"),
                (BackdropMaterial::Acrylic, "Acrylic"),
            ];
            for (idx, (m, label)) in mats.iter().enumerate() {
                let _ = append_item(
                    mat_menu,
                    settings.backdrop_material == *m,
                    MENU_BACKDROP_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, mat_menu, "Backdrop");
        }

        if let Ok(anim_menu) = CreatePopupMenu() {
            let styles = [
                (AnimationStyle::Fluid, "Fluid"),
                (AnimationStyle::Bouncy, "Bouncy"),
                (AnimationStyle::Snappy, "Snappy"),
                (AnimationStyle::Minimal, "Minimal"),
            ];
            for (idx, (st, label)) in styles.iter().enumerate() {
                let _ = append_item(
                    anim_menu,
                    settings.animation_style == *st,
                    MENU_ANIM_BASE + idx,
                    label,
                );
            }
            let _ = append_sub(menu, anim_menu, "Animation");
        }

        if let Ok(edge_menu) = CreatePopupMenu() {
            let edges = [
                (EdgePosition::Top, "Top Edge"),
                (EdgePosition::Bottom, "Bottom Edge"),
                (EdgePosition::Left, "Left Edge"),
                (EdgePosition::Right, "Right Edge"),
            ];
            for (idx, (ed, label)) in edges.iter().enumerate() {
                let _ = append_item(edge_menu, settings.edge == *ed, MENU_EDGE_BASE + idx, label);
            }
            let _ = append_sub(menu, edge_menu, "Dock Position");
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = append_item(
            menu,
            false,
            TRAY_LOOKUP_COMMAND,
            "Command & Lookup (Ctrl+Alt+Space)",
        );
        let _ = append_item(
            menu,
            settings.game_overlay_enabled,
            TRAY_GAME_HUD_COMMAND,
            "Game HUD Strip (Ctrl+Alt+G)",
        );
        let _ = append_item(
            menu,
            settings.click_through_collapsed,
            TRAY_CLICK_THROUGH_COMMAND,
            "Click-Through When Collapsed",
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = append_item(
            menu,
            false,
            TRAY_HIDE_ONLY_COMMAND,
            "Hide Island (Ctrl+Alt+D)",
        );
        let _ = append_item(
            menu,
            false,
            TRAY_REMOVE_STARTUP_QUIT_COMMAND,
            "Remove from Startup & Quit",
        );
        let _ = append_item(menu, false, TRAY_EXIT_COMMAND, "Quit SuperiorIsland");

        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
    MENU_OPEN.store(false, Ordering::SeqCst);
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

fn countdown_tick_interval_ms(
    countdown_seconds: Option<u64>,
    stopwatch_running: bool,
    pomodoro_seconds: Option<u64>,
    water_seconds: Option<u64>,
    timer_display_visible: bool,
    water_display_visible: bool,
) -> Option<u32> {
    let timer_running =
        countdown_seconds.is_some() || stopwatch_running || pomodoro_seconds.is_some();
    if timer_display_visible && timer_running || water_display_visible && water_seconds.is_some() {
        return Some(1000);
    }

    [countdown_seconds, pomodoro_seconds, water_seconds]
        .into_iter()
        .flatten()
        .min()
        .map(|seconds| seconds.max(1).saturating_mul(1000).min(u32::MAX as u64) as u32)
}

unsafe fn update_countdown_timer(hwnd: HWND) {
    unsafe {
        let now = Instant::now();
        let countdown_seconds =
            with_countdown(|timer| timer.is_running().then(|| timer.remaining_seconds(now)));
        let stopwatch_running = with_stopwatch(|stopwatch| stopwatch.is_running());
        let pomodoro_seconds =
            with_pomodoro(|timer| timer.is_running().then(|| timer.remaining_seconds(now)));
        let visible = IsWindowVisible(hwnd).as_bool();
        let timer_display_visible = visible
            && (!EXPANDED.load(Ordering::SeqCst) || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_TIMER);
        match countdown_tick_interval_ms(
            countdown_seconds,
            stopwatch_running,
            pomodoro_seconds,
            None,
            timer_display_visible,
            false,
        ) {
            Some(interval) => {
                if SetTimer(hwnd, COUNTDOWN_TIMER_ID, interval, None) == 0 {
                    eprintln!("Could not start the countdown timer.");
                }
            }
            None => {
                let _ = KillTimer(hwnd, COUNTDOWN_TIMER_ID);
            }
        }
    }
}

fn save_startup_setting(enabled: bool) -> bool {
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

fn settings_snapshot() -> Option<Settings> {
    SETTINGS.get().map(|settings| {
        settings
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    })
}

fn update_saved_settings(update: impl FnOnce(&mut Settings)) -> bool {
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

fn save_clipboard_setting(enabled: bool) -> bool {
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

fn save_clipboard_images_setting(enabled: bool) -> bool {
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

fn trigger_primary_tab_action(hwnd: HWND) {
    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => {
            if let Some(media) = MEDIA.get() {
                media.transport(TransportAction::TogglePlayback);
            }
        }
        TAB_VOLUME => {
            if let Some(audio) = AUDIO.get() {
                audio.action(AudioAction::ToggleMute);
            }
        }
        TAB_TIMER => match TIMER_MODE.load(Ordering::SeqCst) {
            TIMER_MODE_COUNTDOWN => {
                with_countdown(|timer| {
                    if timer.is_finished() {
                        timer.reset();
                    }
                    timer.toggle(Instant::now());
                });
                unsafe {
                    update_countdown_timer(hwnd);
                }
            }
            TIMER_MODE_STOPWATCH => {
                with_stopwatch(|s| s.toggle(Instant::now()));
                unsafe {
                    update_countdown_timer(hwnd);
                }
            }
            TIMER_MODE_POMODORO => {
                with_pomodoro(|p| p.toggle(Instant::now()));
                unsafe {
                    update_countdown_timer(hwnd);
                }
            }
            _ => {}
        },
        _ => {}
    }
}

fn read_windows_accent_rgb() -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut abgr: u32 = 0;
    let mut size: u32 = size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut abgr as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || abgr == 0 {
        return None;
    }
    let r = abgr & 0xFF;
    let g = (abgr >> 8) & 0xFF;
    let b = (abgr >> 16) & 0xFF;
    Some((r << 16) | (g << 8) | b)
}

pub(crate) fn resolve_accent_color(settings: &Settings, media: &MediaSnapshot) -> u32 {
    let raw = match settings.accent_mode {
        AccentMode::AutoMedia => media
            .art
            .as_ref()
            .map(|art| art.accent_rgb)
            .unwrap_or(settings.theme.accent),
        AccentMode::Theme => settings.theme.accent,
        AccentMode::System => read_windows_accent_rgb().unwrap_or(settings.theme.accent),
    };
    ensure_contrast_against_bg(raw, settings.theme.surface)
}

fn check_audio_alert(hwnd: HWND) {
    let Some(audio) = AUDIO.get() else {
        return;
    };
    let snap = audio.snapshot();
    let last_seq = LAST_AUDIO_EVENT_SEQ.load(Ordering::SeqCst);
    if snap.event_seq > last_seq {
        LAST_AUDIO_EVENT_SEQ.store(snap.event_seq, Ordering::SeqCst);
        let text = snap.event_label.unwrap_or_else(|| {
            if snap.muted == Some(true) {
                "AUDIO MUTED".to_owned()
            } else if let Some(v) = snap.volume_percent {
                format!("VOLUME {v}%")
            } else {
                "AUDIO UPDATED".to_owned()
            }
        });
        let urgent = text.starts_with("MIC ");
        if !should_display_alert_with_focus(hwnd, &text, urgent) {
            return;
        }
        *AUDIO_ALERT_TEXT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = text;
        AUDIO_ALERT_ACTIVE.store(true, Ordering::SeqCst);
        unsafe {
            let _ = SetTimer(hwnd, AUDIO_ALERT_TIMER_ID, AUDIO_ALERT_MS, None);
        }
    }
}

fn check_bt_alert(hwnd: HWND) {
    let Some(bt) = BLUETOOTH.get() else {
        return;
    };
    let snap = bt.snapshot();
    let Some(alert) = snap.latest_alert else {
        return;
    };
    let slot = LAST_BT_ALERT_KEY.get_or_init(|| Mutex::new(None));
    let mut prev = slot.lock().unwrap_or_else(|p| p.into_inner());
    if prev.as_ref() == Some(&alert) {
        return;
    }
    *prev = Some(alert.clone());
    drop(prev);

    let bt_text = if alert.connected {
        "CONNECTED"
    } else {
        "DISCONNECTED"
    };
    let bat = alert
        .battery_percent
        .map(|p| format!(" · {p}%"))
        .unwrap_or_default();
    let msg = format!("{} ({}{})", alert.name, bt_text, bat);
    if !should_display_alert_with_focus(hwnd, &msg, false) {
        return;
    }
    *BT_ALERT_TEXT
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = msg;
    BT_ALERT_ACTIVE.store(true, Ordering::SeqCst);
    unsafe {
        let _ = SetTimer(hwnd, BT_ALERT_TIMER_ID, BT_ALERT_MS, None);
    }
}

unsafe fn sync_provider_driven_ui(hwnd: HWND) {
    if let Some(sys) = SYSTEM.get() {
        let s = sys.snapshot();
        update_system_sparklines(&s);
    }
    let expanded = EXPANDED.load(Ordering::SeqCst);
    unsafe {
        sync_spectrum_gate(hwnd, expanded);
        if !expanded && !ANIM_ACTIVE.load(Ordering::SeqCst) {
            set_window_shape(hwnd, false);
            position_overlay(hwnd);
        }
    }
}

fn client_to_body_dip(lparam: LPARAM) -> (i32, i32) {
    let (dx, dy) = LAST_BODY_ORIGIN_OFFSET
        .get()
        .and_then(|m| m.lock().ok().map(|g| *g))
        .unwrap_or((0, 0));
    let x = unscale(((lparam.0 as u16) as i16) as i32) - SHADOW_PAD - dx;
    let y = unscale(((lparam.0 >> 16) as i16) as i32) - SHADOW_PAD - dy;
    (x, y)
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        wnd_proc_inner(hwnd, message, wparam, lparam)
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

unsafe fn wnd_proc_inner(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let taskbar_created = TASKBAR_CREATED_MESSAGE.load(Ordering::SeqCst);
        if taskbar_created != 0 && message == taskbar_created {
            add_tray_icon(hwnd);
            return LRESULT(0);
        }
        match message {
            WM_ERASEBKGND => LRESULT(1),
            message if message == WM_PROVIDER_UPDATED => {
                check_audio_alert(hwnd);
                check_bt_alert(hwnd);
                sync_provider_driven_ui(hwnd);
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            message if message == WM_CAPTURE_FINISHED => {
                if let Some(outcome) = take_latest_outcome() {
                    reveal_overlay(hwnd);
                    EXPANDED.store(true, Ordering::SeqCst);
                    begin_expand_transition(hwnd, true);
                    match outcome {
                        CaptureOutcome::ColorPicked(picked) => {
                            let _ = copy_unicode_text_to_clipboard(hwnd, &picked.hex);
                            *LAST_COLOR_PICK
                                .get_or_init(|| Mutex::new(None))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner()) = Some(picked);
                            ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
                            TOOL_PAGE.store(TOOL_COLOR, Ordering::SeqCst);
                        }
                        CaptureOutcome::ScreenshotSaved {
                            path,
                            width,
                            height,
                        } => {
                            with_file_shelf(|shelf| {
                                shelf.add([path.clone()]);
                            });
                            save_shelf_state();
                            *LAST_SHOT_MSG
                                .get_or_init(|| Mutex::new(String::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner()) =
                                format!("Saved {}x{} PNG + copied DIB", width, height);
                            ACTIVE_TAB.store(TAB_SHELF, Ordering::SeqCst);
                        }
                        CaptureOutcome::OcrExtracted { text } => {
                            let _ = copy_unicode_text_to_clipboard(hwnd, &text);
                            *LAST_OCR_TEXT
                                .get_or_init(|| Mutex::new(String::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner()) = text;
                            ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
                            TOOL_PAGE.store(TOOL_SHOT_OCR, Ordering::SeqCst);
                        }
                        CaptureOutcome::Failed(err) => {
                            *LAST_SHOT_MSG
                                .get_or_init(|| Mutex::new(String::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner()) = err;
                        }
                        CaptureOutcome::Cancelled => {}
                    }
                    update_active_provider_timer(hwnd, true);
                    repaint_overlay(hwnd);
                }
                LRESULT(0)
            }
            message if message == WM_SHELF_PICKED_PATHS => {
                let picked = {
                    let slot = PENDING_SHELF_PATHS.get_or_init(|| Mutex::new(Vec::new()));
                    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
                    std::mem::take(&mut *guard)
                };
                if !picked.is_empty() {
                    with_file_shelf(|shelf| {
                        shelf.add(picked);
                    });
                    save_shelf_state();
                    SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
                    SHELF_APP_PICKER_OPEN.store(false, Ordering::SeqCst);
                }
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                show_tray_menu(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                set_high_res_timer(false);
                let _ = KillTimer(hwnd, COUNTDOWN_TIMER_ID);
                let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, SPECTRUM_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
                let _ = KillTimer(hwnd, FOCUS_RECAP_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_WATCH_TIMER_ID);
                remove_tray_icon(hwnd);
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_TRAY_CALLBACK => {
                match lparam.0 as u32 {
                    WM_LBUTTONDBLCLK => toggle_overlay(hwnd),
                    WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == ANIMATION_TIMER_ID => {
                step_expand_animation(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == AUDIO_ALERT_TIMER_ID => {
                AUDIO_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == BT_ALERT_TIMER_ID => {
                BT_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == SPECTRUM_TIMER_ID => {
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HOVER_OPEN_TIMER_ID => {
                HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                if settings_snapshot().is_some_and(|s| s.hover_open && !s.click_through_collapsed)
                    && !EXPANDED.load(Ordering::SeqCst)
                {
                    let still_on_pill = cursor_inside_overlay_body(hwnd, 0);
                    if still_on_pill {
                        OPENED_BY_HOVER.store(true, Ordering::SeqCst);
                        begin_expand_transition(hwnd, true);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HOVER_CLOSE_TIMER_ID => {
                HOVER_CLOSE_ARMED.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                let hover_collapse_allowed = EXPANDED.load(Ordering::SeqCst)
                    && !PINNED_EXPANDED.load(Ordering::SeqCst)
                    && !MENU_OPEN.load(Ordering::SeqCst)
                    && !is_modal_edit_active()
                    && !IS_SCRUBBING.load(Ordering::SeqCst)
                    && (OPENED_BY_HOVER.load(Ordering::SeqCst)
                        || settings_snapshot().is_some_and(|s| s.hover_open));
                if hover_collapse_allowed {
                    if !cursor_inside_overlay_body(hwnd, 0) {
                        set_hover_pos(None);
                        begin_expand_transition(hwnd, false);
                        update_active_provider_timer(hwnd, false);
                        update_countdown_timer(hwnd);
                    } else {
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HOVER_WATCH_TIMER_ID => {
                let hover_collapse_allowed = EXPANDED.load(Ordering::SeqCst)
                    && !PINNED_EXPANDED.load(Ordering::SeqCst)
                    && !MENU_OPEN.load(Ordering::SeqCst)
                    && !is_modal_edit_active()
                    && !IS_SCRUBBING.load(Ordering::SeqCst)
                    && (OPENED_BY_HOVER.load(Ordering::SeqCst)
                        || settings_snapshot().is_some_and(|s| s.hover_open));
                if hover_collapse_allowed {
                    let lbutton_down = (GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000) != 0;
                    if !lbutton_down && !cursor_inside_overlay_body(hwnd, 0) {
                        let ticks = HOVER_OUTSIDE_TICKS.fetch_add(1, Ordering::SeqCst) + 1;
                        if ticks >= 2 {
                            HOVER_OUTSIDE_TICKS.store(0, Ordering::SeqCst);
                            set_hover_pos(None);
                            begin_expand_transition(hwnd, false);
                            update_active_provider_timer(hwnd, false);
                            update_countdown_timer(hwnd);
                        }
                    } else {
                        HOVER_OUTSIDE_TICKS.store(0, Ordering::SeqCst);
                    }
                } else {
                    HOVER_OUTSIDE_TICKS.store(0, Ordering::SeqCst);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TRIM_RAM_TIMER_ID => {
                let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
                if !EXPANDED.load(Ordering::SeqCst) {
                    let _ = EmptyWorkingSet(GetCurrentProcess());
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == FOCUS_RECAP_TIMER_ID => {
                FOCUS_RECAP_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, FOCUS_RECAP_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == PROVIDER_TIMER_ID => {
                let expanded = EXPANDED.load(Ordering::SeqCst);
                let tab = ACTIVE_TAB.load(Ordering::SeqCst);
                if expanded {
                    if let Some(media) = MEDIA.get()
                        && tab == TAB_MEDIA
                    {
                        media.refresh();
                    }
                    if tab == TAB_VOLUME {
                        if let Some(audio) = AUDIO.get() {
                            audio.refresh();
                        }
                        if let Some(brightness) = BRIGHTNESS.get() {
                            brightness.refresh(window_monitor_id(hwnd));
                        }
                    }
                    if tab == TAB_SYSTEM
                        && let Some(system) = SYSTEM.get()
                    {
                        system.refresh();
                    }
                } else {
                    refresh_active_provider(hwnd);
                }
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == COUNTDOWN_TIMER_ID => {
                let now = Instant::now();
                let countdown_finished = with_countdown(|timer| timer.tick(now));
                let focus_phase_changed = with_pomodoro(|pomodoro| pomodoro.tick(now));
                if (countdown_finished || focus_phase_changed)
                    && settings_snapshot()
                        .map(|settings| settings.timer_alerts_enabled)
                        .unwrap_or(false)
                    && let Err(error) = MessageBeep(MB_ICONASTERISK)
                {
                    eprintln!("Could not play the timer completion sound: {error}");
                }
                update_countdown_timer(hwnd);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_COMMAND => {
                let cmd = wparam.0 & 0xFFFF;
                match cmd {
                    TRAY_SHOW_COMMAND => toggle_overlay(hwnd),
                    TRAY_HIDE_ONLY_COMMAND => {
                        LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
                        update_active_provider_timer(hwnd, false);
                        sync_spectrum_gate(hwnd, false);
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        sync_backdrop(hwnd, 0, 0, 1, 1);
                    }
                    TRAY_FOCUS_COMMAND => {
                        PINNED_EXPANDED.store(true, Ordering::SeqCst);
                        reveal_overlay(hwnd);
                        begin_expand_transition(hwnd, true);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                        let _ = SetForegroundWindow(hwnd);
                        repaint_overlay(hwnd);
                    }
                    TRAY_PIN_COMMAND => {
                        let next = !PINNED_EXPANDED.load(Ordering::SeqCst);
                        PINNED_EXPANDED.store(next, Ordering::SeqCst);
                        if next && !EXPANDED.load(Ordering::SeqCst) {
                            begin_expand_transition(hwnd, true);
                        }
                        repaint_overlay(hwnd);
                    }
                    TRAY_HOVER_COMMAND => {
                        let next = !settings_snapshot().is_some_and(|s| s.hover_open);
                        let _ = update_saved_settings(|s| s.hover_open = next);
                        repaint_overlay(hwnd);
                    }
                    TRAY_CLICK_THROUGH_COMMAND => {
                        let next = !settings_snapshot().is_some_and(|s| s.click_through_collapsed);
                        if update_saved_settings(|s| s.click_through_collapsed = next) {
                            update_click_through_style(hwnd);
                        }
                        repaint_overlay(hwnd);
                    }
                    TRAY_LOOKUP_COMMAND => open_quick_lookup(hwnd),
                    TRAY_GAME_HUD_COMMAND => toggle_game_hud(hwnd),
                    TRAY_REMOVE_STARTUP_QUIT_COMMAND => {
                        save_startup_setting(false);
                        let _ = DestroyWindow(hwnd);
                    }
                    TRAY_EXIT_COMMAND => {
                        let _ = DestroyWindow(hwnd);
                    }
                    c if (MENU_SCALE_BASE..MENU_SCALE_BASE + SCALE_PRESETS.len()).contains(&c) => {
                        let pct = SCALE_PRESETS[c - MENU_SCALE_BASE];
                        if update_saved_settings(|s| s.scale_percent = pct) {
                            present_overlay(hwnd);
                        }
                    }
                    c if (MENU_THEME_BASE..MENU_THEME_BASE + theme::Theme::PRESET_NAMES.len())
                        .contains(&c) =>
                    {
                        let name = theme::Theme::PRESET_NAMES[c - MENU_THEME_BASE];
                        if let Some(next_theme) = theme::Theme::named(name)
                            && update_saved_settings(|s| {
                                s.theme = next_theme;
                                s.accent_mode = AccentMode::Theme;
                            })
                        {
                            repaint_overlay(hwnd);
                        }
                    }
                    c if (MENU_SHAPE_BASE..MENU_SHAPE_BASE + 5).contains(&c) => {
                        let shapes = [
                            OverlayShape::Pill,
                            OverlayShape::Rounded,
                            OverlayShape::Floating,
                            OverlayShape::Notch,
                            OverlayShape::Square,
                        ];
                        let sh = shapes[c - MENU_SHAPE_BASE];
                        if update_saved_settings(|s| s.shape = sh) {
                            present_overlay(hwnd);
                        }
                    }
                    c if (MENU_BACKDROP_BASE..MENU_BACKDROP_BASE + 3).contains(&c) => {
                        let mats = [
                            BackdropMaterial::None,
                            BackdropMaterial::Blur,
                            BackdropMaterial::Acrylic,
                        ];
                        let mat = mats[c - MENU_BACKDROP_BASE];
                        if update_saved_settings(|s| s.backdrop_material = mat) {
                            present_overlay(hwnd);
                        }
                    }
                    c if (MENU_ANIM_BASE..MENU_ANIM_BASE + 4).contains(&c) => {
                        let styles = [
                            AnimationStyle::Fluid,
                            AnimationStyle::Bouncy,
                            AnimationStyle::Snappy,
                            AnimationStyle::Minimal,
                        ];
                        let st = styles[c - MENU_ANIM_BASE];
                        let _ = update_saved_settings(|s| s.animation_style = st);
                        repaint_overlay(hwnd);
                    }
                    c if (MENU_EDGE_BASE..MENU_EDGE_BASE + 4).contains(&c) => {
                        let edges = [
                            EdgePosition::Top,
                            EdgePosition::Bottom,
                            EdgePosition::Left,
                            EdgePosition::Right,
                        ];
                        let ed = edges[c - MENU_EDGE_BASE];
                        if update_saved_settings(|s| s.edge = ed) {
                            present_overlay(hwnd);
                        }
                    }
                    c if (MENU_PILL_MODE_BASE
                        ..MENU_PILL_MODE_BASE + CollapsedPillMode::ALL.len())
                        .contains(&c) =>
                    {
                        let mode = CollapsedPillMode::ALL[c - MENU_PILL_MODE_BASE];
                        if update_saved_settings(|s| {
                            s.pill_mode = mode;
                            s.game_overlay_enabled = mode == CollapsedPillMode::Telemetry;
                        }) {
                            begin_expand_transition(hwnd, EXPANDED.load(Ordering::SeqCst));
                            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
                        }
                    }
                    c if (MENU_TOP_GAP_BASE..MENU_TOP_GAP_BASE + TOP_GAP_PRESETS.len())
                        .contains(&c) =>
                    {
                        let gap = TOP_GAP_PRESETS[c - MENU_TOP_GAP_BASE];
                        if update_saved_settings(|s| s.top_gap_dip = gap) {
                            present_overlay(hwnd);
                        }
                    }
                    _ => return DefWindowProcW(hwnd, message, wparam, lparam),
                }
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
                toggle_overlay(hwnd);
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_LOOKUP_ID as usize => {
                if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
                    close_quick_lookup(hwnd);
                } else {
                    open_quick_lookup(hwnd);
                }
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_GAME_HUD_ID as usize => {
                toggle_game_hud(hwnd);
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_MIC_MUTE_ID as usize => {
                if let Some(audio) = AUDIO.get() {
                    audio.action(AudioAction::ToggleMicMute);
                }
                LRESULT(0)
            }
            message if message == WM_ACTIVATE_EXISTING => {
                reveal_overlay(hwnd);
                LRESULT(0)
            }
            WM_SHOWWINDOW => {
                update_countdown_timer(hwnd);
                LRESULT(0)
            }
            WM_FOREGROUND_CHANGED | WM_DISPLAYCHANGE => {
                invalidate_monitor_cache();
                update_fullscreen_state(hwnd);
                LRESULT(0)
            }
            WM_DEVICECHANGE => {
                if let Some(audio) = AUDIO.get() {
                    audio.refresh();
                }
                if let Some(bt) = BLUETOOTH.get() {
                    bt.refresh();
                }
                update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
                LRESULT(0)
            }
            WM_POWERBROADCAST => {
                let event = wparam.0 as u32;
                if event == PBT_APMSUSPEND {
                    update_active_provider_timer(hwnd, false);
                } else if event == PBT_APMRESUMEAUTOMATIC || event == PBT_APMRESUMESUSPEND {
                    FULLSCREEN_SUPPRESSED.store(false, Ordering::SeqCst);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
                    update_countdown_timer(hwnd);
                    repaint_overlay(hwnd);
                }
                LRESULT(1)
            }
            WM_WTSSESSION_CHANGE if wparam.0 == WTS_SESSION_LOCK as usize => {
                update_session_lock_state(hwnd, true);
                LRESULT(0)
            }
            WM_WTSSESSION_CHANGE if wparam.0 == WTS_SESSION_UNLOCK as usize => {
                update_session_lock_state(hwnd, false);
                LRESULT(0)
            }
            WM_CLIPBOARDUPDATE => {
                if let Some(clipboard) = CLIPBOARD.get() {
                    clipboard.clipboard_changed();
                }
                LRESULT(0)
            }
            WM_DROPFILES => {
                let drop = HDROP(wparam.0 as *mut c_void);
                let paths = dropped_paths(drop);
                DragFinish(drop);
                with_file_shelf(|shelf| {
                    shelf.add(paths);
                });
                save_shelf_state();
                SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_SHELF_OPEN_RESULT => {
                SHELF_OPEN_ERROR.store(wparam.0 != 0, Ordering::SeqCst);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                invalidate_monitor_cache();
                let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if new_dpi > 0 {
                    DPI.store(new_dpi, Ordering::SeqCst);
                }
                present_overlay(hwnd);
                update_fullscreen_state(hwnd);
                LRESULT(0)
            }
            WM_CHAR if LOOKUP_UI_OPEN.load(Ordering::SeqCst) => {
                let code = wparam.0 as u32;
                if let Some(ch) = char::from_u32(code) {
                    match code {
                        0x08 => {
                            let mut input = LOOKUP_INPUT
                                .get_or_init(|| Mutex::new(String::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner());
                            input.pop();
                        }
                        0x0D => submit_quick_lookup(hwnd),
                        0x1B => close_quick_lookup(hwnd),
                        _ if !ch.is_control() => {
                            let mut input = LOOKUP_INPUT
                                .get_or_init(|| Mutex::new(String::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner());
                            if input.chars().count() < 64 {
                                input.push(ch);
                            }
                        }
                        _ => {}
                    }
                    repaint_overlay(hwnd);
                }
                LRESULT(0)
            }
            WM_KEYDOWN if LOOKUP_UI_OPEN.load(Ordering::SeqCst) => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                match vk {
                    VK_ESCAPE => close_quick_lookup(hwnd),
                    VK_RETURN => submit_quick_lookup(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                match vk {
                    VK_ESCAPE if EXPANDED.load(Ordering::SeqCst) => {
                        begin_expand_transition(hwnd, false);
                        update_active_provider_timer(hwnd, false);
                        update_countdown_timer(hwnd);
                    }
                    VK_LEFT if EXPANDED.load(Ordering::SeqCst) => {
                        let prev = ACTIVE_TAB.load(Ordering::SeqCst);
                        let next = cycle_tab(-1);
                        trigger_tab_transition(hwnd, prev, next);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                    VK_RIGHT | VK_TAB if EXPANDED.load(Ordering::SeqCst) => {
                        let prev = ACTIVE_TAB.load(Ordering::SeqCst);
                        let next = cycle_tab(1);
                        trigger_tab_transition(hwnd, prev, next);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                    VK_1 | VK_2 | VK_3 | VK_4 | VK_5 | VK_6 | VK_7 | VK_8 | VK_9
                        if EXPANDED.load(Ordering::SeqCst) =>
                    {
                        let prev = ACTIVE_TAB.load(Ordering::SeqCst);
                        let next = (vk.0 - VK_1.0) as u32;
                        ACTIVE_TAB.store(next, Ordering::SeqCst);
                        trigger_tab_transition(hwnd, prev, next);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                    VK_SPACE | VK_RETURN => {
                        if !EXPANDED.load(Ordering::SeqCst) {
                            begin_expand_transition(hwnd, true);
                            update_active_provider_timer(hwnd, true);
                            update_countdown_timer(hwnd);
                        } else {
                            trigger_primary_tab_action(hwnd);
                        }
                    }
                    _ => {}
                }
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_MOUSEWHEEL
                if EXPANDED.load(Ordering::SeqCst) && !LOOKUP_UI_OPEN.load(Ordering::SeqCst) =>
            {
                let delta = ((wparam.0 >> 16) as u16) as i16;
                if delta != 0 {
                    let tab = ACTIVE_TAB.load(Ordering::SeqCst);
                    let hy = HOVER_POS
                        .get()
                        .and_then(|m| m.lock().ok().and_then(|g| *g))
                        .map(|(_, y)| y)
                        .unwrap_or(0);
                    let step_notches = if delta < 0 { 1 } else { -1 };
                    if tab == TAB_SETTINGS
                        && STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS
                        && (118..=246).contains(&hy)
                    {
                        let cur = STYLE_THEME_SCROLL_PX.load(Ordering::SeqCst);
                        let next = (cur + step_notches * 34).clamp(0, max_theme_scroll_px());
                        STYLE_THEME_SCROLL_PX.store(next, Ordering::SeqCst);
                        repaint_overlay(hwnd);
                    } else if tab == TAB_SHELF
                        && SHELF_APP_PICKER_OPEN.load(Ordering::SeqCst)
                        && hy >= 120
                    {
                        let total = launch_index().len() as i32;
                        let max_off = (total - 6).max(0);
                        let cur = SHELF_APP_SCROLL.load(Ordering::SeqCst);
                        let next = (cur + step_notches * 2).clamp(0, max_off);
                        SHELF_APP_SCROLL.store(next, Ordering::SeqCst);
                        repaint_overlay(hwnd);
                    } else {
                        let prev = tab;
                        let next = cycle_tab(step_notches);
                        trigger_tab_transition(hwnd, prev, next);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONDOWN => {
                let (x, y) = client_to_body_dip(lparam);
                let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
                if EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                    && active_tab == TAB_MEDIA
                    && (158..=180).contains(&y)
                    && (20..=476).contains(&x)
                    && MEDIA.get().is_some_and(|m| m.snapshot().duration_ms > 0)
                {
                    IS_SCRUBBING.store(true, Ordering::SeqCst);
                    let _ = SetCapture(hwnd);
                    seek_media_at_x(x);
                    refresh_cached_snapshots();
                    repaint_overlay(hwnd);
                } else if EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                    && active_tab == TAB_SHELF
                    && !SHELF_APP_PICKER_OPEN.load(Ordering::SeqCst)
                    && (128..=260).contains(&y)
                    && (20..=436).contains(&x)
                {
                    let row = ((y - 128) / 22) as usize;
                    *SHELF_DRAG_CANDIDATE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some((row, x, y));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = client_to_body_dip(lparam);
                let (cur_w, cur_h) = current_dimensions_dip();
                let in_body = (0..cur_w).contains(&x) && (0..cur_h).contains(&y);
                let _ = SetCursor(
                    LoadCursorW(None, if in_body { IDC_HAND } else { IDC_ARROW })
                        .unwrap_or_default(),
                );
                if IS_SCRUBBING.load(Ordering::SeqCst) {
                    seek_media_at_x(x);
                    repaint_overlay(hwnd);
                } else {
                    if let Some((row, sx, sy)) = *SHELF_DRAG_CANDIDATE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        && ((x - sx).abs() >= 6 || (y - sy).abs() >= 6)
                    {
                        *SHELF_DRAG_CANDIDATE
                            .get_or_init(|| Mutex::new(None))
                            .lock()
                            .unwrap_or_else(|p| p.into_inner()) = None;
                        let item = with_file_shelf(|shelf| shelf.items().get(row).cloned());
                        if let Some(ShelfItem::File(path)) = item {
                            let _ = start_file_drag(&path);
                        }
                    }

                    let hover_changed = set_hover_pos(if in_body { Some((x, y)) } else { None });
                    if hover_changed && EXPANDED.load(Ordering::SeqCst) {
                        repaint_overlay(hwnd);
                    }

                    if in_body {
                        HOVER_OUTSIDE_TICKS.store(0, Ordering::SeqCst);
                        HOVER_CLOSE_ARMED.store(false, Ordering::SeqCst);
                        let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = TrackMouseEvent(&mut tme);

                        if settings_snapshot()
                            .is_some_and(|s| s.hover_open && !s.click_through_collapsed)
                            && !EXPANDED.load(Ordering::SeqCst)
                        {
                            {
                                let mut rig = SPRING_RIG
                                    .get_or_init(|| Mutex::new(SpringRig::default()))
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner());
                                rig.hover_glow.set_target(100.0);
                            }
                            if !HOVER_OPEN_ARMED.swap(true, Ordering::SeqCst) {
                                let _ = SetTimer(hwnd, HOVER_OPEN_TIMER_ID, 20, None);
                            }
                        }
                    } else {
                        HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                        let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                        if EXPANDED.load(Ordering::SeqCst)
                            && !PINNED_EXPANDED.load(Ordering::SeqCst)
                            && !MENU_OPEN.load(Ordering::SeqCst)
                            && !is_modal_edit_active()
                            && !IS_SCRUBBING.load(Ordering::SeqCst)
                            && (OPENED_BY_HOVER.load(Ordering::SeqCst)
                                || settings_snapshot().is_some_and(|s| s.hover_open))
                            && !HOVER_CLOSE_ARMED.swap(true, Ordering::SeqCst)
                        {
                            let _ = SetTimer(hwnd, HOVER_CLOSE_TIMER_ID, 110, None);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                let changed = set_hover_pos(None);
                {
                    let mut rig = SPRING_RIG
                        .get_or_init(|| Mutex::new(SpringRig::default()))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    rig.hover_glow.set_target(0.0);
                }
                if changed && EXPANDED.load(Ordering::SeqCst) {
                    repaint_overlay(hwnd);
                }
                if EXPANDED.load(Ordering::SeqCst)
                    && !PINNED_EXPANDED.load(Ordering::SeqCst)
                    && !MENU_OPEN.load(Ordering::SeqCst)
                    && !is_modal_edit_active()
                    && !IS_SCRUBBING.load(Ordering::SeqCst)
                    && (OPENED_BY_HOVER.load(Ordering::SeqCst)
                        || settings_snapshot().is_some_and(|s| s.hover_open))
                    && !HOVER_CLOSE_ARMED.swap(true, Ordering::SeqCst)
                {
                    let _ = SetTimer(hwnd, HOVER_CLOSE_TIMER_ID, 110, None);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = client_to_body_dip(lparam);
                *SHELF_DRAG_CANDIDATE
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                if IS_SCRUBBING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    seek_media_at_x(x);
                } else {
                    handle_click(hwnd, x, y);
                }
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

fn seek_media_at_x(x: i32) {
    let Some(media) = MEDIA.get() else {
        return;
    };
    let snap = media.snapshot();
    if snap.duration_ms == 0 {
        return;
    }
    let frac = ((x - 20) as f32 / 456.0).clamp(0.0, 1.0);
    let pos_ms = ((snap.duration_ms as f64) * (frac as f64)).round() as u64;
    media.seek_ms(pos_ms);
}

fn cycle_weather_city(current: &str) -> String {
    let trimmed = current.trim();
    if let Some(pos) = WEATHER_PRESET_CITIES
        .iter()
        .position(|c| c.eq_ignore_ascii_case(trimmed))
    {
        return WEATHER_PRESET_CITIES[(pos + 1) % WEATHER_PRESET_CITIES.len()].to_owned();
    }
    WEATHER_PRESET_CITIES[0].to_owned()
}

unsafe fn handle_click(hwnd: HWND, x: i32, y: i32) {
    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
        if LOOKUP_CLOSE_BUTTON.contains(x, y) {
            unsafe { close_quick_lookup(hwnd) };
            return;
        }
        if LOOKUP_SEARCH_BUTTON.contains(x, y) {
            unsafe { submit_quick_lookup(hwnd) };
            return;
        }
        if LOOKUP_CLEAR_BUTTON.contains(x, y) {
            if let Some(lookup) = LOOKUP.get() {
                lookup.clear_history();
            }
            return;
        }
        let cur_input = LOOKUP_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(app_q) = cur_input.strip_prefix('>')
            && (112..=222).contains(&y)
        {
            let row = ((y - 112) / 26) as usize;
            let matches = search_targets(launch_index(), app_q, 4);
            if let Some(target) = matches.get(row) {
                if x >= 352 {
                    with_file_shelf(|shelf| {
                        shelf.add_shortcut(&target.title, &target.target);
                    });
                    save_shelf_state();
                    unsafe { close_quick_lookup(hwnd) };
                    ACTIVE_TAB.store(TAB_SHELF, Ordering::SeqCst);
                    unsafe { begin_expand_transition(hwnd, true) };
                } else {
                    let _ = execute_target(&target.target);
                    unsafe { close_quick_lookup(hwnd) };
                }
            }
            return;
        }
        if let Some(lookup) = LOOKUP.get() {
            let snap = lookup.snapshot();
            if snap.status == LookupStatus::Idle && (112..=200).contains(&y) {
                let row = ((y - 112) / 22) as usize;
                if let Some(entry) = snap.recent.get(row) {
                    *LOOKUP_INPUT
                        .get_or_init(|| Mutex::new(String::new()))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = entry.query.clone();
                    lookup.lookup(&entry.query);
                }
            }
        }
        return;
    }

    if !EXPANDED.load(Ordering::SeqCst) {
        unsafe {
            begin_expand_transition(hwnd, true);
            update_active_provider_timer(hwnd, true);
            update_countdown_timer(hwnd);
        }
        return;
    }

    if HEADER_THEME_BUTTON.contains(x, y) {
        let cur = settings_snapshot().and_then(|s| s.theme.preset_name());
        let next_idx = cur
            .and_then(|c| theme::Theme::PRESET_NAMES.iter().position(|n| *n == c))
            .map(|i| (i + 1) % theme::Theme::PRESET_NAMES.len())
            .unwrap_or(0);
        if let Some(next_theme) = theme::Theme::named(theme::Theme::PRESET_NAMES[next_idx]) {
            let _ = update_saved_settings(|s| {
                s.theme = next_theme;
                s.accent_mode = AccentMode::Theme;
            });
        }
        return;
    }

    if HEADER_PILL_MODE_BUTTON.contains(x, y) {
        let next_mode = settings_snapshot()
            .map(|s| effective_pill_mode(&s).next())
            .unwrap_or_default();
        let _ = update_saved_settings(|s| {
            s.pill_mode = next_mode;
            s.game_overlay_enabled = next_mode == CollapsedPillMode::Telemetry;
        });
        return;
    }

    if HEADER_GAP_BUTTON.contains(x, y) {
        let next = settings_snapshot()
            .map(|s| next_top_gap_dip(s.top_gap_dip))
            .unwrap_or(14);
        if update_saved_settings(|s| s.top_gap_dip = next) {
            unsafe { present_overlay(hwnd) };
        }
        return;
    }

    if HEADER_SIZE_BUTTON.contains(x, y) {
        let next = settings_snapshot()
            .map(|s| next_scale_percent(s.scale_percent))
            .unwrap_or(100);
        if update_saved_settings(|s| s.scale_percent = next) {
            unsafe { present_overlay(hwnd) };
        }
        return;
    }

    if PIN_BUTTON.contains(x, y) {
        let next = !PINNED_EXPANDED.load(Ordering::SeqCst);
        PINNED_EXPANDED.store(next, Ordering::SeqCst);
        return;
    }

    if QUIT_BUTTON.contains(x, y) {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return;
    }

    if HIDE_BUTTON.contains(x, y) {
        unsafe {
            begin_expand_transition(hwnd, false);
            update_active_provider_timer(hwnd, false);
            update_countdown_timer(hwnd);
        }
        return;
    }

    if let Some(tab) = tab_at(x, y) {
        let prev = ACTIVE_TAB.load(Ordering::SeqCst);
        ACTIVE_TAB.store(tab, Ordering::SeqCst);
        unsafe {
            if prev != tab {
                trigger_tab_transition(hwnd, prev, tab);
            }
            update_active_provider_timer(hwnd, true);
            update_countdown_timer(hwnd);
        }
        return;
    }

    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => handle_media_click(hwnd, x, y),
        TAB_VOLUME => handle_volume_click(hwnd, x, y),
        TAB_CLIPBOARD => handle_clipboard_click(x, y),
        TAB_TIMER => handle_timer_click(hwnd, x, y),
        TAB_SYSTEM => {}
        TAB_PLAN => handle_plan_click(hwnd, x, y),
        TAB_TOOLS => handle_tools_click(hwnd, x, y),
        TAB_SHELF => handle_shelf_click(hwnd, x, y),
        TAB_SETTINGS => handle_settings_click(hwnd, x, y),
        _ => {}
    }
}

fn handle_media_click(_hwnd: HWND, x: i32, y: i32) {
    if (92..=118).contains(&y) {
        if let Some(media) = MEDIA.get() {
            if (96..=156).contains(&x) {
                media.select_source(None);
            } else if (164..=264).contains(&x) {
                if let Some(src) = media.snapshot().sources.first() {
                    media.select_source(Some(src.aumid.clone()));
                }
            } else if (270..=370).contains(&x) {
                if let Some(src) = media.snapshot().sources.get(1) {
                    media.select_source(Some(src.aumid.clone()));
                }
            } else if (376..=476).contains(&x)
                && let Some(src) = media.snapshot().sources.get(2)
            {
                media.select_source(Some(src.aumid.clone()));
            }
        }
        return;
    }
    if !settings_snapshot().is_some_and(|s| s.onboarding_completed)
        && ONBOARDING_GOT_IT_BUTTON.contains(x, y)
    {
        let _ = update_saved_settings(|s| s.onboarding_completed = true);
        return;
    }
    if (206..=248).contains(&y)
        && let Some(media) = MEDIA.get()
    {
        let action = if (20..162).contains(&x) {
            Some(TransportAction::Previous)
        } else if (177..319).contains(&x) {
            Some(TransportAction::TogglePlayback)
        } else if (334..476).contains(&x) {
            Some(TransportAction::Next)
        } else {
            None
        };
        if let Some(action) = action {
            media.transport(action);
        }
    }
}

fn handle_volume_click(hwnd: HWND, x: i32, y: i32) {
    // Clickable master volume slider track: y = 109..=126 (x = 28..=234)
    if (109..=126).contains(&y) && (28..=234).contains(&x) {
        if let Some(audio) = AUDIO.get() {
            let pct = (((x - 28) as f32 / 206.0) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            audio.action(AudioAction::SetPercent(pct));
        }
        return;
    }
    // Master output buttons: y = 128..156 (left card 20..242)
    if (128..=156).contains(&y) && x < 246 {
        if let Some(audio) = AUDIO.get() {
            let action = if (28..90).contains(&x) {
                Some(AudioAction::Down)
            } else if (97..165).contains(&x) {
                Some(AudioAction::ToggleMute)
            } else if (172..234).contains(&x) {
                Some(AudioAction::Up)
            } else {
                None
            };
            if let Some(action) = action {
                audio.action(action);
            }
        }
        return;
    }
    // Clickable brightness slider track: y = 109..=126 (x = 262..=468)
    if (109..=126).contains(&y) && (262..=468).contains(&x) {
        if let Some(brightness) = BRIGHTNESS.get() {
            let pct = (((x - 262) as f32 / 206.0) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            brightness.action(window_monitor_id(hwnd), BrightnessAction::SetPercent(pct));
        }
        return;
    }
    // Brightness buttons: y = 128..156 (right card 254..476)
    if (128..=156).contains(&y) && x >= 254 {
        if let Some(brightness) = BRIGHTNESS.get() {
            if (262..360).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Down);
            } else if (370..468).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Up);
            }
        }
        return;
    }
    // Compact 8-tile Quick Actions strip: y = 166..=198 (50x32 each, x = 20 + i*58, spans 20..476)
    if (166..=198).contains(&y) && x >= 20 {
        let idx = (x - 20) / 58;
        let offset = (x - 20) % 58;
        if (0..8).contains(&idx) && offset < 50 {
            match idx {
                0 => {
                    if let Some(ctrl) = CONTROLS.get() {
                        ctrl.action(ControlsAction::ToggleWifi);
                    }
                }
                1 => {
                    if let Some(ctrl) = CONTROLS.get() {
                        ctrl.action(ControlsAction::ToggleBluetooth);
                    }
                }
                2 => {
                    if let Some(audio) = AUDIO.get() {
                        audio.action(AudioAction::ToggleMicMute);
                    }
                }
                3 => {
                    if let Some(ctrl) = CONTROLS.get() {
                        ctrl.action(ControlsAction::ToggleNightTint);
                    }
                }
                4 => {
                    let _ = start_capture_session(
                        CaptureMode::ColorPicker,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                }
                5 => {
                    let _ = start_capture_session(
                        CaptureMode::Screenshot,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                }
                6 => {
                    let _ = start_capture_session(
                        CaptureMode::Ocr,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                }
                7 => unsafe {
                    let _ = LockWorkStation();
                },
                _ => {}
            }
            return;
        }
    }
    // Per-app audio sessions: y = 206..280 (up to 3 rows x 24px)
    if (206..=280).contains(&y)
        && let Some(audio) = AUDIO.get()
    {
        let row = ((y - 206) / 24) as usize;
        let snap = audio.snapshot();
        if let Some(sess) = snap.sessions.get(row) {
            let pid = sess.pid;
            if (316..362).contains(&x) {
                audio.action(AudioAction::AppDelta {
                    pid,
                    increase: false,
                });
            } else if (368..414).contains(&x) {
                audio.action(AudioAction::AppDelta {
                    pid,
                    increase: true,
                });
            } else if (420..476).contains(&x) {
                audio.action(AudioAction::AppToggleMute { pid });
            }
        }
    }
}

fn handle_clipboard_click(x: i32, y: i32) {
    if CLIP_CAPTURE_BUTTON.contains(x, y) {
        if let Some(clipboard) = CLIPBOARD.get() {
            let enabled = clipboard.snapshot().enabled;
            let _ = save_clipboard_setting(!enabled);
        }
        return;
    }
    if CLIP_IMAGES_BUTTON.contains(x, y) {
        if let Some(clipboard) = CLIPBOARD.get() {
            let enabled = clipboard.snapshot().images_enabled;
            let _ = save_clipboard_images_setting(!enabled);
        }
        return;
    }
    if CLIP_CLEAR_BUTTON.contains(x, y) {
        if let Some(clipboard) = CLIPBOARD.get() {
            clipboard.clear();
        }
        return;
    }
    let Some(clipboard) = CLIPBOARD.get() else {
        return;
    };
    let snap = clipboard.snapshot();
    // Pinned bar at y = 126..148 if present
    let has_pinned = !snap.pinned.is_empty();
    if has_pinned && (126..=148).contains(&y) {
        if x >= 440 {
            clipboard.unpin_item(0);
        } else {
            clipboard.copy_pinned(0);
        }
        return;
    }
    let list_top = if has_pinned { 156 } else { 128 };
    if (list_top..=268).contains(&y) {
        let image_rows = snap.images.len().min(1);
        if image_rows > 0 && y >= 210 {
            if x >= 440 {
                clipboard.delete_image(0);
            } else {
                clipboard.copy_image(0);
            }
            return;
        }
        let vis_row = ((y - list_top) / 24) as usize;
        if vis_row < snap.items.len() {
            if x >= 440 {
                clipboard.delete(vis_row);
            } else if x >= 400 {
                clipboard.pin_item(vis_row);
            } else {
                clipboard.copy_item(vis_row);
            }
        }
    }
}

fn handle_timer_click(hwnd: HWND, x: i32, y: i32) {
    if (92..=122).contains(&y) {
        let mode = match x {
            20..=164 => Some(TIMER_MODE_COUNTDOWN),
            176..=320 => Some(TIMER_MODE_STOPWATCH),
            332..=476 => Some(TIMER_MODE_POMODORO),
            _ => None,
        };
        if let Some(mode) = mode {
            TIMER_MODE.store(mode, Ordering::SeqCst);
            unsafe { update_countdown_timer(hwnd) };
        }
        return;
    }
    let mode = TIMER_MODE.load(Ordering::SeqCst);
    if mode == TIMER_MODE_COUNTDOWN && (164..=194).contains(&y) {
        let minutes = match x {
            20..=164 => Some(5),
            176..=320 => Some(10),
            332..=476 => Some(25),
            _ => None,
        };
        if let Some(minutes) = minutes {
            with_countdown(|timer| timer.select_minutes(minutes));
            unsafe { update_countdown_timer(hwnd) };
        }
    } else if mode == TIMER_MODE_COUNTDOWN && (204..=246).contains(&y) {
        match x {
            20..=164 => with_countdown(|timer| timer.adjust_minutes(-1, Instant::now())),
            176..=320 => with_countdown(|timer| {
                if timer.is_finished() {
                    timer.reset();
                }
                timer.toggle(Instant::now());
            }),
            332..=476 => with_countdown(|timer| timer.adjust_minutes(1, Instant::now())),
            _ => {}
        }
        unsafe { update_countdown_timer(hwnd) };
    } else if mode == TIMER_MODE_STOPWATCH && (194..=234).contains(&y) {
        match x {
            20..=164 => {
                let _ = with_stopwatch(|sw| sw.record_lap(Instant::now()));
            }
            176..=320 => with_stopwatch(Stopwatch::reset),
            332..=476 => with_stopwatch(|stopwatch| stopwatch.toggle(Instant::now())),
            _ => {}
        }
        unsafe { update_countdown_timer(hwnd) };
    } else if mode == TIMER_MODE_POMODORO && (198..=238).contains(&y) {
        match x {
            84..=234 => with_pomodoro(PomodoroTimer::reset),
            262..=412 => with_pomodoro(|pomodoro| pomodoro.toggle(Instant::now())),
            _ => {}
        }
        unsafe { update_countdown_timer(hwnd) };
    }
}

fn handle_plan_click(_hwnd: HWND, x: i32, y: i32) {
    if CAL_PREV_BUTTON.contains(x, y) {
        CALENDAR_OFFSET_MONTHS.fetch_sub(1, Ordering::SeqCst);
    } else if CAL_NEXT_BUTTON.contains(x, y) {
        CALENDAR_OFFSET_MONTHS.fetch_add(1, Ordering::SeqCst);
    } else if PLAN_WEATHER_UNIT_BUTTON.contains(x, y) {
        let next = !settings_snapshot().is_some_and(|s| s.weather_fahrenheit);
        let _ = update_saved_settings(|s| s.weather_fahrenheit = next);
    } else if PLAN_WEATHER_TOGGLE_BUTTON.contains(x, y)
        && !settings_snapshot().is_some_and(|s| s.weather_enabled)
    {
        if update_saved_settings(|s| {
            s.weather_enabled = true;
            if s.weather_city.trim().is_empty() {
                s.weather_city = WEATHER_PRESET_CITIES[0].to_owned();
            }
        }) && let Some(weather) = WEATHER.get()
        {
            let settings = settings_snapshot().unwrap_or_default();
            weather.configure(true, &settings.weather_city);
        }
    } else if settings_snapshot().is_some_and(|s| s.weather_enabled)
        && PLAN_WEATHER_CITY_BUTTON.contains(x, y)
    {
        let next_city = cycle_weather_city(
            &settings_snapshot()
                .map(|s| s.weather_city)
                .unwrap_or_default(),
        );
        if update_saved_settings(|s| s.weather_city = next_city.clone())
            && let Some(weather) = WEATHER.get()
        {
            weather.configure(true, &next_city);
        }
    } else if settings_snapshot().is_some_and(|s| s.weather_enabled)
        && PLAN_WEATHER_REFRESH_BUTTON.contains(x, y)
        && let Some(weather) = WEATHER.get()
    {
        weather.refresh_now();
    }
}

fn handle_tools_click(hwnd: HWND, x: i32, y: i32) {
    if (92..=124).contains(&y) {
        let page = match x {
            20..=166 => Some(TOOL_COLOR),
            175..=321 => Some(TOOL_SHOT_OCR),
            330..=476 => Some(TOOL_QR),
            _ => None,
        };
        if let Some(p) = page {
            TOOL_PAGE.store(p, Ordering::SeqCst);
        }
        return;
    }

    match TOOL_PAGE.load(Ordering::SeqCst) {
        TOOL_COLOR => {
            if (132..=162).contains(&y) && (20..=226).contains(&x) {
                let _ = start_capture_session(
                    CaptureMode::ColorPicker,
                    hwnd.0 as isize,
                    WM_CAPTURE_FINISHED,
                );
            } else if (132..=162).contains(&y)
                && let Some(picked) = LAST_COLOR_PICK
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
            {
                if (236..=350).contains(&x) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &picked.hex);
                } else if (360..=476).contains(&x) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &picked.rgb_css);
                }
            }
        }
        TOOL_SHOT_OCR => {
            if (132..=164).contains(&y) {
                if (20..=242).contains(&x) {
                    let _ = start_capture_session(
                        CaptureMode::Screenshot,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                } else if (254..=476).contains(&x) {
                    let _ = start_capture_session(
                        CaptureMode::Ocr,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                }
            } else if (172..=198).contains(&y) && (362..=476).contains(&x) {
                let txt = LAST_OCR_TEXT
                    .get_or_init(|| Mutex::new(String::new()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if !txt.is_empty() {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &txt);
                }
            }
        }
        TOOL_QR if (132..=162).contains(&y) && (20..=236).contains(&x) => {
            QR_USE_CUSTOM.store(!QR_USE_CUSTOM.load(Ordering::SeqCst), Ordering::SeqCst);
        }
        _ => {}
    }
}

fn handle_shelf_click(hwnd: HWND, x: i32, y: i32) {
    if SHELF_ADD_FILE_BUTTON.contains(x, y) {
        SHELF_APP_PICKER_OPEN.store(false, Ordering::SeqCst);
        open_shelf_file_picker(hwnd);
        return;
    }
    if SHELF_ADD_APP_BUTTON.contains(x, y) {
        let next = !SHELF_APP_PICKER_OPEN.load(Ordering::SeqCst);
        SHELF_APP_PICKER_OPEN.store(next, Ordering::SeqCst);
        SHELF_APP_SCROLL.store(0, Ordering::SeqCst);
        return;
    }
    if SHELF_PASTE_BUTTON.contains(x, y) {
        SHELF_APP_PICKER_OPEN.store(false, Ordering::SeqCst);
        paste_into_shelf(hwnd);
        SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
        return;
    }
    if SHELF_CLEAR_BUTTON.contains(x, y) {
        SHELF_APP_PICKER_OPEN.store(false, Ordering::SeqCst);
        with_file_shelf(FileShelf::clear);
        save_shelf_state();
        SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
        return;
    }
    if SHELF_APP_PICKER_OPEN.load(Ordering::SeqCst) {
        if (128..=260).contains(&y) && (20..=476).contains(&x) {
            let row = ((y - 128) / 22) as usize;
            let offset = SHELF_APP_SCROLL.load(Ordering::SeqCst).max(0) as usize;
            if let Some(app) = launch_index().get(offset + row) {
                let added = with_file_shelf(|shelf| {
                    let path = PathBuf::from(&app.target);
                    if !app.target.starts_with("ms-settings:")
                        && !app.target.starts_with("shell:")
                        && path.exists()
                    {
                        shelf.add([path]) > 0
                    } else {
                        shelf.add_shortcut(&app.title, &app.target)
                    }
                });
                if added {
                    save_shelf_state();
                    SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
                }
                SHELF_APP_PICKER_OPEN.store(false, Ordering::SeqCst);
            }
        }
        return;
    }
    if (128..=260).contains(&y) {
        let row = ((y - 128) / 22) as usize;
        if x >= 440 {
            with_file_shelf(|shelf| {
                let _ = shelf.remove(row);
            });
            save_shelf_state();
        } else {
            open_shelf_item(hwnd, row);
        }
    }
}

fn handle_settings_click(hwnd: HWND, x: i32, y: i32) {
    let prev_page = STYLE_PAGE.load(Ordering::SeqCst);
    if STYLE_COLORS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_COLORS, Ordering::SeqCst);
        unsafe { trigger_subpage_slide(hwnd, -1) };
        return;
    }
    if STYLE_OPTIONS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_OPTIONS, Ordering::SeqCst);
        let dir = if prev_page > STYLE_PAGE_OPTIONS {
            -1
        } else {
            1
        };
        unsafe { trigger_subpage_slide(hwnd, dir) };
        return;
    }
    if STYLE_PREFS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_PREFS, Ordering::SeqCst);
        let dir = if prev_page > STYLE_PAGE_PREFS { -1 } else { 1 };
        unsafe { trigger_subpage_slide(hwnd, dir) };
        return;
    }
    if STYLE_SHELL_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_SHELL, Ordering::SeqCst);
        unsafe { trigger_subpage_slide(hwnd, 1) };
        return;
    }
    match STYLE_PAGE.load(Ordering::SeqCst) {
        STYLE_PAGE_COLORS => {
            if (465..=482).contains(&x) && (THEME_VIEWPORT_TOP..=THEME_VIEWPORT_BOTTOM).contains(&y)
            {
                let max_scroll = max_theme_scroll_px();
                let frac = ((y - THEME_VIEWPORT_TOP) as f32
                    / (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP).max(1) as f32)
                    .clamp(0.0, 1.0);
                let target = (frac * max_scroll as f32).round() as i32;
                STYLE_THEME_SCROLL_PX.store(target.clamp(0, max_scroll), Ordering::SeqCst);
            } else if let Some(index) = settings_palette_index(x, y)
                && let Some(name) = theme::Theme::PRESET_NAMES.get(index)
                && let Some(next_theme) = theme::Theme::named(name)
            {
                let _ = update_saved_settings(|settings| {
                    settings.theme = next_theme;
                    settings.accent_mode = AccentMode::Theme;
                });
            } else if STYLE_ACCENT_MODE_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.accent_mode.next())
                    .unwrap_or_default();
                let _ = update_saved_settings(|s| s.accent_mode = next);
            } else if STYLE_CUSTOM_ACCENT_BUTTON.contains(x, y) {
                let current = settings_snapshot()
                    .map(|s| s.theme.accent)
                    .unwrap_or_default();
                if let Some(accent) = unsafe { choose_custom_accent(hwnd, current) } {
                    let _ = update_saved_settings(|settings| {
                        settings.theme.accent = accent;
                        settings.accent_mode = AccentMode::Theme;
                    });
                }
            } else if STYLE_BACKDROP_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.backdrop_material.next())
                    .unwrap_or_default();
                if update_saved_settings(|s| s.backdrop_material = next) {
                    unsafe { present_overlay(hwnd) };
                }
            } else if STYLE_ANIM_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.animation_style.next())
                    .unwrap_or_default();
                let _ = update_saved_settings(|s| s.animation_style = next);
            }
        }
        STYLE_PAGE_OPTIONS => {
            if STYLE_FULLSCREEN_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_none_or(|s| !s.fullscreen_hidden);
                if update_saved_settings(|settings| settings.fullscreen_hidden = enabled) {
                    unsafe { update_fullscreen_state(hwnd) };
                }
            } else if STYLE_STARTUP_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_some_and(|s| s.start_with_windows);
                save_startup_setting(enabled);
            } else if STYLE_SOUND_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_some_and(|s| s.timer_alerts_enabled);
                update_saved_settings(|settings| settings.timer_alerts_enabled = enabled);
            } else if STYLE_SHAPE_BUTTON.contains(x, y) {
                let shape = settings_snapshot()
                    .map(|s| s.shape.next())
                    .unwrap_or_default();
                if update_saved_settings(|s| s.shape = shape) {
                    unsafe {
                        set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
                        position_overlay(hwnd);
                    }
                }
            } else if STYLE_SPECTRUM_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.spectrum_style.next())
                    .unwrap_or_default();
                if update_saved_settings(|s| s.spectrum_style = next) {
                    unsafe { sync_spectrum_gate(hwnd, EXPANDED.load(Ordering::SeqCst)) };
                }
            } else if STYLE_GAME_HUD_BUTTON.contains(x, y) {
                unsafe { toggle_game_hud(hwnd) };
            } else if STYLE_DND_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.respect_dnd);
                let _ = update_saved_settings(|s| s.respect_dnd = next);
            } else if STYLE_WEATHER_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.weather_enabled);
                if update_saved_settings(|s| {
                    s.weather_enabled = next;
                    if next && s.weather_city.trim().is_empty() {
                        s.weather_city = WEATHER_PRESET_CITIES[0].to_owned();
                    }
                }) && let Some(weather) = WEATHER.get()
                {
                    let settings = settings_snapshot().unwrap_or_default();
                    weather.configure(settings.weather_enabled, &settings.weather_city);
                }
            }
        }
        STYLE_PAGE_PREFS => {
            if PREFS_MOTION_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_some_and(|s| s.reduced_motion);
                update_saved_settings(|s| s.reduced_motion = enabled);
            } else if PREFS_CLICK_THROUGH_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_some_and(|s| s.click_through_collapsed);
                if update_saved_settings(|s| s.click_through_collapsed = enabled) {
                    unsafe { update_click_through_style(hwnd) };
                }
            } else if PREFS_FOLLOW_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.follow_mode.toggle())
                    .unwrap_or_default();
                if update_saved_settings(|s| s.follow_mode = next) {
                    unsafe { position_overlay(hwnd) };
                }
            } else if PREFS_LANG_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.language.next())
                    .unwrap_or_default();
                update_saved_settings(|s| s.language = next);
            } else if PREFS_NOTIF_BUTTON.contains(x, y) {
                let enabled = !settings_snapshot().is_some_and(|s| s.notifications_enabled);
                if update_saved_settings(|s| s.notifications_enabled = enabled)
                    && let Some(notifs) = NOTIFICATIONS.get()
                {
                    notifs.set_enabled(enabled);
                }
            } else if PREFS_SHELF_PERSIST_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.shelf_persist);
                if update_saved_settings(|s| s.shelf_persist = next) {
                    save_shelf_state();
                }
            } else if PREFS_OFFSET_LEFT_BUTTON.contains(x, y)
                || PREFS_OFFSET_RIGHT_BUTTON.contains(x, y)
            {
                let delta = if PREFS_OFFSET_LEFT_BUTTON.contains(x, y) {
                    -40
                } else {
                    40
                };
                let mode = settings_snapshot()
                    .map(|s| s.follow_mode)
                    .unwrap_or_default();
                if let Some((_, device, _)) = unsafe { target_monitor_info(hwnd, mode) }
                    && update_saved_settings(|s| s.adjust_monitor_offset_dip(&device, delta))
                {
                    unsafe { position_overlay(hwnd) };
                }
            } else if PREFS_WEEKDAY_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.first_day_monday);
                let _ = update_saved_settings(|s| s.first_day_monday = next);
            } else if PREFS_CLOCK_24H_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.clock_24h);
                let _ = update_saved_settings(|s| s.clock_24h = next);
            }
        }
        STYLE_PAGE_SHELL => {
            if (130..=156).contains(&y) {
                for (i, pct) in SCALE_PRESETS.iter().enumerate() {
                    if ButtonRect::new(20 + i as i32 * 78, 130, 74, 26).contains(x, y) {
                        if update_saved_settings(|s| s.scale_percent = *pct) {
                            unsafe { present_overlay(hwnd) };
                        }
                        return;
                    }
                }
            }
            if SHELL_TOP_GAP_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| next_top_gap_dip(s.top_gap_dip))
                    .unwrap_or(14);
                if update_saved_settings(|s| s.top_gap_dip = next) {
                    unsafe { present_overlay(hwnd) };
                }
            } else if SHELL_EDGE_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.edge.next())
                    .unwrap_or_default();
                if update_saved_settings(|s| s.edge = next) {
                    unsafe { position_overlay(hwnd) };
                }
            } else if SHELL_HOVER_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.hover_open);
                let _ = update_saved_settings(|s| s.hover_open = next);
            } else if SHELL_SLIM_MAX_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.slim_on_maximized);
                if update_saved_settings(|s| s.slim_on_maximized = next) {
                    unsafe { update_fullscreen_state(hwnd) };
                }
            } else if SHELL_PILL_MODE_BUTTON.contains(x, y) {
                let next_mode = settings_snapshot()
                    .map(|s| effective_pill_mode(&s).next())
                    .unwrap_or_default();
                let _ = update_saved_settings(|s| {
                    s.pill_mode = next_mode;
                    s.game_overlay_enabled = next_mode == CollapsedPillMode::Telemetry;
                });
            } else if SHELL_AGENTS_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.agents_enabled);
                let _ = update_saved_settings(|s| s.agents_enabled = next);
            } else if SHELL_FOCUS_BUTTON.contains(x, y) {
                toggle_focus_mode(hwnd);
            } else if SHELL_HIDE_NOW_BUTTON.contains(x, y) {
                unsafe { toggle_overlay(hwnd) };
            } else if SHELL_REMOVE_STARTUP_BUTTON.contains(x, y) {
                save_startup_setting(false);
            } else if SHELL_QUIT_NOW_BUTTON.contains(x, y) {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
        }
        _ => {}
    }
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
        shelf_items: with_file_shelf(|shelf| shelf.items().to_vec()),
    }
}

fn refresh_cached_snapshots() {
    let snap = Arc::new(build_snapshots_now());
    if let Some(cell) = CACHED_SNAPS.get() {
        *cell.lock().unwrap_or_else(|p| p.into_inner()) = snap;
    } else {
        let _ = CACHED_SNAPS.set(Mutex::new(snap));
    }
}

fn cached_snapshots() -> Arc<ExpandedSnapshots> {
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
    if effective_pill_mode(settings) == CollapsedPillMode::Telemetry {
        return (GAME_HUD_WIDTH, GAME_HUD_HEIGHT);
    }
    let dnd_active = settings.respect_dnd && snaps.dnd.active;
    (
        compute_idle_width_dip(settings, &snaps.weather, dnd_active),
        COLLAPSED_HEIGHT,
    )
}

fn selftest() {
    println!("SuperiorIsland self-test");
    println!("Settings: {:?}", Settings::load());
    println!("Modules:");
    for module in modules::defaults() {
        println!("  {} ({})", module.title(), module.id());
    }
    println!("RESULT: self-test completed");
}

fn probe() {
    println!("SuperiorIsland live Windows provider probe");
    let primary_monitor =
        unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let system_dpi = unsafe { GetDpiForSystem() };
    println!("System DPI: {system_dpi}");
    println!(
        "Package identity: {}",
        notifications::has_package_identity()
    );

    let (media, media_worker) = MediaClient::start_with_notify(0, 0);
    let (audio, audio_worker) = AudioClient::start_with_notify(0, 0);
    let (controls, controls_worker) = ControlsClient::start_with_notify(0, 0);
    let (brightness, brightness_worker) = BrightnessClient::start_with_notify(0, 0);
    let (system, system_worker) = SystemClient::start_with_notify(0, 0);
    let (privacy, privacy_worker) = PrivacyClient::start_with_notify(0, 0);
    let (notifs, notifs_worker) = NotificationClient::start_with_notify(true, 0, 0);
    let (bluetooth, bluetooth_worker) = BluetoothClient::start_with_notify(0, 0);
    bluetooth.set_enabled(true);

    media.refresh();
    audio.refresh();
    controls.refresh();
    brightness.refresh(primary_monitor.0 as isize);
    system.refresh();
    bluetooth.refresh();
    std::thread::sleep(std::time::Duration::from_millis(600));
    system.refresh();
    std::thread::sleep(std::time::Duration::from_millis(450));

    println!("Media: {:?}", media.snapshot());
    println!("Audio: {:?}", audio.snapshot());
    println!("Controls: {:?}", controls.snapshot());
    println!("Brightness: {:?}", brightness.snapshot());
    println!(
        "Brightness probe write: {}",
        BrightnessClient::probe_hardware_write()
    );
    println!("System: {:?}", system.snapshot());
    println!("Bluetooth: {:?}", bluetooth.snapshot());
    println!("DND: {:?}", dnd::query_dnd_status());
    println!("Privacy: {:?}", privacy.snapshot());
    println!("Notifications: {:?}", notifs.snapshot());
    println!("Lock keys: {:?}", read_lock_keys());
    println!("Agents (passive sample): {:?}", sample_local_agents(true));
    println!(
        "Watchdog: {:?}",
        with_watchdog(|watchdog| watchdog.snapshot())
    );

    media.shutdown();
    audio.shutdown();
    controls.shutdown();
    brightness.shutdown();
    system.shutdown();
    privacy.shutdown();
    notifs.shutdown();
    bluetooth.shutdown();
    let _ = media_worker.join();
    let _ = audio_worker.join();
    let _ = controls_worker.join();
    let _ = brightness_worker.join();
    let _ = system_worker.join();
    let _ = privacy_worker.join();
    let _ = notifs_worker.join();
    let _ = bluetooth_worker.join();
    println!("RESULT: probe completed");
}

fn render_preview_bmp(
    path: &std::path::Path,
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
    expanded: bool,
    settings: &Settings,
) -> std::result::Result<&'static str, String> {
    let snaps = build_snapshots_now();
    render_preview_bmp_with_snaps(path, width_dip, height_dip, dpi, expanded, settings, &snaps)
}

fn render_preview_bmp_with_snaps(
    path: &std::path::Path,
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
    expanded: bool,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) -> std::result::Result<&'static str, String> {
    let spec = ShaderBmpSpec {
        path,
        width_dip,
        height_dip,
        pad_dip: SHADOW_PAD,
        dpi,
        theme: effective_theme(settings, &snaps.media),
        shape: settings.shape,
        time_sec: 1.25,
    };
    if let Ok(backend) = render_shader_bmp(spec, |s| {
        s.set_origin(SHADOW_PAD as f32, SHADOW_PAD as f32);
        paint_overlay_surface_with_snaps(s, width_dip, height_dip, expanded, settings, snaps);
    }) {
        return Ok(backend);
    }
    let tw = width_dip + SHADOW_PAD * 2;
    let th = height_dip + SHADOW_PAD * 2;
    render_to_bmp(path, tw, th, dpi, |s| {
        paint_layered_overlay_with_snaps(
            s, width_dip, height_dip, SHADOW_PAD, expanded, settings, snaps,
        );
    })
    .map_err(|e| e.to_string())
}

fn screenshot_selftest(out_dir: &str) {
    let dir = PathBuf::from(out_dir);
    let _ = std::fs::create_dir_all(&dir);
    let settings = Settings::default();
    let prev_tab = ACTIVE_TAB.load(Ordering::SeqCst);

    let b1 = render_preview_bmp(
        &dir.join("collapsed.bmp"),
        COLLAPSED_WIDTH,
        COLLAPSED_HEIGHT,
        96,
        false,
        &settings,
    );
    ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
    let b2 = render_preview_bmp(
        &dir.join("expanded.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &settings,
    );
    let b3 = render_preview_bmp(
        &dir.join("expanded-hidpi.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        144,
        true,
        &settings,
    );
    ACTIVE_TAB.store(TAB_SETTINGS, Ordering::SeqCst);
    let b4 = render_preview_bmp(
        &dir.join("style.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &settings,
    );

    let mut tokyo = settings.clone();
    tokyo.accent_mode = AccentMode::Theme;
    tokyo.theme = theme::Theme::named("tokyo-night").unwrap_or_default();
    ACTIVE_TAB.store(TAB_SYSTEM, Ordering::SeqCst);
    let b5 = render_preview_bmp(
        &dir.join("tokyo-night.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &tokyo,
    );

    let mut snowfall = settings.clone();
    snowfall.accent_mode = AccentMode::Theme;
    snowfall.theme = theme::Theme::named("snowfall").unwrap_or_default();
    ACTIVE_TAB.store(TAB_VOLUME, Ordering::SeqCst);
    let b6 = render_preview_bmp(
        &dir.join("snowfall.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &snowfall,
    );

    let mut weather_snaps = build_snapshots_now();
    weather_snaps.weather = WeatherSnapshot {
        status: WeatherStatus::Ready,
        city: "Delhi".to_owned(),
        temp_c: 15.0,
        feels_like_c: 14.0,
        humidity_pct: 58,
        wind_kmh: 9.0,
        weather_code: 2,
        condition: "Clear".to_owned(),
    };
    weather_snaps.system.cpu_percent = Some(34);
    weather_snaps.system.gpu_percent = Some(18);
    weather_snaps.system.memory_percent = Some(62);
    weather_snaps.system.battery = BatteryStatus::Percent(79);
    weather_snaps.system.download_bytes_per_second = Some(420_000);
    weather_snaps.system.upload_bytes_per_second = Some(85_000);

    let mut weather_pill = settings.clone();
    weather_pill.accent_mode = AccentMode::Theme;
    weather_pill.pill_mode = CollapsedPillMode::Weather;
    weather_pill.weather_enabled = true;
    weather_pill.weather_city = "Delhi".to_owned();
    let b7 = render_preview_bmp_with_snaps(
        &dir.join("collapsed-weather.bmp"),
        224,
        COLLAPSED_HEIGHT,
        96,
        false,
        &weather_pill,
        &weather_snaps,
    );

    let mut clock_weather_pill = settings.clone();
    clock_weather_pill.accent_mode = AccentMode::Theme;
    clock_weather_pill.pill_mode = CollapsedPillMode::ClockMedia;
    clock_weather_pill.weather_enabled = true;
    clock_weather_pill.weather_city = "Delhi".to_owned();
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-clock-weather.bmp"),
        COLLAPSED_WIDTH + 48,
        COLLAPSED_HEIGHT,
        96,
        false,
        &clock_weather_pill,
        &weather_snaps,
    );
    clock_weather_pill.shape = OverlayShape::Notch;
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-notch.bmp"),
        COLLAPSED_WIDTH + 48,
        COLLAPSED_HEIGHT,
        96,
        false,
        &clock_weather_pill,
        &weather_snaps,
    );
    clock_weather_pill.shape = OverlayShape::Square;
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-square.bmp"),
        COLLAPSED_WIDTH + 48,
        COLLAPSED_HEIGHT,
        96,
        false,
        &clock_weather_pill,
        &weather_snaps,
    );
    let mut tel_pill = settings.clone();
    tel_pill.pill_mode = CollapsedPillMode::Telemetry;
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-telemetry.bmp"),
        GAME_HUD_WIDTH,
        COLLAPSED_HEIGHT,
        96,
        false,
        &tel_pill,
        &weather_snaps,
    );
    let mut net_pill = settings.clone();
    net_pill.pill_mode = CollapsedPillMode::NetSpeed;
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-netspeed.bmp"),
        228,
        COLLAPSED_HEIGHT,
        96,
        false,
        &net_pill,
        &weather_snaps,
    );
    let mut bat_pill = settings.clone();
    bat_pill.pill_mode = CollapsedPillMode::Battery;
    let _ = render_preview_bmp_with_snaps(
        &dir.join("collapsed-battery.bmp"),
        208,
        COLLAPSED_HEIGHT,
        96,
        false,
        &bat_pill,
        &weather_snaps,
    );

    let icon_cache = ICON_CACHE.get_or_init(IconCache::new_offline);
    let mut shelf_snaps = build_snapshots_now();
    let sample_items = vec![
        ShelfItem::Shortcut {
            label: "File Explorer".to_owned(),
            target: "C:\\Windows\\explorer.exe".to_owned(),
        },
        ShelfItem::Shortcut {
            label: "Notepad".to_owned(),
            target: "C:\\Windows\\notepad.exe".to_owned(),
        },
        ShelfItem::Shortcut {
            label: "Settings".to_owned(),
            target: "ms-settings:display".to_owned(),
        },
        ShelfItem::File(PathBuf::from("C:\\Windows\\System32\\cmd.exe")),
        ShelfItem::Snippet("Clipboard quick note snippet".to_owned()),
    ];
    for item in &sample_items {
        match item {
            ShelfItem::File(path) => {
                let _ = icon_cache.resolve_sync(&path.to_string_lossy());
            }
            ShelfItem::Shortcut { target, .. } => {
                let _ = icon_cache.resolve_sync(target);
            }
            ShelfItem::Snippet(_) => {}
        }
    }
    shelf_snaps.shelf_items = sample_items;

    let mut obsidian = settings.clone();
    obsidian.accent_mode = AccentMode::Theme;
    obsidian.theme = theme::Theme::named("midnight-obsidian").unwrap_or_default();
    ACTIVE_TAB.store(TAB_SHELF, Ordering::SeqCst);
    let b8 = render_preview_bmp_with_snaps(
        &dir.join("shelf.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &obsidian,
        &shelf_snaps,
    );

    let mut pitch = settings.clone();
    pitch.accent_mode = AccentMode::Theme;
    pitch.theme = theme::Theme::named("pitch-dark").unwrap_or_default();
    ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
    let b9 = render_preview_bmp(
        &dir.join("tools.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &pitch,
    );

    ACTIVE_TAB.store(prev_tab, Ordering::SeqCst);

    match (b1, b2, b3, b4, b5, b6, b7, b8, b9) {
        (Ok(s1), Ok(s2), Ok(s3), Ok(s4), Ok(s5), Ok(s6), Ok(s7), Ok(s8), Ok(s9)) => {
            println!(
                "Screenshot selftest succeeded ({s1} / {s2} / {s3} / {s4} / {s5} / {s6} / {s7} / {s8} / {s9}) in {}",
                dir.display()
            );
        }
        r => {
            eprintln!("Screenshot selftest failed: {r:?}");
            std::process::exit(1);
        }
    }
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--selftest") {
        selftest();
        return;
    }
    if args.iter().any(|arg| arg == "--probe") {
        probe();
        return;
    }
    if let Some(index) = args.iter().position(|arg| arg == "--screenshot") {
        let dir = args
            .get(index + 1)
            .map(String::as_str)
            .unwrap_or("screenshots");
        screenshot_selftest(dir);
        return;
    }

    let (mut settings, migrated) = Settings::load_with_migration();
    if migrated && !args.iter().any(|arg| arg == "--theme") {
        let _ = settings.save();
    }
    if let Some(index) = args.iter().position(|arg| arg == "--theme") {
        let Some(name) = args.get(index + 1) else {
            eprintln!(
                "Usage: superior-island --theme <{}>",
                theme::Theme::PRESET_NAMES.join("|")
            );
            return;
        };
        let Some(theme) = theme::Theme::named(name) else {
            eprintln!(
                "Unknown theme '{name}'. Choose one of: {}.",
                theme::Theme::PRESET_NAMES.join(", ")
            );
            return;
        };
        settings.theme = theme;
        if let Err(error) = settings.save() {
            eprintln!("Could not save theme settings: {error}");
            return;
        }
        println!("Saved the {name} theme.");
        return;
    }

    let class_name = wstr(CLASS_NAME);
    let instance_mutex = unsafe {
        let mutex_name = wstr("Local\\SuperiorIsland.SingleInstance");
        let mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            match FindWindowW(PCWSTR(class_name.as_ptr()), w!("SuperiorIsland")) {
                Ok(existing) if !existing.0.is_null() => {
                    if let Err(error) =
                        PostMessageW(existing, WM_ACTIVATE_EXISTING, WPARAM(0), LPARAM(0))
                    {
                        eprintln!("Could not activate the running SuperiorIsland window: {error}");
                    }
                }
                Ok(_) => eprintln!("Could not find the running SuperiorIsland window."),
                Err(error) => {
                    eprintln!("Could not find the running SuperiorIsland window: {error}");
                }
            }
            drop(mutex);
            return;
        }
        mutex
    };

    let _ = START_INSTANT.set(Instant::now());
    let _ = SETTINGS.set(Mutex::new(settings.clone()));
    let mut feature_modules = modules::defaults();
    for module in &mut feature_modules {
        module.on_enable(&settings);
    }

    unsafe {
        let ole_ok = OleInitialize(None).is_ok();
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let system_dpi = GetDpiForSystem();
        if system_dpi > 0 {
            DPI.store(system_dpi, Ordering::SeqCst);
        }

        let instance = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: WNDCLASS_STYLES(0),
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            hIcon: load_app_icon(false).unwrap_or_default(),
            hIconSm: load_app_icon(true).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return;
        }

        let init_x = (GetSystemMetrics(SM_CXSCREEN) - dip(COLLAPSED_WIDTH + SHADOW_PAD * 2)) / 2;
        let init_y = dip(settings.effective_top_gap_dip()) - dip(SHADOW_PAD);
        let init_w = dip(COLLAPSED_WIDTH + SHADOW_PAD * 2);
        let init_h = dip(COLLAPSED_HEIGHT + SHADOW_PAD * 2);
        let cap_w = (dip(EXPANDED_WIDTH + SHADOW_PAD * 2) as u32).max(600);
        let cap_h = (dip(EXPANDED_HEIGHT + SHADOW_PAD * 2) as u32).max(400);

        let gpu_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            PCWSTR(class_name.as_ptr()),
            w!("SuperiorIsland"),
            WS_POPUP,
            init_x,
            init_y,
            init_w,
            init_h,
            None,
            None,
            instance,
            None,
        )
        .unwrap_or_default();

        let hwnd = if !gpu_hwnd.0.is_null() {
            if let Some(gpu) = GpuCompositor::try_create(gpu_hwnd, cap_w, cap_h) {
                HAS_GPU_COMPOSITOR.store(true, Ordering::Release);
                let _ = GPU_COMPOSITOR.set(Mutex::new(Some(gpu)));
                gpu_hwnd
            } else {
                let _ = DestroyWindow(gpu_hwnd);
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                    PCWSTR(class_name.as_ptr()),
                    w!("SuperiorIsland"),
                    WS_POPUP,
                    init_x,
                    init_y,
                    init_w,
                    init_h,
                    None,
                    None,
                    instance,
                    None,
                )
                .unwrap_or_default()
            }
        } else {
            HWND::default()
        };

        if hwnd.0.is_null() {
            return;
        }
        {
            let (cw, ch) = active_collapsed_dims();
            let mut rig = SPRING_RIG
                .get_or_init(|| Mutex::new(SpringRig::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            rig.width.snap(cw as f32);
            rig.height.snap(ch as f32);
            ANIM_CURRENT_W.store(cw, Ordering::SeqCst);
            ANIM_CURRENT_H.store(ch, Ordering::SeqCst);
        }

        let notify_hwnd = hwnd.0 as isize;
        let _ = BACKDROP.set(Mutex::new(BackdropManager::create(instance.into())));
        let (media_client, _media_worker) =
            MediaClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = MEDIA.set(media_client);
        let (spectrum_client, _spectrum_worker) =
            SpectrumClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = SPECTRUM.set(spectrum_client);
        let (weather_client, _weather_worker) =
            WeatherClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        weather_client.configure(settings.weather_enabled, &settings.weather_city);
        let _ = WEATHER.set(weather_client);
        let (lookup_client, _lookup_worker) =
            LookupClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = LOOKUP.set(lookup_client);
        let (bt_client, _bt_worker) =
            BluetoothClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        bt_client.set_enabled(settings.bluetooth_enabled);
        let _ = BLUETOOTH.set(bt_client);
        let (audio_client, _audio_worker) =
            AudioClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = AUDIO.set(audio_client);
        let (controls_client, _controls_worker) =
            ControlsClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        controls_client.sync_focus_state(settings.focus_mode, 0);
        let _ = CONTROLS.set(controls_client);
        if settings.focus_mode {
            with_focus_queue(|q| {
                let _ = q.set_active(true);
            });
        }
        let (brightness_client, _brightness_worker) =
            BrightnessClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = BRIGHTNESS.set(brightness_client);
        let (clipboard_client, _clipboard_worker) = ClipboardClient::start_with_notify(
            settings.clipboard_enabled,
            settings.clipboard_images_enabled,
            notify_hwnd,
            WM_PROVIDER_UPDATED,
        );
        let _ = CLIPBOARD.set(clipboard_client);
        let (system_client, _system_worker) =
            SystemClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = SYSTEM.set(system_client);
        let (privacy_client, _privacy_worker) =
            PrivacyClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = PRIVACY.set(privacy_client);
        let (notif_client, _notif_worker) = NotificationClient::start_with_notify(
            settings.notifications_enabled,
            notify_hwnd,
            WM_PROVIDER_UPDATED,
        );
        let _ = NOTIFICATIONS.set(notif_client);
        let (icon_cache, _icon_worker) =
            IconCache::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = ICON_CACHE.set(icon_cache);

        refresh_cached_snapshots();
        update_click_through_style(hwnd);
        present_overlay(hwnd);
        update_countdown_timer(hwnd);

        DragAcceptFiles(hwnd, BOOL(1));
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_DROPFILES, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, 0x0049, MSGFLT_ALLOW, None);
        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let taskbar_created_name = wstr("TaskbarCreated");
        let taskbar_created = RegisterWindowMessageW(PCWSTR(taskbar_created_name.as_ptr()));
        if taskbar_created == 0 {
            eprintln!("Could not register for notification-area recovery.");
        }
        TASKBAR_CREATED_MESSAGE.store(taskbar_created, Ordering::SeqCst);
        add_tray_icon(hwnd);
        if let Err(error) = AddClipboardFormatListener(hwnd) {
            eprintln!("Could not register clipboard notifications: {error}");
        }

        let session_notifications =
            match WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
                Ok(()) => true,
                Err(error) => {
                    eprintln!("Could not register lock-screen notifications: {error}");
                    false
                }
            };

        FOREGROUND_HOOK_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        let foreground_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        let location_hook = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(foreground_event_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        if foreground_hook.0.is_null() || location_hook.0.is_null() {
            eprintln!(
                "Could not install all foreground/resize hooks; fullscreen suppression may miss some transitions."
            );
        }

        let _ = RegisterHotKey(hwnd, HOTKEY_ID, MOD_CONTROL | MOD_ALT, VK_D.0 as u32);
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_LOOKUP_ID,
            MOD_CONTROL | MOD_ALT,
            VK_SPACE.0 as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_GAME_HUD_ID,
            MOD_CONTROL | MOD_ALT,
            VK_G.0 as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_MIC_MUTE_ID,
            MOD_CONTROL | MOD_ALT,
            VK_M.0 as u32,
        );
        present_overlay(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        present_overlay(hwnd);
        update_fullscreen_state(hwnd);

        let init_hz = target_monitor_info(hwnd, MonitorFollowMode::ForegroundWindow)
            .map(|(_, _, hz)| hz)
            .unwrap_or(60);
        CACHED_MONITOR_HZ.store(init_hz, Ordering::SeqCst);

        let waitable_handle = GPU_COMPOSITOR.get().and_then(|m| {
            m.lock()
                .ok()
                .and_then(|g| g.as_ref().map(|c| c.waitable_handle()))
        });
        let mut quit = false;
        let mut msg = MSG::default();
        let mut last_frame_step = Instant::now();
        let mut was_anim_active = false;
        while !quit {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    quit = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if quit {
                break;
            }
            let settings_now = settings_snapshot().unwrap_or_default();
            let anim_now = ANIM_ACTIVE.load(Ordering::SeqCst);
            let vsync_now = should_drive_vsync_frames(&settings_now);
            let dirty_now = NEEDS_PRESENT.load(Ordering::Acquire);
            let visible_now = IsWindowVisible(hwnd).as_bool();
            if visible_now && (anim_now || vsync_now || dirty_now) {
                let min_interval = if anim_now || vsync_now {
                    set_high_res_timer(true);
                    let hz = CACHED_MONITOR_HZ.load(Ordering::SeqCst);
                    let expanded_now = EXPANDED.load(Ordering::SeqCst);
                    let eff_fps = if anim_now || expanded_now {
                        settings_now.target_fps
                    } else {
                        settings_now.target_fps.min(60)
                    };
                    Duration::from_millis(adaptive_frame_interval_ms(hz, eff_fps) as u64)
                } else {
                    Duration::ZERO
                };

                // At most one D3D11/DXGI Present per frame interval; input never blocks on VSync.
                if dirty_now
                    || (anim_now && !was_anim_active)
                    || last_frame_step.elapsed() >= min_interval
                {
                    NEEDS_PRESENT.store(false, Ordering::Release);
                    if let Some(wh) = waitable_handle {
                        let _ = WaitForSingleObjectEx(wh, 16, false);
                    }
                    step_expand_animation(hwnd);
                    last_frame_step = Instant::now();
                }
                was_anim_active = ANIM_ACTIVE.load(Ordering::SeqCst);

                let remain_ms = if NEEDS_PRESENT.load(Ordering::Acquire) {
                    0
                } else if ANIM_ACTIVE.load(Ordering::SeqCst)
                    || should_drive_vsync_frames(&settings_now)
                {
                    min_interval
                        .saturating_sub(last_frame_step.elapsed())
                        .as_millis()
                        .clamp(1, 16) as u32
                } else {
                    INFINITE
                };
                if remain_ms > 0 {
                    let _ = MsgWaitForMultipleObjectsEx(
                        None,
                        remain_ms,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                }
            } else {
                was_anim_active = false;
                set_high_res_timer(false);
                let _ =
                    MsgWaitForMultipleObjectsEx(None, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        set_high_res_timer(false);

        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_LOOKUP_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_GAME_HUD_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_MIC_MUTE_ID);
        update_active_provider_timer(hwnd, false);
        sync_spectrum_gate(hwnd, false);
        if let Some(holder) = BACKDROP.get()
            && let Ok(mut guard) = holder.lock()
        {
            *guard = None;
        }
        if !foreground_hook.0.is_null() {
            let _ = UnhookWinEvent(foreground_hook);
        }
        if !location_hook.0.is_null() {
            let _ = UnhookWinEvent(location_hook);
        }
        if session_notifications {
            let _ = WTSUnRegisterSessionNotification(hwnd);
        }
        let _ = RemoveClipboardFormatListener(hwnd);
        FOREGROUND_HOOK_HWND.store(0, Ordering::SeqCst);
        if let Some(media) = MEDIA.get() {
            media.shutdown();
        }
        if let Some(spectrum) = SPECTRUM.get() {
            spectrum.shutdown();
        }
        if let Some(weather) = WEATHER.get() {
            weather.shutdown();
        }
        if let Some(lookup) = LOOKUP.get() {
            lookup.shutdown();
        }
        if let Some(bt) = BLUETOOTH.get() {
            bt.shutdown();
        }
        if let Some(audio) = AUDIO.get() {
            audio.shutdown();
        }
        if let Some(controls) = CONTROLS.get() {
            controls.shutdown();
        }
        if let Some(brightness) = BRIGHTNESS.get() {
            brightness.shutdown();
        }
        if let Some(clipboard) = CLIPBOARD.get() {
            clipboard.shutdown();
        }
        if let Some(system) = SYSTEM.get() {
            system.shutdown();
        }
        if let Some(privacy) = PRIVACY.get() {
            privacy.shutdown();
        }
        if let Some(notifs) = NOTIFICATIONS.get() {
            notifs.shutdown();
        }
        if let Some(holder) = GPU_COMPOSITOR.get()
            && let Ok(mut guard) = holder.lock()
        {
            *guard = None;
        }
        if ole_ok {
            OleUninitialize();
        }
        drop(instance_mutex);
    }

    let _ = feature_modules;
}

#[cfg(test)]
mod tests {
    use super::{
        ACTIVE_TAB, COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH,
        GAME_HUD_WIDTH, SHADOW_PAD, SpringRig, TAB_MEDIA, TAB_PLAN, TAB_SETTINGS, TAB_SHELF,
        TAB_SYSTEM, TAB_TOOLS, colorref, compute_idle_width_dip, compute_overlay_origin,
        compute_overlay_origin_for_edge, countdown_tick_interval_ms, cycle_tab,
        effective_pill_mode, format_network_rate, format_stopwatch, is_shell_desktop_class,
        paint_layered_overlay, rect_covers_monitor, render_to_bmp, resolve_accent_color,
        rgb_from_colorref, scale_for_dpi, settings_palette_index_at,
        should_suppress_for_fullscreen, tab_at, window_height, window_width,
    };
    use crate::media::{MediaArt, MediaSnapshot};
    use crate::settings::{AccentMode, AnimationStyle, CollapsedPillMode, EdgePosition, Settings};
    use crate::theme::Theme;
    use crate::weather::{WeatherSnapshot, WeatherStatus};
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use windows::Win32::Foundation::RECT;

    #[test]
    fn dip_scaling_tracks_target_monitor_dpi() {
        assert_eq!(scale_for_dpi(420, 96), 420);
        assert_eq!(scale_for_dpi(420, 144), 630);
    }

    #[test]
    fn fullscreen_detection_requires_covering_the_monitor() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert!(rect_covers_monitor(monitor, monitor));
        assert!(rect_covers_monitor(
            RECT {
                left: -10,
                top: -10,
                right: 1930,
                bottom: 1090,
            },
            monitor
        ));
        assert!(!rect_covers_monitor(
            RECT {
                left: 0,
                top: 0,
                right: 1919,
                bottom: 1080,
            },
            monitor
        ));
    }

    #[test]
    fn desktop_shell_is_never_suppressed_as_a_fullscreen_app() {
        assert!(is_shell_desktop_class("Progman"));
        assert!(is_shell_desktop_class("progman"));
        assert!(is_shell_desktop_class("WorkerW"));
        assert!(!is_shell_desktop_class("Chrome_WidgetWin_1"));
        assert!(!should_suppress_for_fullscreen(true, true, true));
        assert!(should_suppress_for_fullscreen(true, false, true));
        assert!(!should_suppress_for_fullscreen(false, false, true));
    }

    #[test]
    fn collapsed_pill_and_tabbed_panel_match_the_layout() {
        assert_eq!(window_height(false), COLLAPSED_HEIGHT);
        assert_eq!(window_height(true), EXPANDED_HEIGHT);
        assert_eq!(
            compute_idle_width_dip(&Settings::default(), &WeatherSnapshot::default(), false),
            COLLAPSED_WIDTH
        );
        let dnd_extra = if crate::dnd::query_dnd_status().active {
            18
        } else {
            0
        };
        assert_eq!(window_width(false), COLLAPSED_WIDTH + dnd_extra);
        assert_eq!(window_width(true), EXPANDED_WIDTH);
    }

    #[test]
    fn idle_width_expands_cleanly_for_weather_dnd_and_pill_modes() {
        let mut settings = Settings::default();
        let mut weather = WeatherSnapshot::default();
        assert_eq!(
            effective_pill_mode(&settings),
            CollapsedPillMode::ClockMedia
        );
        assert_eq!(settings.effective_top_gap_dip(), 14);
        assert_eq!(
            compute_idle_width_dip(&settings, &weather, false),
            COLLAPSED_WIDTH
        );

        settings.weather_enabled = true;
        weather.status = WeatherStatus::Ready;
        assert_eq!(
            compute_idle_width_dip(&settings, &weather, false),
            COLLAPSED_WIDTH + 48
        );
        assert_eq!(
            compute_idle_width_dip(&settings, &weather, true),
            COLLAPSED_WIDTH + 66
        );

        settings.pill_mode = CollapsedPillMode::NetSpeed;
        assert_eq!(compute_idle_width_dip(&settings, &weather, false), 228);
        settings.pill_mode = CollapsedPillMode::Weather;
        assert_eq!(compute_idle_width_dip(&settings, &weather, false), 224);
        settings.pill_mode = CollapsedPillMode::Battery;
        assert_eq!(compute_idle_width_dip(&settings, &weather, false), 208);

        settings.game_overlay_enabled = true;
        assert_eq!(effective_pill_mode(&settings), CollapsedPillMode::Telemetry);
        assert_eq!(
            compute_idle_width_dip(&settings, &weather, false),
            GAME_HUD_WIDTH
        );
    }

    #[test]
    fn per_monitor_origin_clamps_within_work_area() {
        let work = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };
        assert_eq!(compute_overlay_origin(work, 496, 14, 0), (2632, 14));
        assert_eq!(compute_overlay_origin(work, 496, 14, -5000), (1920, 14));
        assert_eq!(compute_overlay_origin(work, 496, 18, 5000), (3344, 18));
    }

    #[test]
    fn style_palette_hit_targets_match_the_scrollable_theme_grid() {
        assert_eq!(settings_palette_index_at(20, 126, 0), Some(0));
        assert_eq!(settings_palette_index_at(457, 159, 0), Some(2));
        assert_eq!(settings_palette_index_at(20, 239, 0), Some(6));
        assert_eq!(settings_palette_index_at(20, 239, 120), Some(15));
        assert_eq!(settings_palette_index_at(166, 130, 0), None);
        assert_eq!(settings_palette_index_at(100, 162, 0), None);
        assert_eq!(settings_palette_index_at(0, 126, 0), None);
    }

    #[test]
    fn button_rect_hit_testing_matches_bounds() {
        let button = super::ButtonRect::new(20, 86, 210, 30);
        assert!(button.contains(20, 86));
        assert!(button.contains(229, 115));
        assert!(!button.contains(230, 115));
        assert!(!button.contains(20, 116));
    }

    #[test]
    fn hidden_timers_sleep_until_the_next_deadline() {
        assert_eq!(
            countdown_tick_interval_ms(None, false, None, Some(3600), false, false),
            Some(3_600_000)
        );
        assert_eq!(
            countdown_tick_interval_ms(None, false, None, Some(3600), false, true),
            Some(1000)
        );
        assert_eq!(
            countdown_tick_interval_ms(Some(15), false, None, None, false, false),
            Some(15_000)
        );
        assert_eq!(
            countdown_tick_interval_ms(None, true, None, None, true, false),
            Some(1000)
        );
        assert_eq!(
            countdown_tick_interval_ms(None, false, None, None, false, false),
            None
        );
    }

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
    fn keyboard_tab_cycling_wraps_across_all_nine_tabs() {
        ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        assert_eq!(cycle_tab(-1), TAB_SETTINGS);
        assert_eq!(cycle_tab(1), TAB_MEDIA);
    }

    #[test]
    fn multi_edge_docking_positions_clamp_across_all_four_monitor_edges() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
        };
        assert_eq!(
            compute_overlay_origin_for_edge(work, 204, 42, EdgePosition::Top, 14, 0),
            (858, 14)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 204, 42, EdgePosition::Bottom, 14, 0),
            (858, 984)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 204, 42, EdgePosition::Left, 14, 0),
            (14, 499)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 204, 42, EdgePosition::Right, 14, 0),
            (1702, 499)
        );
    }

    #[test]
    fn accent_resolver_picks_media_art_with_theme_contrast_fallback() {
        let mut settings = Settings {
            accent_mode: AccentMode::AutoMedia,
            ..Default::default()
        };
        let mut media = MediaSnapshot::no_session();
        media.art = Some(Arc::new(MediaArt {
            width: 1,
            height: 1,
            bgra: vec![240, 180, 40, 255],
            accent_rgb: 0x101014,
        }));
        let resolved = resolve_accent_color(&settings, &media);
        assert_ne!(resolved, 0x101014);

        settings.accent_mode = AccentMode::Theme;
        settings.theme = Theme::named("frosted").unwrap();
        let light_theme_accent = resolve_accent_color(&settings, &media);
        assert_ne!(light_theme_accent, 0xFFFFFF);
    }

    #[test]
    fn stopwatch_time_formats_as_hours_minutes_and_seconds() {
        assert_eq!(format_stopwatch(3661), "01:01:01");
    }

    #[test]
    fn custom_accent_color_survives_windows_colorref_conversion() {
        assert_eq!(rgb_from_colorref(colorref(0x12_34_56)), 0x12_34_56);
    }

    #[test]
    fn network_rates_use_readable_binary_units() {
        assert_eq!(format_network_rate(512), "512 B/s");
        assert_eq!(format_network_rate(1536), "2 KB/s");
        assert_eq!(format_network_rate(1_572_864), "1.5 MB/s");
    }

    #[test]
    fn expanded_panel_renders_cleanly_at_high_dpi() {
        let out = std::env::temp_dir().join("superior_island_expanded_144.bmp");
        let _ = std::fs::remove_file(&out);
        let settings = Settings::default();
        let w = EXPANDED_WIDTH + SHADOW_PAD * 2;
        let h = EXPANDED_HEIGHT + SHADOW_PAD * 2;
        ACTIVE_TAB.store(TAB_PLAN, Ordering::SeqCst);
        let backend = render_to_bmp(&out, w, h, 144, |surface| {
            paint_layered_overlay(
                surface,
                EXPANDED_WIDTH,
                EXPANDED_HEIGHT,
                SHADOW_PAD,
                true,
                &settings,
            );
        })
        .unwrap();
        ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
        let out_tools = std::env::temp_dir().join("superior_island_tools_96.bmp");
        let _ = render_to_bmp(&out_tools, w, h, 96, |surface| {
            paint_layered_overlay(
                surface,
                EXPANDED_WIDTH,
                EXPANDED_HEIGHT,
                SHADOW_PAD,
                true,
                &settings,
            );
        });
        let _ = std::fs::remove_file(&out_tools);
        ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        assert!(!backend.is_empty());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[0..2], b"BM");
        let px_w = scale_for_dpi(w, 144) as usize;
        let px_h = scale_for_dpi(h, 144) as usize;
        assert_eq!(bytes.len(), 54 + px_w * px_h * 4);
        let _ = std::fs::remove_file(&out);
    }
}
