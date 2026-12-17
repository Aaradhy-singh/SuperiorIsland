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
mod landrop;
mod launcher;
mod lookup;
mod lyrics;
mod media;
mod modules;
mod net;
mod notes;
mod notifications;
mod privacy;
mod qr;
mod render;
mod settings;
mod shelf;
mod spectrum;
mod startup;
mod system;
mod tasks;
mod theme;
mod timer;
mod tools;
mod weather;

use agents::{AgentsSnapshot, sample_local_agents};
use audio::{AudioAction, AudioAvailability, AudioClient, AudioSnapshot};
use backdrop::{BackdropManager, BackdropSyncSpec};
use bluetooth::BluetoothClient;
use brightness::{BrightnessAction, BrightnessClient};
use capture::{
    CaptureMode, CaptureOutcome, ColorPickResult, start_capture_session, take_latest_outcome,
};
use clipboard::ClipboardClient;
use controls::{ControlsAction, ControlsClient, ControlsSnapshot, FocusQueue};
use gpu::{GpuCompositor, ShaderBmpSpec, ShaderFrameParams, render_shader_bmp};
use landrop::{LanDropServer, LanDropSnapshot};
use launcher::{LaunchTarget, build_launch_index, execute_target, search_targets};
use lookup::{LookupClient, LookupStatus};
use lyrics::{LyricsClient, LyricsStatus};
use media::{
    Availability, MediaClient, MediaSnapshot, PlaybackState, RepeatMode, TransportAction,
    current_windows_ticks, ensure_contrast_against_bg, format_duration_ms,
    interpolated_position_ms, timeline_fraction,
};
use modules::{ProviderHealthState, with_watchdog};
use notifications::{NotificationAccess, NotificationClient};
use privacy::{PrivacyClient, read_lock_keys};
use render::{
    ChromeSpec, DrawSurface, GradientRoundedSpec, LineSpec, RadialGlowSpec, RectStrokeSpec,
    Renderer, RoundedBounds, SpringValue, ThumbnailSpec, VectorIcon, adaptive_frame_interval_ms,
    colorref, render_to_bmp, rgb_from_colorref, scale_for_dpi,
};
use settings::{
    AccentMode, AnimationStyle, BackdropMaterial, CollapsedPillMode, EdgePosition,
    MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings, SpectrumStyle, TOP_GAP_PRESETS,
    next_scale_percent, next_top_gap_dip,
};
use shelf::{FileShelf, MAX_SHELF_ITEMS, ShelfItem, start_file_drag};
use spectrum::{SPECTRUM_BANDS, SpectrumClient};
use std::collections::VecDeque;
use std::ffi::OsString;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use system::{BatteryStatus, SystemClient};
use tasks::TaskReminderQueue;
use timer::{CountdownTimer, FocusPhase, PomodoroTimer, Stopwatch, WaterReminder};
use tools::{
    CalcState, ConverterCategory, convert_text_query, converter_rows, evaluate_expression,
    format_calc_result,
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
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, INFINITE};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::Dialogs::{CC_RGBINIT, CHOOSECOLORW, ChooseColorW};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP,
    NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS_NAME: &str = "SuperiorIslandOverlay";
const HOTKEY_ID: i32 = 1;
const HOTKEY_LOOKUP_ID: i32 = 2;
const HOTKEY_GAME_HUD_ID: i32 = 3;
const HOTKEY_MIC_MUTE_ID: i32 = 4;
const SHADOW_PAD: i32 = 12;
const COLLAPSED_WIDTH: i32 = 204;
const EXPANDED_WIDTH: i32 = 496;
const COLLAPSED_HEIGHT: i32 = 42;
const EXPANDED_HEIGHT: i32 = 304;
const SLIM_COLLAPSED_WIDTH: i32 = 144;
const SLIM_COLLAPSED_HEIGHT: i32 = 30;
const GAME_HUD_WIDTH: i32 = 272;
const GAME_HUD_HEIGHT: i32 = 42;
const TAB_MEDIA: u32 = 0;
const TAB_VOLUME: u32 = 1;
const TAB_CLIPBOARD: u32 = 2;
const TAB_TIMER: u32 = 3;
const TAB_SYSTEM: u32 = 4;
const TAB_PLAN: u32 = 5;
const TAB_SHELF: u32 = 6;
const TAB_TOOLS: u32 = 7;
const TAB_SETTINGS: u32 = 8;
const TAB_COUNT: i32 = 9;
const PROVIDER_TIMER_ID: usize = 2;
const COUNTDOWN_TIMER_ID: usize = 3;
const TASK_REMINDER_TIMER_ID: usize = 4;
const ANIMATION_TIMER_ID: usize = 5;
const AUDIO_ALERT_TIMER_ID: usize = 6;
const BT_ALERT_TIMER_ID: usize = 7;
const SPECTRUM_TIMER_ID: usize = 8;
const HOVER_OPEN_TIMER_ID: usize = 9;
const HOVER_CLOSE_TIMER_ID: usize = 10;
const TRIM_RAM_TIMER_ID: usize = 11;
const FOCUS_RECAP_TIMER_ID: usize = 12;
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
const WM_LANDROP_UPDATED: u32 = WM_APP + 8;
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
const TIMER_MODE_COUNTDOWN: u32 = 0;
const TIMER_MODE_STOPWATCH: u32 = 1;
const TIMER_MODE_POMODORO: u32 = 2;
const TOOL_CALC: u32 = 0;
const TOOL_CONV: u32 = 1;
const TOOL_COLOR: u32 = 2;
const TOOL_SHOT_OCR: u32 = 3;
const TOOL_QR: u32 = 4;
const STYLE_PAGE_COLORS: u32 = 0;
const STYLE_PAGE_OPTIONS: u32 = 1;
const STYLE_PAGE_PREFS: u32 = 2;
const STYLE_PAGE_SHELL: u32 = 3;

const WEATHER_PRESET_CITIES: &[&str] = &[
    "Seattle", "New York", "London", "Tokyo", "Berlin", "Paris", "Delhi", "Sydney",
];

#[derive(Clone, Copy)]
struct ButtonRect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl ButtonRect {
    const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

const HEADER_THEME_BUTTON: ButtonRect = ButtonRect::new(20, 12, 30, 28);
const HEADER_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(56, 12, 30, 28);
const HEADER_GAP_BUTTON: ButtonRect = ButtonRect::new(318, 12, 28, 28);
const HEADER_SIZE_BUTTON: ButtonRect = ButtonRect::new(352, 12, 28, 28);
const PIN_BUTTON: ButtonRect = ButtonRect::new(386, 12, 28, 28);
const HIDE_BUTTON: ButtonRect = ButtonRect::new(420, 12, 28, 28);
const QUIT_BUTTON: ButtonRect = ButtonRect::new(454, 12, 28, 28);
const ONBOARDING_GOT_IT_BUTTON: ButtonRect = ButtonRect::new(408, 266, 68, 24);
const MEDIA_LYR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 26);
const MEDIA_SHUFFLE_BUTTON: ButtonRect = ButtonRect::new(356, 92, 36, 26);
const MEDIA_REPEAT_BUTTON: ButtonRect = ButtonRect::new(398, 92, 36, 26);
const MEDIA_LYR_CLR_BUTTON: ButtonRect = ButtonRect::new(294, 92, 38, 26);
const MEDIA_LYR_OFFSET_DEC: ButtonRect = ButtonRect::new(338, 92, 45, 26);
const MEDIA_LYR_OFFSET_INC: ButtonRect = ButtonRect::new(389, 92, 45, 26);
const MEDIA_ENABLE_LYRICS_BUTTON: ButtonRect = ButtonRect::new(158, 166, 180, 30);
const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 120, 26);
const CLIP_IMAGES_BUTTON: ButtonRect = ButtonRect::new(146, 92, 108, 26);
const CLIP_SEARCH_BUTTON: ButtonRect = ButtonRect::new(260, 92, 174, 26);
const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 26);
const SHELF_PASTE_BUTTON: ButtonRect = ButtonRect::new(20, 92, 92, 26);
const SHELF_NOTES_BUTTON: ButtonRect = ButtonRect::new(118, 92, 92, 26);
const SHELF_PIN_APP_BUTTON: ButtonRect = ButtonRect::new(216, 92, 104, 26);
const SHELF_LANDROP_BUTTON: ButtonRect = ButtonRect::new(326, 92, 108, 26);
const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(440, 92, 36, 26);
const WATER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(20, 250, 414, 28);
const WATER_RESET_BUTTON: ButtonRect = ButtonRect::new(440, 250, 36, 28);
const CAL_PREV_BUTTON: ButtonRect = ButtonRect::new(20, 92, 28, 22);
const CAL_NEXT_BUTTON: ButtonRect = ButtonRect::new(198, 92, 28, 22);
const PLAN_WEATHER_UNIT_BUTTON: ButtonRect = ButtonRect::new(438, 94, 34, 20);
const PLAN_WEATHER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(248, 132, 220, 24);
const PLAN_WEATHER_CITY_BUTTON: ButtonRect = ButtonRect::new(248, 136, 178, 22);
const PLAN_WEATHER_REFRESH_BUTTON: ButtonRect = ButtonRect::new(432, 136, 36, 22);
const PLAN_ADD_TASK_BUTTON: ButtonRect = ButtonRect::new(244, 256, 172, 24);
const PLAN_NOTES_BUTTON: ButtonRect = ButtonRect::new(422, 256, 54, 24);
const LOOKUP_CLOSE_BUTTON: ButtonRect = ButtonRect::new(416, 12, 60, 28);
const LOOKUP_SEARCH_BUTTON: ButtonRect = ButtonRect::new(392, 52, 84, 30);
const LOOKUP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(400, 92, 76, 22);

const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(20, 92, 108, 26);
const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(136, 92, 108, 26);
const STYLE_PREFS_BUTTON: ButtonRect = ButtonRect::new(252, 92, 108, 26);
const STYLE_SHELL_BUTTON: ButtonRect = ButtonRect::new(368, 92, 108, 26);
const STYLE_ACCENT_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 248, 108, 28);
const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(136, 248, 108, 28);
const STYLE_BACKDROP_BUTTON: ButtonRect = ButtonRect::new(252, 248, 108, 28);
const STYLE_ANIM_BUTTON: ButtonRect = ButtonRect::new(368, 248, 108, 28);

const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(20, 134, 222, 28);
const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(254, 134, 222, 28);
const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(20, 170, 222, 28);
const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(254, 170, 222, 28);
const STYLE_SPECTRUM_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
const STYLE_GAME_HUD_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
const STYLE_LYRICS_BUTTON: ButtonRect = ButtonRect::new(20, 242, 222, 28);
const STYLE_WEATHER_BUTTON: ButtonRect = ButtonRect::new(254, 242, 222, 28);

const PREFS_MOTION_BUTTON: ButtonRect = ButtonRect::new(20, 134, 222, 28);
const PREFS_CLICK_THROUGH_BUTTON: ButtonRect = ButtonRect::new(254, 134, 222, 28);
const PREFS_FOLLOW_BUTTON: ButtonRect = ButtonRect::new(20, 170, 222, 28);
const PREFS_LANG_BUTTON: ButtonRect = ButtonRect::new(254, 170, 222, 28);
const PREFS_NOTIF_BUTTON: ButtonRect = ButtonRect::new(20, 206, 222, 28);
const PREFS_SHELF_PERSIST_BUTTON: ButtonRect = ButtonRect::new(254, 206, 222, 28);
const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(20, 242, 107, 28);
const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(135, 242, 107, 28);
const PREFS_WEEKDAY_BUTTON: ButtonRect = ButtonRect::new(254, 242, 107, 28);
const PREFS_CLOCK_24H_BUTTON: ButtonRect = ButtonRect::new(369, 242, 107, 28);

const SHELL_TOP_GAP_BUTTON: ButtonRect = ButtonRect::new(340, 130, 136, 26);
const SHELL_EDGE_BUTTON: ButtonRect = ButtonRect::new(20, 166, 146, 28);
const SHELL_HOVER_BUTTON: ButtonRect = ButtonRect::new(175, 166, 146, 28);
const SHELL_SLIM_MAX_BUTTON: ButtonRect = ButtonRect::new(330, 166, 146, 28);
const SHELL_PILL_MODE_BUTTON: ButtonRect = ButtonRect::new(20, 202, 146, 28);
const SHELL_AGENTS_BUTTON: ButtonRect = ButtonRect::new(175, 202, 146, 28);
const SHELL_FOCUS_BUTTON: ButtonRect = ButtonRect::new(330, 202, 146, 28);
const SHELL_HIDE_NOW_BUTTON: ButtonRect = ButtonRect::new(20, 240, 146, 28);
const SHELL_REMOVE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(175, 240, 146, 28);
const SHELL_QUIT_NOW_BUTTON: ButtonRect = ButtonRect::new(330, 240, 146, 28);

static EXPANDED: AtomicBool = AtomicBool::new(false);
static ACTIVE_TAB: AtomicU32 = AtomicU32::new(TAB_MEDIA);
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
static LYRICS: OnceLock<LyricsClient> = OnceLock::new();
static WEATHER: OnceLock<WeatherClient> = OnceLock::new();
static LOOKUP: OnceLock<LookupClient> = OnceLock::new();
static BLUETOOTH: OnceLock<BluetoothClient> = OnceLock::new();
static BACKDROP: OnceLock<Mutex<Option<BackdropManager>>> = OnceLock::new();
static AUDIO: OnceLock<AudioClient> = OnceLock::new();
static CONTROLS: OnceLock<ControlsClient> = OnceLock::new();
static FOCUS_QUEUE: OnceLock<Mutex<FocusQueue>> = OnceLock::new();
static LAN_DROP: OnceLock<Mutex<Option<LanDropServer>>> = OnceLock::new();
static LAUNCH_INDEX: OnceLock<Vec<LaunchTarget>> = OnceLock::new();
static BRIGHTNESS: OnceLock<BrightnessClient> = OnceLock::new();
static CLIPBOARD: OnceLock<ClipboardClient> = OnceLock::new();
static FILE_SHELF: OnceLock<Mutex<FileShelf>> = OnceLock::new();
static SYSTEM: OnceLock<SystemClient> = OnceLock::new();
static PRIVACY: OnceLock<PrivacyClient> = OnceLock::new();
static NOTIFICATIONS: OnceLock<NotificationClient> = OnceLock::new();
static COUNTDOWN: OnceLock<Mutex<CountdownTimer>> = OnceLock::new();
static POMODORO: OnceLock<Mutex<PomodoroTimer>> = OnceLock::new();
static STOPWATCH: OnceLock<Mutex<Stopwatch>> = OnceLock::new();
static WATER_REMINDER: OnceLock<Mutex<WaterReminder>> = OnceLock::new();
static TASK_REMINDERS: OnceLock<Mutex<TaskReminderQueue>> = OnceLock::new();
static TIMER_MODE: AtomicU32 = AtomicU32::new(TIMER_MODE_COUNTDOWN);
static STYLE_PAGE: AtomicU32 = AtomicU32::new(STYLE_PAGE_COLORS);
static CLIPBOARD_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
static SETTINGS_SAVE_ERROR: AtomicBool = AtomicBool::new(false);
static STARTUP_SETTING_ERROR: AtomicBool = AtomicBool::new(false);
static SHELF_OPEN_ERROR: AtomicBool = AtomicBool::new(false);
static TRAY_ICON_ADDED: AtomicBool = AtomicBool::new(false);
static TASKBAR_CREATED_MESSAGE: AtomicU32 = AtomicU32::new(0);

static ANIM_ACTIVE: AtomicBool = AtomicBool::new(false);
static HIGH_RES_TIMER_ON: AtomicBool = AtomicBool::new(false);
static ANIM_CURRENT_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
static ANIM_CURRENT_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
static PINNED_EXPANDED: AtomicBool = AtomicBool::new(false);
static HOVER_OPEN_ARMED: AtomicBool = AtomicBool::new(false);
static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static HOVER_POS: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();
static SPRING_RIG: OnceLock<Mutex<SpringRig>> = OnceLock::new();
static LAYERED_BUFFER: OnceLock<Mutex<LayeredSurfaceCache>> = OnceLock::new();
static GPU_COMPOSITOR: OnceLock<Mutex<Option<GpuCompositor>>> = OnceLock::new();
static CACHED_SNAPS: OnceLock<Mutex<Arc<ExpandedSnapshots>>> = OnceLock::new();
static LAST_HWND_RECT: OnceLock<Mutex<(i32, i32, i32, i32)>> = OnceLock::new();
static START_INSTANT: OnceLock<Instant> = OnceLock::new();

struct SpringRig {
    width: SpringValue,
    height: SpringValue,
    expand_mix: SpringValue,
    hover_glow: SpringValue,
    tab_pill_slot: SpringValue,
    tab_slide_px: SpringValue,
    last_tick: Instant,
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
        active |= self.expand_mix.step(dt_sec, stiff * 1.15, damp * 1.05);
        active |= self.hover_glow.step(dt_sec, 480.0, 34.0);
        active |= self.tab_pill_slot.step(dt_sec, 460.0, 34.0);
        active |= self.tab_slide_px.step(dt_sec, 520.0, 38.0);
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
static AUDIO_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
static AUDIO_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static BT_ALERT_ACTIVE: AtomicBool = AtomicBool::new(false);
static BT_ALERT_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static LAST_BT_ALERT_KEY: OnceLock<Mutex<Option<bluetooth::BluetoothAlert>>> = OnceLock::new();
static MEDIA_LYRICS_VIEW: AtomicBool = AtomicBool::new(false);
static IS_SCRUBBING: AtomicBool = AtomicBool::new(false);
static LOOKUP_UI_OPEN: AtomicBool = AtomicBool::new(false);
static LOOKUP_INPUT: OnceLock<Mutex<String>> = OnceLock::new();
static CALENDAR_OFFSET_MONTHS: AtomicI32 = AtomicI32::new(0);
static TASKS_TEXT_CACHE: OnceLock<Mutex<String>> = OnceLock::new();
static CLIP_SEARCH_ACTIVE: AtomicBool = AtomicBool::new(false);
static CLIP_SEARCH_QUERY: OnceLock<Mutex<String>> = OnceLock::new();
static PLAN_ADD_ACTIVE: AtomicBool = AtomicBool::new(false);
static PLAN_ADD_INPUT: OnceLock<Mutex<String>> = OnceLock::new();
static TOOL_PAGE: AtomicU32 = AtomicU32::new(TOOL_CALC);
static CALC_TYPING: AtomicBool = AtomicBool::new(false);
static CALC_STATE: OnceLock<Mutex<CalcState>> = OnceLock::new();
static CONV_CATEGORY: AtomicU32 = AtomicU32::new(0);
static CONV_VALUE_IDX: AtomicI32 = AtomicI32::new(2);
static LAST_COLOR_PICK: OnceLock<Mutex<Option<ColorPickResult>>> = OnceLock::new();
static LAST_OCR_TEXT: OnceLock<Mutex<String>> = OnceLock::new();
static LAST_SHOT_MSG: OnceLock<Mutex<String>> = OnceLock::new();
static QR_USE_CUSTOM: AtomicBool = AtomicBool::new(false);
static SPARK_CPU: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
static SPARK_GPU: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
static SPARK_NET: OnceLock<Mutex<VecDeque<u8>>> = OnceLock::new();
static AGENTS_SNAP: OnceLock<Mutex<AgentsSnapshot>> = OnceLock::new();
static OPENED_BY_HOVER: AtomicBool = AtomicBool::new(false);
static MAXIMIZED_SLIM: AtomicBool = AtomicBool::new(false);
static SHELF_DRAG_CANDIDATE: OnceLock<Mutex<Option<(usize, i32, i32)>>> = OnceLock::new();
static FOCUS_RECAP_ACTIVE: AtomicBool = AtomicBool::new(false);
static FOCUS_RECAP_TEXT: OnceLock<Mutex<String>> = OnceLock::new();

fn wstr(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn with_water_reminder<T>(update: impl FnOnce(&mut WaterReminder) -> T) -> T {
    let reminder = WATER_REMINDER.get_or_init(|| Mutex::new(WaterReminder::default()));
    let mut reminder = reminder
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut reminder)
}

fn with_task_reminders<T>(update: impl FnOnce(&mut TaskReminderQueue) -> T) -> T {
    let reminders = TASK_REMINDERS.get_or_init(|| Mutex::new(TaskReminderQueue::default()));
    let mut reminders = reminders
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut reminders)
}

fn unix_now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn reload_task_reminders() {
    let path = Settings::dir().join("tasks.txt");
    match std::fs::metadata(&path) {
        Ok(metadata) if metadata.len() > tasks::TASKS_FILE_MAX_BYTES as u64 => {
            eprintln!("Task reminders are disabled because the checklist exceeds 8 KB.");
            set_cached_tasks_text("");
            with_task_reminders(|reminders| reminders.replace_from_text(""));
        }
        Ok(_) => match std::fs::read_to_string(path) {
            Ok(text) => {
                set_cached_tasks_text(&text);
                with_task_reminders(|reminders| reminders.replace_from_text(&text));
            }
            Err(error) => eprintln!("Could not read the task checklist for reminders: {error}"),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            set_cached_tasks_text("");
            with_task_reminders(|reminders| reminders.replace_from_text(""));
        }
        Err(error) => eprintln!("Could not inspect the task checklist for reminders: {error}"),
    }
}

fn set_cached_tasks_text(text: &str) {
    *TASKS_TEXT_CACHE
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = text.to_owned();
}

fn cached_tasks_text() -> String {
    TASKS_TEXT_CACHE
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

unsafe fn update_task_reminder_timer(hwnd: HWND) {
    unsafe {
        let next_check =
            with_task_reminders(|reminders| reminders.next_check_seconds(unix_now_seconds()));
        if let Some(seconds) = next_check {
            let interval = seconds.saturating_mul(1000).min(u32::MAX as u64) as u32;
            if SetTimer(hwnd, TASK_REMINDER_TIMER_ID, interval.max(1000), None) == 0 {
                eprintln!("Could not schedule task reminders.");
            }
        } else {
            let _ = KillTimer(hwnd, TASK_REMINDER_TIMER_ID);
        }
    }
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

fn spark_samples(slot: &OnceLock<Mutex<VecDeque<u8>>>) -> Vec<u8> {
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

fn update_tasks_text_on_disk(hwnd: HWND, next_text: &str) {
    let dir = Settings::dir();
    if std::fs::create_dir_all(&dir).is_ok()
        && next_text.len() <= tasks::TASKS_FILE_MAX_BYTES
        && std::fs::write(dir.join("tasks.txt"), next_text).is_ok()
    {
        reload_task_reminders();
        unsafe {
            update_task_reminder_timer(hwnd);
        }
    }
}

fn launch_index() -> &'static [LaunchTarget] {
    LAUNCH_INDEX.get_or_init(build_launch_index)
}

fn lan_drop_snapshot() -> LanDropSnapshot {
    LAN_DROP
        .get()
        .and_then(|m| {
            m.lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(LanDropServer::snapshot)
        })
        .unwrap_or_default()
}

fn toggle_lan_drop(hwnd: HWND) {
    let slot = LAN_DROP.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(server) = guard.take() {
        server.stop();
        return;
    }
    let files: Vec<PathBuf> = with_file_shelf(|shelf| {
        shelf
            .items()
            .iter()
            .filter_map(|item| match item {
                ShelfItem::File(p) => Some(p.clone()),
                ShelfItem::Snippet(_) | ShelfItem::Shortcut { .. } => None,
            })
            .collect()
    });
    match LanDropServer::start(files, hwnd.0 as isize, WM_LANDROP_UPDATED) {
        Ok(server) => *guard = Some(server),
        Err(err) => eprintln!("Could not start LAN Drop: {err}"),
    }
}

fn dnd_suppresses_alerts() -> bool {
    settings_snapshot().is_some_and(|s| s.respect_dnd) && dnd::query_dnd_status().active
}

fn show_water_notification(hwnd: HWND) {
    if !should_display_alert_with_focus(hwnd, "WATER BREAK", false) {
        return;
    }
    show_tray_notification(
        hwnd,
        "Water break",
        "Take a moment to drink some water.",
        "Could not show the water reminder notification.",
    );
}

fn show_task_notifications(hwnd: HWND, titles: &[String]) {
    if titles.is_empty() || dnd_suppresses_alerts() {
        return;
    }
    let summary = titles.join("\n");
    let title = format!("Task reminders ({})", titles.len());
    show_tray_notification(
        hwnd,
        &title,
        &summary,
        "Could not show task reminder notifications.",
    );
}

fn show_tray_notification(hwnd: HWND, title: &str, message: &str, error_message: &str) {
    if !TRAY_ICON_ADDED.load(Ordering::SeqCst) {
        return;
    }

    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    copy_notification_text(&mut data.szInfoTitle, title);
    copy_notification_text(&mut data.szInfo, message);
    if !unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        eprintln!("{error_message}");
    }
}

fn copy_notification_text(target: &mut [u16], text: &str) {
    if target.is_empty() {
        return;
    }
    let mut offset = 0;
    for character in text.chars() {
        let mut encoded = [0; 2];
        let units = character.encode_utf16(&mut encoded);
        if offset + units.len() >= target.len() {
            break;
        }
        target[offset..offset + units.len()].copy_from_slice(units);
        offset += units.len();
    }
    target[offset] = 0;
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

fn effective_pill_mode(settings: &Settings) -> CollapsedPillMode {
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
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let hover_glowing = SPRING_RIG
        .get()
        .and_then(|m| m.lock().ok().map(|r| r.hover_glow.value > 0.5))
        .unwrap_or(false);
    if !settings.reduced_motion
        && (expanded || hover_glowing)
        && settings.theme.effect.is_animated()
    {
        return true;
    }
    SPECTRUM.get().is_some()
        && MEDIA
            .get()
            .is_some_and(|m| m.snapshot().playback == PlaybackState::Playing)
        && settings.spectrum_style != SpectrumStyle::Off
        && (!expanded || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA)
}

unsafe fn body_origin_px(hwnd: HWND, body_w_px: i32, body_h_px: i32) -> (i32, i32) {
    unsafe {
        let settings = settings_snapshot().unwrap_or_default();
        let top_offset = dip(settings.effective_top_gap_dip());
        target_monitor_info(hwnd, settings.follow_mode)
            .map(|(work, device, _)| {
                let offset_px = dip(settings.monitor_offset_dip(&device));
                compute_overlay_origin_for_edge(
                    work,
                    body_w_px,
                    body_h_px,
                    settings.edge,
                    top_offset,
                    offset_px,
                )
            })
            .unwrap_or_else(|| ((GetSystemMetrics(SM_CXSCREEN) - body_w_px) / 2, top_offset))
    }
}

unsafe fn present_overlay(hwnd: HWND) {
    let (body_w_dip, body_h_dip) = current_dimensions_dip();
    let total_w_dip = body_w_dip + SHADOW_PAD * 2;
    let total_h_dip = body_h_dip + SHADOW_PAD * 2;
    let eff = eff_dpi();
    let win_w = scale_for_dpi(total_w_dip, eff).max(1);
    let win_h = scale_for_dpi(total_h_dip, eff).max(1);
    let pad_px = scale_for_dpi(SHADOW_PAD, eff);
    let body_w_px = (win_w - pad_px * 2).max(1);
    let body_h_px = (win_h - pad_px * 2).max(1);
    let (body_x, body_y) = unsafe { body_origin_px(hwnd, body_w_px, body_h_px) };
    let win_x = body_x - pad_px;
    let win_y = body_y - pad_px;

    let expanded = EXPANDED.load(Ordering::SeqCst);
    let settings = settings_snapshot().unwrap_or_default();
    let snaps = cached_snapshots();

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
        let radius_dip = shape_radius_dip(settings.shape, body_h_dip);
        let radius_px = radius_dip * (eff as f32 / 96.0);
        let glass_alpha = if settings.backdrop_material == BackdropMaterial::None {
            theme.glass_alpha()
        } else {
            (theme.glass_alpha() - 0.14).clamp(0.62, 0.88)
        };
        let params = ShaderFrameParams::build(
            cap_w,
            cap_h,
            win_w,
            win_h,
            pad_px as f32,
            pad_px as f32,
            body_w_px as f32,
            body_h_px as f32,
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

        if rect_changed && !growing {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    win_x,
                    win_y,
                    win_w,
                    win_h,
                    SWP_NOACTIVATE | SWP_NOREDRAW,
                );
            }
        }
        let ok = gpu
            .render_and_present(eff, &params, |surface| {
                surface.set_origin(SHADOW_PAD as f32, SHADOW_PAD as f32);
                paint_morph_overlay(
                    surface, body_w_dip, body_h_dip, expand_mix, &settings, &snaps, theme,
                );
            })
            .is_ok();
        if ok && rect_changed && growing {
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    win_x,
                    win_y,
                    win_w,
                    win_h,
                    SWP_NOACTIVATE | SWP_NOREDRAW,
                );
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
    unsafe {
        sync_backdrop(hwnd, body_x, body_y, body_w_px, body_h_px);
    }
}

unsafe fn repaint_overlay(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd).as_bool() } {
        unsafe { present_overlay(hwnd) };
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
    // Avoid Windows DWM Acrylic resize stutter mid-animation by stepping to Blur until settled
    let live_mat = if ANIM_ACTIVE.load(Ordering::SeqCst)
        && settings.backdrop_material == BackdropMaterial::Acrylic
    {
        BackdropMaterial::Blur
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

unsafe fn begin_expand_transition(hwnd: HWND, target_expanded: bool) {
    EXPANDED.store(target_expanded, Ordering::SeqCst);
    if !target_expanded {
        OPENED_BY_HOVER.store(false, Ordering::SeqCst);
        PINNED_EXPANDED.store(false, Ordering::SeqCst);
        CLIP_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
        PLAN_ADD_ACTIVE.store(false, Ordering::SeqCst);
        CALC_TYPING.store(false, Ordering::SeqCst);
        unsafe {
            let _ = SetTimer(hwnd, TRIM_RAM_TIMER_ID, 3_000, None);
        }
    } else {
        unsafe {
            let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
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
        rig.tab_pill_slot
            .set_target(ACTIVE_TAB.load(Ordering::SeqCst) as f32 * 100.0);
    }
    unsafe { kick_animation(hwnd) };
}

unsafe fn step_expand_animation(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    let (cur_w, cur_h, still_moving) = if ANIM_ACTIVE.load(Ordering::SeqCst) {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let dt = now.duration_since(rig.last_tick).as_secs_f32();
        rig.last_tick = now;
        let moving = rig.step(dt, settings.animation_style);
        let cw = rig.width.value.round().clamp(40.0, 900.0) as i32;
        let ch = rig.height.value.round().clamp(24.0, 600.0) as i32;
        (cw, ch, moving)
    } else {
        let expanded = EXPANDED.load(Ordering::SeqCst);
        (window_width(expanded), window_height(expanded), false)
    };
    ANIM_CURRENT_W.store(cur_w, Ordering::SeqCst);
    ANIM_CURRENT_H.store(cur_h, Ordering::SeqCst);
    if !still_moving && ANIM_ACTIVE.load(Ordering::SeqCst) {
        ANIM_ACTIVE.store(false, Ordering::SeqCst);
        let tw = window_width(EXPANDED.load(Ordering::SeqCst));
        let th = window_height(EXPANDED.load(Ordering::SeqCst));
        ANIM_CURRENT_W.store(tw, Ordering::SeqCst);
        ANIM_CURRENT_H.store(th, Ordering::SeqCst);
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
}

fn draw_button_state(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
    hovered: bool,
) {
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    if selected {
        let top = theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16);
        let bottom = if hovered {
            theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
        } else {
            theme.accent
        };
        surface.fill_rounded_gradient_v(GradientRoundedSpec {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
            radius,
            top_rgb: top,
            top_alpha: 0.98,
            bottom_rgb: bottom,
            bottom_alpha: 0.96,
        });
        surface.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            0xFFFFFF,
            if hovered { 0.36 } else { 0.18 },
        );
        let fg = theme::Theme::contrast_fg(theme.accent);
        surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, fg);
    } else {
        let fill = if hovered {
            theme::Theme::mix_rgb(card, theme.text, 0.13)
        } else {
            card
        };
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            if hovered { 0.95 } else { 0.84 },
        );
        surface.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if hovered { 0.65 } else { 0.38 },
        );
        surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, theme.text);
    }
}

fn draw_button(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    draw_button_state(
        surface,
        text,
        rect,
        theme,
        selected,
        is_cursor_hovering(rect),
    );
}

fn draw_icon_pill(
    surface: &mut DrawSurface<'_>,
    icon: VectorIcon,
    rect: ButtonRect,
    theme: theme::Theme,
    active: bool,
    danger: bool,
) {
    let hovered = is_cursor_hovering(rect);
    let radius = (rect.height as f32 * 0.44).min(10.0);
    let fill = if danger && hovered {
        0xE11D48
    } else if active {
        theme.accent
    } else if hovered {
        theme::Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
    } else {
        theme.card_rgb()
    };
    let alpha = if active || (danger && hovered) {
        0.95
    } else if hovered {
        0.92
    } else {
        0.78
    };
    surface.fill_rounded_rect_f(
        rect.x as f32,
        rect.y as f32,
        rect.width as f32,
        rect.height as f32,
        radius,
        fill,
        alpha,
    );
    surface.draw_rounded_rect_f(
        rect.x as f32,
        rect.y as f32,
        rect.width as f32,
        rect.height as f32,
        radius,
        1.0,
        if danger && hovered {
            0xFDA4AF
        } else if hovered {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if hovered { 0.60 } else { 0.35 },
    );
    let fg = if danger && hovered {
        0xFFFFFF
    } else if active {
        theme::Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let icon_sz = (rect.height.min(rect.width) as f32 * 0.45).clamp(11.0, 14.5);
    surface.draw_icon(
        icon,
        rect.x as f32 + rect.width as f32 * 0.5,
        rect.y as f32 + rect.height as f32 * 0.5,
        icon_sz,
        fg,
        1.0,
    );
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

fn sync_lyrics_for_media(media: &MediaSnapshot, settings: &Settings) {
    if let Some(lyrics) = LYRICS.get() {
        lyrics.request(
            settings.lyrics_enabled,
            &media.artist,
            &media.title,
            &media.album_title,
            media.duration_ms,
            settings.lyrics_cache_max_mb,
        );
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
            let agents_on = settings.agents_enabled;
            let snap = sample_local_agents(agents_on);
            *AGENTS_SNAP
                .get_or_init(|| Mutex::new(AgentsSnapshot::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = snap;
        }
        TAB_PLAN => {
            reload_task_reminders();
            if let Some(weather) = WEATHER.get() {
                weather.configure(settings.weather_enabled, &settings.weather_city);
            }
        }
        TAB_CLIPBOARD | TAB_TIMER | TAB_TOOLS | TAB_SHELF | TAB_SETTINGS => {}
        _ => ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst),
    }
}

fn tab_at(x: i32, y: i32) -> Option<u32> {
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

fn is_cursor_hovering(rect: ButtonRect) -> bool {
    HOVER_POS
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| *g))
        .is_some_and(|(x, y)| rect.contains(x, y))
}

fn is_modal_edit_active() -> bool {
    LOOKUP_UI_OPEN.load(Ordering::SeqCst)
        || CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst)
        || PLAN_ADD_ACTIVE.load(Ordering::SeqCst)
        || CALC_TYPING.load(Ordering::SeqCst)
        || IS_SCRUBBING.load(Ordering::SeqCst)
        || MENU_OPEN.load(Ordering::SeqCst)
}

fn media_title(snapshot: &MediaSnapshot, strings: &i18n::Strings) -> String {
    let title = match snapshot.availability {
        Availability::NoSession => strings.no_media,
        Availability::Unavailable => strings.media_unavailable,
        Availability::Ready if snapshot.title.is_empty() => "Title unavailable",
        Availability::Ready => &snapshot.title,
    };
    truncate_text(title, 36)
}

fn truncate_text(value: &str, max_chars: usize) -> String {
    let mut chars = value.chars();
    let mut text = chars.by_ref().take(max_chars).collect::<String>();
    if chars.next().is_some() {
        text.push_str("...");
    }
    text
}

fn settings_palette_index(x: i32, y: i32) -> Option<usize> {
    let row = match y {
        128..=157 => 0,
        164..=193 => 1,
        200..=229 => 2,
        _ => return None,
    };
    let column = match x {
        20..=91 => 0,
        97..=168 => 1,
        174..=245 => 2,
        251..=322 => 3,
        328..=399 => 4,
        405..=476 => 5,
        _ => return None,
    };
    Some(row * 6 + column)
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
                let operation = wstr("open");
                let file = path
                    .as_os_str()
                    .encode_wide()
                    .chain(std::iter::once(0))
                    .collect::<Vec<_>>();
                let instance = unsafe {
                    ShellExecuteW(
                        HWND::default(),
                        PCWSTR(operation.as_ptr()),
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

fn add_tray_icon(hwnd: HWND) -> bool {
    let icon = match unsafe { LoadIconW(None, IDI_APPLICATION) } {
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
            if let Ok(mut guard) = CALC_STATE
                .get_or_init(|| Mutex::new(CalcState::default()))
                .lock()
            {
                guard.input = trimmed.to_owned();
                guard.output = conv;
            }
            unsafe { close_quick_lookup(hwnd) };
            ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
            TOOL_PAGE.store(TOOL_CALC, Ordering::SeqCst);
            unsafe {
                begin_expand_transition(hwnd, true);
                update_active_provider_timer(hwnd, true);
            }
            return;
        }
        if let Ok(mut guard) = CALC_STATE
            .get_or_init(|| Mutex::new(CalcState::default()))
            .lock()
            && let Ok(res) = guard.evaluate_and_record(trimmed)
        {
            let _ = copy_unicode_text_to_clipboard(hwnd, &res);
            unsafe { close_quick_lookup(hwnd) };
            ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
            TOOL_PAGE.store(TOOL_CALC, Ordering::SeqCst);
            unsafe {
                begin_expand_transition(hwnd, true);
                update_active_provider_timer(hwnd, true);
            }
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

fn with_stopwatch<T>(update: impl FnOnce(&mut Stopwatch) -> T) -> T {
    let stopwatch = STOPWATCH.get_or_init(|| Mutex::new(Stopwatch::default()));
    let mut stopwatch = stopwatch
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut stopwatch)
}

fn with_pomodoro<T>(update: impl FnOnce(&mut PomodoroTimer) -> T) -> T {
    let pomodoro = POMODORO.get_or_init(|| Mutex::new(PomodoroTimer::default()));
    let mut pomodoro = pomodoro
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut pomodoro)
}

fn countdown_status(now: Instant) -> (u64, bool, bool) {
    with_countdown(|countdown| {
        (
            countdown.remaining_seconds(now),
            countdown.is_running(),
            countdown.is_finished(),
        )
    })
}

fn stopwatch_status(now: Instant) -> (u64, bool) {
    with_stopwatch(|stopwatch| (stopwatch.elapsed_seconds(now), stopwatch.is_running()))
}

fn format_timer(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn format_stopwatch(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

fn format_network_rate(bytes_per_second: u64) -> String {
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
        let water_seconds = with_water_reminder(|reminder| {
            reminder
                .is_running()
                .then(|| reminder.remaining_seconds(now))
        });
        let visible = IsWindowVisible(hwnd).as_bool();
        let timer_display_visible = visible
            && (!EXPANDED.load(Ordering::SeqCst) || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_TIMER);
        let water_display_visible = visible
            && EXPANDED.load(Ordering::SeqCst)
            && ACTIVE_TAB.load(Ordering::SeqCst) == TAB_SYSTEM;
        match countdown_tick_interval_ms(
            countdown_seconds,
            stopwatch_running,
            pomodoro_seconds,
            water_seconds,
            timer_display_visible,
            water_display_visible,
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
    if !update_saved_settings(|settings| settings.clipboard_enabled = enabled) {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
    clipboard.set_enabled(enabled);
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
        TAB_SYSTEM => {
            with_water_reminder(|r| r.toggle(Instant::now()));
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_PLAN => notes::open(hwnd),
        TAB_SHELF => notes::open(hwnd),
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

fn resolve_accent_color(settings: &Settings, media: &MediaSnapshot) -> u32 {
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
    let settings = settings_snapshot().unwrap_or_default();
    if let Some(media) = MEDIA.get() {
        let m = media.snapshot();
        sync_lyrics_for_media(&m, &settings);
    }
    if let Some(sys) = SYSTEM.get() {
        let s = sys.snapshot();
        update_system_sparklines(&s);
    }
    if let Some(guard) = LAN_DROP.get()
        && let Ok(slot) = guard.lock()
        && let Some(ref server) = *slot
    {
        let files: Vec<PathBuf> = with_file_shelf(|shelf| {
            shelf
                .items()
                .iter()
                .filter_map(|item| match item {
                    ShelfItem::File(p) => Some(p.clone()),
                    ShelfItem::Snippet(_) | ShelfItem::Shortcut { .. } => None,
                })
                .collect()
        });
        server.update_shared_files(files);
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

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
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
            message if message == WM_LANDROP_UPDATED => {
                if let Some(guard) = LAN_DROP.get()
                    && let Ok(slot) = guard.lock()
                    && let Some(ref server) = *slot
                {
                    let new_files = server.take_uploaded_paths();
                    if !new_files.is_empty() {
                        with_file_shelf(|shelf| {
                            shelf.add(new_files);
                        });
                        save_shelf_state();
                    }
                }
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
                let _ = KillTimer(hwnd, TASK_REMINDER_TIMER_ID);
                let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, SPECTRUM_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
                let _ = KillTimer(hwnd, FOCUS_RECAP_TIMER_ID);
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
                    let mut pt = POINT::default();
                    let mut wr = RECT::default();
                    let pad = dip(SHADOW_PAD);
                    let still_on_pill = GetCursorPos(&mut pt).is_ok()
                        && GetWindowRect(hwnd, &mut wr).is_ok()
                        && pt.x >= wr.left + pad
                        && pt.x < wr.right - pad
                        && pt.y >= wr.top + pad
                        && pt.y < wr.bottom - pad;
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
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                if OPENED_BY_HOVER.load(Ordering::SeqCst)
                    && EXPANDED.load(Ordering::SeqCst)
                    && !PINNED_EXPANDED.load(Ordering::SeqCst)
                    && !is_modal_edit_active()
                {
                    let mut pt = POINT::default();
                    let mut wr = RECT::default();
                    let pad = dip(SHADOW_PAD);
                    let still_inside = GetCursorPos(&mut pt).is_ok()
                        && GetWindowRect(hwnd, &mut wr).is_ok()
                        && pt.x >= wr.left + pad
                        && pt.x < wr.right - pad
                        && pt.y >= wr.top + pad
                        && pt.y < wr.bottom - pad;
                    if !still_inside {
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
                let water_reminder_due = with_water_reminder(|reminder| reminder.tick(now));
                if water_reminder_due {
                    show_water_notification(hwnd);
                }
                if (countdown_finished || focus_phase_changed || water_reminder_due)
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
            WM_TIMER if wparam.0 == TASK_REMINDER_TIMER_ID => {
                let due = with_task_reminders(|reminders| reminders.due_titles(unix_now_seconds()));
                show_task_notifications(hwnd, &due);
                update_task_reminder_timer(hwnd);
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
                            && update_saved_settings(|s| s.theme = next_theme)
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
            message if message == notes::WM_TASKS_CHANGED => {
                reload_task_reminders();
                update_task_reminder_timer(hwnd);
                LRESULT(0)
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
            WM_CHAR
                if CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst)
                    || PLAN_ADD_ACTIVE.load(Ordering::SeqCst)
                    || CALC_TYPING.load(Ordering::SeqCst) =>
            {
                let code = wparam.0 as u32;
                if let Some(ch) = char::from_u32(code) {
                    if CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst) {
                        let mut q = CLIP_SEARCH_QUERY
                            .get_or_init(|| Mutex::new(String::new()))
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        match code {
                            0x08 => {
                                q.pop();
                            }
                            0x0D | 0x1B => {
                                CLIP_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
                            }
                            _ if !ch.is_control() && q.chars().count() < 32 => {
                                q.push(ch);
                            }
                            _ => {}
                        }
                    } else if PLAN_ADD_ACTIVE.load(Ordering::SeqCst) {
                        let slot = PLAN_ADD_INPUT.get_or_init(|| Mutex::new(String::new()));
                        let mut text = slot.lock().unwrap_or_else(|p| p.into_inner());
                        match code {
                            0x08 => {
                                text.pop();
                            }
                            0x1B => {
                                text.clear();
                                PLAN_ADD_ACTIVE.store(false, Ordering::SeqCst);
                            }
                            0x0D => {
                                let new_task = text.trim().to_owned();
                                text.clear();
                                PLAN_ADD_ACTIVE.store(false, Ordering::SeqCst);
                                drop(text);
                                if !new_task.is_empty()
                                    && let Some(line) =
                                        tasks::format_checklist_entry(&new_task, None)
                                {
                                    let mut cur = cached_tasks_text();
                                    if !cur.is_empty() && !cur.ends_with('\n') {
                                        cur.push('\n');
                                    }
                                    cur.push_str(&line);
                                    cur.push('\n');
                                    update_tasks_text_on_disk(hwnd, &cur);
                                }
                            }
                            _ if !ch.is_control() && text.chars().count() < 64 => {
                                text.push(ch);
                            }
                            _ => {}
                        }
                    } else if CALC_TYPING.load(Ordering::SeqCst) {
                        let slot = CALC_STATE.get_or_init(|| Mutex::new(CalcState::default()));
                        let mut calc = slot.lock().unwrap_or_else(|p| p.into_inner());
                        match code {
                            0x08 => {
                                calc.input.pop();
                                let expr = calc.input.clone();
                                if let Ok(v) = evaluate_expression(&expr) {
                                    calc.output = format_calc_result(v);
                                }
                            }
                            0x1B => {
                                CALC_TYPING.store(false, Ordering::SeqCst);
                            }
                            0x0D => {
                                let expr = calc.input.clone();
                                if let Ok(res) = calc.evaluate_and_record(&expr) {
                                    let _ = copy_unicode_text_to_clipboard(hwnd, &res);
                                }
                                CALC_TYPING.store(false, Ordering::SeqCst);
                            }
                            _ if !ch.is_control() && calc.input.chars().count() < 42 => {
                                calc.input.push(ch);
                                let expr = calc.input.clone();
                                if let Ok(v) = evaluate_expression(&expr) {
                                    calc.output = format_calc_result(v);
                                }
                            }
                            _ => {}
                        }
                    }
                    repaint_overlay(hwnd);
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
                    let prev = ACTIVE_TAB.load(Ordering::SeqCst);
                    let next = cycle_tab(if delta < 0 { 1 } else { -1 });
                    trigger_tab_transition(hwnd, prev, next);
                    update_active_provider_timer(hwnd, true);
                    update_countdown_timer(hwnd);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONDOWN => {
                let x = unscale(((lparam.0 as u16) as i16) as i32) - SHADOW_PAD;
                let y = unscale(((lparam.0 >> 16) as i16) as i32) - SHADOW_PAD;
                let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
                if EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                    && active_tab == TAB_MEDIA
                    && !MEDIA_LYRICS_VIEW.load(Ordering::SeqCst)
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
                    && (128..=236).contains(&y)
                    && (20..=430).contains(&x)
                {
                    let row = ((y - 128) / 26) as usize;
                    *SHELF_DRAG_CANDIDATE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some((row, x, y));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = unscale(((lparam.0 as u16) as i16) as i32) - SHADOW_PAD;
                let y = unscale(((lparam.0 >> 16) as i16) as i32) - SHADOW_PAD;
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
                            kick_animation(hwnd);
                            if !HOVER_OPEN_ARMED.swap(true, Ordering::SeqCst) {
                                let _ = SetTimer(hwnd, HOVER_OPEN_TIMER_ID, 85, None);
                            }
                        }
                    } else {
                        HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                        let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                        if EXPANDED.load(Ordering::SeqCst)
                            && OPENED_BY_HOVER.load(Ordering::SeqCst)
                            && !PINNED_EXPANDED.load(Ordering::SeqCst)
                            && !is_modal_edit_active()
                        {
                            let _ = SetTimer(hwnd, HOVER_CLOSE_TIMER_ID, 240, None);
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
                if !EXPANDED.load(Ordering::SeqCst) {
                    kick_animation(hwnd);
                } else if changed {
                    repaint_overlay(hwnd);
                }
                if OPENED_BY_HOVER.load(Ordering::SeqCst)
                    && EXPANDED.load(Ordering::SeqCst)
                    && !PINNED_EXPANDED.load(Ordering::SeqCst)
                    && !is_modal_edit_active()
                {
                    let _ = SetTimer(hwnd, HOVER_CLOSE_TIMER_ID, 240, None);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = unscale(((lparam.0 as u16) as i16) as i32) - SHADOW_PAD;
                let y = unscale(((lparam.0 >> 16) as i16) as i32) - SHADOW_PAD;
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
            let _ = update_saved_settings(|s| s.theme = next_theme);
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
        CLIP_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
        PLAN_ADD_ACTIVE.store(false, Ordering::SeqCst);
        CALC_TYPING.store(false, Ordering::SeqCst);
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
        TAB_SYSTEM => {
            if WATER_TOGGLE_BUTTON.contains(x, y) {
                with_water_reminder(|reminder| reminder.toggle(Instant::now()));
                unsafe { update_countdown_timer(hwnd) };
            } else if WATER_RESET_BUTTON.contains(x, y) {
                with_water_reminder(WaterReminder::reset);
                unsafe { update_countdown_timer(hwnd) };
            }
        }
        TAB_PLAN => handle_plan_click(hwnd, x, y),
        TAB_TOOLS => handle_tools_click(hwnd, x, y),
        TAB_SHELF => handle_shelf_click(hwnd, x, y),
        TAB_SETTINGS => handle_settings_click(hwnd, x, y),
        _ => {}
    }
}

fn handle_media_click(_hwnd: HWND, x: i32, y: i32) {
    if MEDIA_LYR_BUTTON.contains(x, y) {
        let next = !MEDIA_LYRICS_VIEW.load(Ordering::SeqCst);
        MEDIA_LYRICS_VIEW.store(next, Ordering::SeqCst);
        return;
    }
    let lyrics_view = MEDIA_LYRICS_VIEW.load(Ordering::SeqCst);
    let lyrics_enabled = settings_snapshot().is_some_and(|s| s.lyrics_enabled);
    if lyrics_view && lyrics_enabled && MEDIA_LYR_CLR_BUTTON.contains(x, y) {
        if let Some(lyrics) = LYRICS.get() {
            lyrics.clear_cache();
            if let Some(media) = MEDIA.get() {
                let snap = media.snapshot();
                let settings = settings_snapshot().unwrap_or_default();
                sync_lyrics_for_media(&snap, &settings);
            }
        }
        return;
    }
    if lyrics_view
        && lyrics_enabled
        && (MEDIA_LYR_OFFSET_DEC.contains(x, y) || MEDIA_LYR_OFFSET_INC.contains(x, y))
    {
        let delta = if MEDIA_LYR_OFFSET_DEC.contains(x, y) {
            -100
        } else {
            100
        };
        let _ = update_saved_settings(|s| {
            s.lyrics_offset_ms = (s.lyrics_offset_ms + delta).clamp(-3000, 3000);
        });
        return;
    }
    if lyrics_view && !lyrics_enabled && MEDIA_ENABLE_LYRICS_BUTTON.contains(x, y) {
        if update_saved_settings(|s| s.lyrics_enabled = true)
            && let Some(media) = MEDIA.get()
        {
            let snap = media.snapshot();
            let settings = settings_snapshot().unwrap_or_default();
            sync_lyrics_for_media(&snap, &settings);
        }
        return;
    }
    if !lyrics_view && MEDIA_SHUFFLE_BUTTON.contains(x, y) {
        if let Some(media) = MEDIA.get() {
            media.transport(TransportAction::ToggleShuffle);
        }
        return;
    }
    if !lyrics_view && MEDIA_REPEAT_BUTTON.contains(x, y) {
        if let Some(media) = MEDIA.get() {
            media.transport(TransportAction::CycleRepeat);
        }
        return;
    }
    if !lyrics_view && (92..=118).contains(&y) {
        if let Some(media) = MEDIA.get() {
            if (96..=152).contains(&x) {
                media.select_source(None);
            } else if (158..=248).contains(&x) {
                if let Some(src) = media.snapshot().sources.first() {
                    media.select_source(Some(src.aumid.clone()));
                }
            } else if (254..=344).contains(&x)
                && let Some(src) = media.snapshot().sources.get(1)
            {
                media.select_source(Some(src.aumid.clone()));
            }
        }
        return;
    }
    if !lyrics_view
        && !settings_snapshot().is_some_and(|s| s.onboarding_completed)
        && ONBOARDING_GOT_IT_BUTTON.contains(x, y)
    {
        let _ = update_saved_settings(|s| s.onboarding_completed = true);
        return;
    }
    let transport_row = if lyrics_view {
        (222..=258).contains(&y)
    } else {
        (206..=248).contains(&y)
    };
    if transport_row && let Some(media) = MEDIA.get() {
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
    // Master output buttons: y = 130..158 (left card 20..242)
    if (130..=158).contains(&y) && x < 246 {
        if let Some(audio) = AUDIO.get() {
            let action = if (28..86).contains(&x) {
                Some(AudioAction::Down)
            } else if (94..166).contains(&x) {
                Some(AudioAction::ToggleMute)
            } else if (174..234).contains(&x) {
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
    // Brightness buttons: y = 130..158 (right card 254..476)
    if (130..=158).contains(&y) && x >= 254 {
        if let Some(brightness) = BRIGHTNESS.get() {
            if (262..360).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Down);
            } else if (370..468).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Up);
            }
        }
        return;
    }
    // Quick Controls strip: y = 174..204 (WIFI, BT, MIC, NIGHT, FOCUS)
    if (174..=204).contains(&y) {
        if (20..104).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleWifi);
            }
        } else if (113..197).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleBluetooth);
            }
        } else if (206..290).contains(&x) {
            if let Some(audio) = AUDIO.get() {
                audio.action(AudioAction::ToggleMicMute);
            }
        } else if (299..383).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleNightTint);
            }
        } else if (392..476).contains(&x) {
            toggle_focus_mode(hwnd);
        }
        return;
    }
    // Per-app audio sessions: y = 214..284 (up to 3 rows x 23px)
    if (214..=284).contains(&y)
        && let Some(audio) = AUDIO.get()
    {
        let row = ((y - 214) / 23) as usize;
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
    if CLIP_SEARCH_BUTTON.contains(x, y) {
        let was =
            CLIP_SEARCH_ACTIVE.swap(!CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst), Ordering::SeqCst);
        if was {
            CLIP_SEARCH_QUERY
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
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
    // Pinned bar at y = 114..134 if present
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
    if (list_top..=264).contains(&y) {
        let image_rows = snap.images.len().min(1);
        if image_rows > 0 && y >= 216 {
            if x >= 440 {
                clipboard.delete_image(0);
            }
            return;
        }
        let vis_row = ((y - list_top) / 22) as usize;
        let query = CLIP_SEARCH_QUERY
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let filtered = clipboard::filter_clips(&snap.items, &query);
        if let Some((orig_idx, _)) = filtered.get(vis_row) {
            if x >= 440 {
                clipboard.delete(*orig_idx);
            } else if x >= 400 {
                clipboard.pin_item(*orig_idx);
            } else {
                clipboard.copy_item(*orig_idx);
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

fn handle_plan_click(hwnd: HWND, x: i32, y: i32) {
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
    {
        if let Some(weather) = WEATHER.get() {
            weather.refresh_now();
        }
    } else if PLAN_ADD_TASK_BUTTON.contains(x, y) {
        PLAN_ADD_ACTIVE.store(!PLAN_ADD_ACTIVE.load(Ordering::SeqCst), Ordering::SeqCst);
    } else if PLAN_NOTES_BUTTON.contains(x, y) {
        notes::open(hwnd);
    } else if (242..=476).contains(&x) && (190..=248).contains(&y) {
        let row_idx = ((y - 190) / 19) as usize;
        let text = cached_tasks_text();
        let rows = tasks::parse_checklist_rows(&text, 3);
        if let Some(row) = rows.get(row_idx)
            && let Some(updated) = tasks::toggle_checklist_line(&text, row.line_index)
        {
            update_tasks_text_on_disk(hwnd, &updated);
        }
    }
}

fn handle_tools_click(hwnd: HWND, x: i32, y: i32) {
    if (92..=122).contains(&y) {
        let page = match x {
            20..=104 => Some(TOOL_CALC),
            113..=197 => Some(TOOL_CONV),
            206..=290 => Some(TOOL_COLOR),
            299..=383 => Some(TOOL_SHOT_OCR),
            392..=476 => Some(TOOL_QR),
            _ => None,
        };
        if let Some(p) = page {
            CALC_TYPING.store(false, Ordering::SeqCst);
            TOOL_PAGE.store(p, Ordering::SeqCst);
        }
        return;
    }

    match TOOL_PAGE.load(Ordering::SeqCst) {
        TOOL_CALC => {
            if (130..=160).contains(&y) && (20..=388).contains(&x) {
                CALC_TYPING.store(!CALC_TYPING.load(Ordering::SeqCst), Ordering::SeqCst);
            } else if (130..=160).contains(&y) && (396..=476).contains(&x) {
                let mut calc = CALC_STATE
                    .get_or_init(|| Mutex::new(CalcState::default()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                let expr = calc.input.clone();
                if let Ok(res) = calc.evaluate_and_record(&expr) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &res);
                }
                CALC_TYPING.store(false, Ordering::SeqCst);
            } else if (166..=196).contains(&y) {
                if x >= 396 {
                    let out = CALC_STATE
                        .get_or_init(|| Mutex::new(CalcState::default()))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .output
                        .clone();
                    if !out.is_empty() {
                        let _ = copy_unicode_text_to_clipboard(hwnd, &out);
                    }
                } else {
                    let sample = match x {
                        20..=136 => "200+10%",
                        144..=260 => "1250*15%",
                        268..=384 => "2^10",
                        _ => "",
                    };
                    if !sample.is_empty()
                        && let Ok(mut calc) = CALC_STATE
                            .get_or_init(|| Mutex::new(CalcState::default()))
                            .lock()
                    {
                        let _ = calc.evaluate_and_record(sample);
                    }
                }
            } else if (204..=280).contains(&y) {
                let row = ((y - 204) / 19) as usize;
                let hist = CALC_STATE
                    .get_or_init(|| Mutex::new(CalcState::default()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .history
                    .clone();
                if let Some(entry) = hist.get(row) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &entry.result);
                }
            }
        }
        TOOL_CONV => {
            if (130..=158).contains(&y) {
                if (20..=176).contains(&x) {
                    let next = (CONV_CATEGORY.load(Ordering::SeqCst) + 1)
                        % ConverterCategory::ALL.len() as u32;
                    CONV_CATEGORY.store(next, Ordering::SeqCst);
                } else if (184..=274).contains(&x) {
                    let cur = CONV_VALUE_IDX.load(Ordering::SeqCst);
                    CONV_VALUE_IDX.store((cur - 1).max(0), Ordering::SeqCst);
                } else if (282..=372).contains(&x) {
                    let cur = CONV_VALUE_IDX.load(Ordering::SeqCst);
                    CONV_VALUE_IDX.store((cur + 1).min(4), Ordering::SeqCst);
                } else if (380..=476).contains(&x) {
                    CONV_VALUE_IDX.store(2, Ordering::SeqCst);
                }
            }
        }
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
    if SHELF_PASTE_BUTTON.contains(x, y) {
        paste_into_shelf(hwnd);
        SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
    } else if SHELF_NOTES_BUTTON.contains(x, y) {
        notes::open(hwnd);
    } else if SHELF_PIN_APP_BUTTON.contains(x, y) {
        unsafe { open_quick_lookup(hwnd) };
        *LOOKUP_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = ">".to_owned();
    } else if SHELF_LANDROP_BUTTON.contains(x, y) {
        toggle_lan_drop(hwnd);
    } else if SHELF_CLEAR_BUTTON.contains(x, y) {
        with_file_shelf(FileShelf::clear);
        save_shelf_state();
        SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
    } else {
        let drop_snap = lan_drop_snapshot();
        if drop_snap.active && (230..=258).contains(&y) && (326..=476).contains(&x) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &drop_snap.url);
            return;
        }
        if (128..=236).contains(&y) {
            let row = ((y - 128) / 26) as usize;
            let right_limit = if drop_snap.active { 320 } else { 440 };
            if x >= right_limit {
                with_file_shelf(|shelf| {
                    let _ = shelf.remove(row);
                });
                save_shelf_state();
            } else {
                open_shelf_item(hwnd, row);
            }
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
            if let Some(index) = settings_palette_index(x, y)
                && let Some(name) = theme::Theme::PRESET_NAMES.get(index)
                && let Some(next_theme) = theme::Theme::named(name)
            {
                let _ = update_saved_settings(|settings| settings.theme = next_theme);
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
            } else if STYLE_LYRICS_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.lyrics_enabled);
                if update_saved_settings(|s| s.lyrics_enabled = next)
                    && let Some(media) = MEDIA.get()
                {
                    let snap = media.snapshot();
                    let settings = settings_snapshot().unwrap_or_default();
                    sync_lyrics_for_media(&snap, &settings);
                }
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

fn shape_radius_dip(shape: OverlayShape, body_h_dip: i32) -> f32 {
    match shape {
        OverlayShape::Pill => (body_h_dip as f32 * 0.5).min(24.0),
        OverlayShape::Rounded | OverlayShape::Floating => (body_h_dip as f32 * 0.5).min(20.0),
        OverlayShape::Notch => (body_h_dip as f32 * 0.5).min(22.0),
        OverlayShape::Square => 4.0,
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn build_snapshots_now() -> ExpandedSnapshots {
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
        notifs: NOTIFICATIONS
            .get()
            .map(NotificationClient::snapshot)
            .unwrap_or_default(),
        spectrum: SPECTRUM
            .get()
            .map(SpectrumClient::snapshot)
            .unwrap_or_default(),
        lyrics: LYRICS.get().map(LyricsClient::snapshot).unwrap_or_default(),
        weather: WEATHER
            .get()
            .map(WeatherClient::snapshot)
            .unwrap_or_default(),
        bluetooth: BLUETOOTH
            .get()
            .map(BluetoothClient::snapshot)
            .unwrap_or_default(),
        dnd: dnd::query_dnd_status(),
        shelf_items: with_file_shelf(|shelf| shelf.items().to_vec()),
        lock_keys: read_lock_keys(),
        agents: AGENTS_SNAP
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default(),
        lan_drop: lan_drop_snapshot(),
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

fn active_collapsed_dims_from_snaps(settings: &Settings, snaps: &ExpandedSnapshots) -> (i32, i32) {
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

fn paint_morph_overlay(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expand_mix: f32,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    theme: theme::Theme,
) {
    let strings = i18n::strings(settings.language);
    let mix = expand_mix.clamp(0.0, 1.0);
    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
        if mix >= 0.99 && width_dip >= EXPANDED_WIDTH - 2 && height_dip >= EXPANDED_HEIGHT - 2 {
            paint_lookup_overlay(surface, theme, strings);
            return;
        }
        let alpha = smoothstep(0.18, 0.90, mix);
        if alpha > 0.02 {
            let base_ox = SHADOW_PAD as f32;
            let base_oy = SHADOW_PAD as f32;
            surface.push_clip_translate(0.0, 0.0, width_dip as f32, height_dip as f32, 0.0);
            surface.push_alpha_layer(
                alpha,
                0.0,
                0.0,
                EXPANDED_WIDTH as f32,
                EXPANDED_HEIGHT as f32,
            );
            let dx = (width_dip as f32 - EXPANDED_WIDTH as f32) * 0.5;
            let dy = -10.0 * (1.0 - smoothstep(0.18, 0.95, mix));
            surface.set_origin(base_ox + dx, base_oy + dy);
            paint_lookup_overlay(surface, theme, strings);
            surface.set_origin(base_ox, base_oy);
            surface.pop_alpha_layer();
            surface.pop_clip_translate(0.0);
        }
        return;
    }

    if mix <= 0.01 && height_dip <= 70 {
        paint_collapsed_overlay(
            surface, width_dip, height_dip, settings, theme, snaps, strings,
        );
        return;
    }
    if mix >= 0.99 && width_dip >= EXPANDED_WIDTH - 2 && height_dip >= EXPANDED_HEIGHT - 2 {
        paint_overlay_surface_with_snaps(surface, width_dip, height_dip, true, settings, snaps);
        return;
    }

    let base_ox = SHADOW_PAD as f32;
    let base_oy = SHADOW_PAD as f32;
    surface.push_clip_translate(0.0, 0.0, width_dip as f32, height_dip as f32, 0.0);

    let collapsed_alpha = 1.0 - smoothstep(0.0, 0.42, mix);
    if collapsed_alpha > 0.02 {
        let (cw, ch) = active_collapsed_dims_from_snaps(settings, snaps);
        let dx_c = (width_dip as f32 - cw as f32) * 0.5;
        let dy_c = ((height_dip as f32 - ch as f32) * 0.22).clamp(0.0, 10.0);
        surface.set_origin(base_ox + dx_c, base_oy + dy_c);
        surface.push_alpha_layer(collapsed_alpha, 0.0, 0.0, cw as f32, ch as f32);
        paint_collapsed_overlay(surface, cw, ch, settings, theme, snaps, strings);
        surface.pop_alpha_layer();
        surface.set_origin(base_ox, base_oy);
    }

    let expanded_alpha = smoothstep(0.20, 0.92, mix);
    if expanded_alpha > 0.02 {
        let dx_e = (width_dip as f32 - EXPANDED_WIDTH as f32) * 0.5;
        let dy_e = -10.0 * (1.0 - smoothstep(0.18, 0.95, mix));
        surface.set_origin(base_ox + dx_e, base_oy + dy_e);
        surface.push_alpha_layer(
            expanded_alpha,
            0.0,
            0.0,
            EXPANDED_WIDTH as f32,
            EXPANDED_HEIGHT as f32,
        );
        paint_overlay_surface_with_snaps(
            surface,
            EXPANDED_WIDTH,
            EXPANDED_HEIGHT,
            true,
            settings,
            snaps,
        );
        surface.pop_alpha_layer();
        surface.set_origin(base_ox, base_oy);
    }

    surface.pop_clip_translate(0.0);
}

fn paint_layered_overlay_with_snaps(
    surface: &mut DrawSurface<'_>,
    body_w: i32,
    body_h: i32,
    pad: i32,
    expanded: bool,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) {
    let theme = effective_theme(settings, &snaps.media);
    let radius = shape_radius_dip(settings.shape, body_h);
    let glass_alpha = if settings.backdrop_material == BackdropMaterial::None {
        theme.glass_alpha()
    } else {
        (theme.glass_alpha() - 0.14).clamp(0.62, 0.88)
    };
    surface.draw_island_chrome(ChromeSpec {
        body_x: pad as f32,
        body_y: pad as f32,
        body_w: body_w as f32,
        body_h: body_h as f32,
        radius,
        top_rgb: theme.top_grad_rgb(),
        bottom_rgb: theme.background,
        border_rgb: theme.border_rgb(),
        accent_rgb: theme.accent,
        glass_alpha,
        light_theme: theme.is_light(),
        clip_top_shadow: settings.shape == OverlayShape::Notch
            && settings.edge == EdgePosition::Top,
    });
    surface.set_origin(pad as f32, pad as f32);
    paint_overlay_surface_with_snaps(surface, body_w, body_h, expanded, settings, snaps);
}

#[cfg(test)]
fn paint_layered_overlay(
    surface: &mut DrawSurface<'_>,
    body_w: i32,
    body_h: i32,
    pad: i32,
    expanded: bool,
    settings: &Settings,
) {
    let snaps = build_snapshots_now();
    paint_layered_overlay_with_snaps(surface, body_w, body_h, pad, expanded, settings, &snaps);
}

struct ExpandedSnapshots {
    media: MediaSnapshot,
    audio: AudioSnapshot,
    controls: ControlsSnapshot,
    brightness: brightness::BrightnessSnapshot,
    clipboard: clipboard::ClipboardSnapshot,
    system: system::SystemSnapshot,
    privacy: privacy::PrivacySnapshot,
    notifs: notifications::NotificationSnapshot,
    spectrum: spectrum::SpectrumSnapshot,
    lyrics: lyrics::LyricsSnapshot,
    weather: WeatherSnapshot,
    bluetooth: bluetooth::BluetoothSnapshot,
    dnd: dnd::DndStatus,
    shelf_items: Vec<ShelfItem>,
    lock_keys: privacy::LockKeysSnapshot,
    agents: AgentsSnapshot,
    lan_drop: LanDropSnapshot,
}

fn effective_theme(settings: &Settings, media: &MediaSnapshot) -> theme::Theme {
    let mut theme = settings.theme;
    theme.accent = resolve_accent_color(settings, media);
    theme
}

fn draw_icon_label_pill(
    surface: &mut DrawSurface<'_>,
    icon: VectorIcon,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    let hovered = is_cursor_hovering(rect);
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    if selected {
        surface.fill_rounded_gradient_v(GradientRoundedSpec {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
            radius,
            top_rgb: theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
            top_alpha: 0.98,
            bottom_rgb: if hovered {
                theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
            } else {
                theme.accent
            },
            bottom_alpha: 0.96,
        });
        surface.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            0xFFFFFF,
            if hovered { 0.36 } else { 0.18 },
        );
    } else {
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            if hovered {
                theme::Theme::mix_rgb(card, theme.text, 0.13)
            } else {
                card
            },
            if hovered { 0.95 } else { 0.84 },
        );
        surface.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if hovered { 0.65 } else { 0.38 },
        );
    }
    let fg = if selected {
        theme::Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let ix = rect.x as f32 + 14.0;
    let iy = rect.y as f32 + rect.height as f32 * 0.5;
    surface.draw_icon(icon, ix, iy, 9.5, fg, 1.0);
    surface.draw_centered_text(
        text,
        rect.x + 22,
        rect.y,
        (rect.width - 26).max(16),
        rect.height,
        fg,
    );
}

fn paint_spectrum(
    surface: &mut DrawSurface<'_>,
    style: SpectrumStyle,
    snap: &spectrum::SpectrumSnapshot,
    rect: ButtonRect,
    theme: theme::Theme,
) {
    if style == SpectrumStyle::Off {
        return;
    }
    match style {
        SpectrumStyle::Bars | SpectrumStyle::Led => {
            let count = SPECTRUM_BANDS as i32;
            let gap = 3;
            let bar_w = ((rect.width - gap * (count - 1)) / count).max(4);
            for (idx, level) in snap.bands.iter().enumerate() {
                let x = rect.x + idx as i32 * (bar_w + gap);
                let fill_h = ((rect.height as f32) * level.clamp(0.08, 1.0)).round() as i32;
                let y = rect.y + (rect.height - fill_h);
                let color = if style == SpectrumStyle::Led && *level > 0.72 {
                    theme.warning
                } else if *level > 0.12 {
                    theme.accent
                } else {
                    theme.background
                };
                if *level > 0.12 {
                    surface.fill_rounded_rect(x, y, bar_w, fill_h, 2.0, color);
                } else {
                    surface.fill_rounded_rect_f(
                        x as f32,
                        rect.y as f32 + rect.height as f32 - 4.0,
                        bar_w as f32,
                        3.0,
                        1.5,
                        theme.text,
                        0.15,
                    );
                }
            }
        }
        SpectrumStyle::Orb => {
            let cx = rect.x as f32 + rect.width as f32 * 0.5;
            let cy = rect.y as f32 + rect.height as f32 * 0.5;
            let r = (rect.height as f32 * 0.28) + snap.peak * (rect.height as f32 * 0.24);
            surface.draw_circle(cx, cy, r + 4.0, 1.5, theme.background);
            surface.fill_circle(cx, cy, r, theme.accent);
        }
        SpectrumStyle::Off => {}
    }
}

fn paint_collapsed_overlay(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    settings: &Settings,
    theme: theme::Theme,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
) {
    if !LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
        match effective_pill_mode(settings) {
            CollapsedPillMode::Telemetry => {
                let cpu = snaps
                    .system
                    .cpu_percent
                    .map(|v| format!("CPU {v}%"))
                    .unwrap_or_else(|| "CPU --".to_owned());
                let gpu = snaps
                    .system
                    .gpu_percent
                    .map(|v| format!("GPU {v}%"))
                    .unwrap_or_else(|| "GPU --".to_owned());
                let ram = snaps
                    .system
                    .memory_percent
                    .map(|v| format!("RAM {v}%"))
                    .unwrap_or_else(|| "RAM --".to_owned());
                let disk = snaps
                    .system
                    .disk_used_percent
                    .map(|v| format!("DSK {v}%"))
                    .unwrap_or_else(|| "DSK --".to_owned());
                surface.fill_circle_alpha(20.0, 21.0, 10.0, theme.accent, 0.16);
                surface.draw_icon(VectorIcon::ModeCpu, 20.0, 21.0, 11.0, theme.accent, 1.0);
                surface.draw_text(
                    &format!("{cpu}  ·  {gpu}"),
                    38,
                    4,
                    width_dip - 54,
                    theme.text,
                    true,
                );
                let line2 = if width_dip >= 250 {
                    format!("{ram}  ·  {disk}")
                } else {
                    ram
                };
                surface.draw_caption(&line2, 38, 22, width_dip - 54, theme.muted);
                if snaps.privacy.camera_active || snaps.privacy.microphone_active {
                    surface.fill_circle((width_dip - 12) as f32, 21.0, 3.5, theme.warning);
                }
                return;
            }
            CollapsedPillMode::NetSpeed => {
                let (down, up) = match (
                    snaps.system.download_bytes_per_second,
                    snaps.system.upload_bytes_per_second,
                ) {
                    (Some(d), Some(u)) => (
                        format!("{} /s", format_network_rate(d).trim_end_matches("/s")),
                        format!("{} /s", format_network_rate(u).trim_end_matches("/s")),
                    ),
                    _ => ("--".to_owned(), "--".to_owned()),
                };
                surface.fill_circle_alpha(20.0, 21.0, 10.0, theme.accent, 0.16);
                surface.draw_icon(VectorIcon::ModeNet, 20.0, 21.0, 11.0, theme.accent, 1.0);
                surface.draw_text(
                    &format!("DN {down}"),
                    38,
                    4,
                    width_dip - 54,
                    theme.text,
                    true,
                );
                surface.draw_caption(&format!("UP {up}"), 38, 22, width_dip - 54, theme.muted);
                return;
            }
            CollapsedPillMode::Weather => {
                surface.fill_circle_alpha(20.0, 21.0, 10.0, theme.accent, 0.16);
                surface.draw_icon(VectorIcon::ModeWeather, 20.0, 21.0, 11.0, theme.accent, 1.0);
                if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready {
                    let temp = weather::format_temperature(
                        snaps.weather.temp_c,
                        settings.weather_fahrenheit,
                    );
                    let city = if settings.weather_city.trim().is_empty() {
                        "Local"
                    } else {
                        settings.weather_city.trim()
                    };
                    surface.draw_text(
                        &truncate_text(&format!("{temp} · {}", snaps.weather.condition), 20),
                        38,
                        4,
                        width_dip - 52,
                        theme.text,
                        true,
                    );
                    surface.draw_caption(
                        &truncate_text(city, 22),
                        38,
                        22,
                        width_dip - 52,
                        theme.muted,
                    );
                } else {
                    surface.draw_text("Weather", 38, 4, width_dip - 52, theme.text, true);
                    surface.draw_caption(
                        if settings.weather_enabled {
                            "Syncing..."
                        } else {
                            "Enable in Plan"
                        },
                        38,
                        22,
                        width_dip - 52,
                        theme.muted,
                    );
                }
                return;
            }
            CollapsedPillMode::Battery => {
                surface.fill_circle_alpha(20.0, 21.0, 10.0, theme.accent, 0.16);
                surface.draw_icon(VectorIcon::ModeBattery, 20.0, 21.0, 11.0, theme.accent, 1.0);
                let (head, sub) = match snaps.system.battery {
                    BatteryStatus::Percent(v) => (
                        format!("Battery {v}%"),
                        snaps
                            .system
                            .disk_used_percent
                            .map(|d| format!("Disk {d}% used"))
                            .unwrap_or_else(|| "Healthy power".to_owned()),
                    ),
                    BatteryStatus::NoBattery => (
                        "AC Power".to_owned(),
                        snaps
                            .system
                            .cpu_percent
                            .map(|c| format!("CPU {c}% active"))
                            .unwrap_or_else(|| "Desktop line".to_owned()),
                    ),
                    BatteryStatus::Unavailable => {
                        ("Power".to_owned(), "Status unavailable".to_owned())
                    }
                };
                surface.draw_text(&head, 38, 4, width_dip - 52, theme.text, true);
                surface.draw_caption(&sub, 38, 22, width_dip - 52, theme.muted);
                return;
            }
            CollapsedPillMode::ClockMedia => {}
        }
    }

    if settings.slim_on_maximized
        && MAXIMIZED_SLIM.load(Ordering::SeqCst)
        && width_dip <= SLIM_COLLAPSED_WIDTH
    {
        let now_local = calendar::current_local_datetime();
        let slim_lbl = if snaps.media.availability == Availability::Ready
            && snaps.media.playback == PlaybackState::Playing
        {
            truncate_text(&snaps.media.title, 13)
        } else {
            calendar::format_clock(now_local, settings.clock_24h, false)
        };
        surface.draw_text(&slim_lbl, 24, 9, width_dip - 32, theme.text, true);
        return;
    }

    let now_local = calendar::current_local_datetime();
    let (remaining_seconds, timer_running, timer_finished) = countdown_status(Instant::now());
    let (elapsed_seconds, stopwatch_running) = stopwatch_status(Instant::now());
    let (focus_phase, _done, focus_remaining, focus_running) = with_pomodoro(|pomodoro| {
        (
            pomodoro.phase(),
            pomodoro.completed_focus_sessions(),
            pomodoro.remaining_seconds(Instant::now()),
            pomodoro.is_running(),
        )
    });

    let focus_recap = FOCUS_RECAP_ACTIVE.load(Ordering::SeqCst).then(|| {
        FOCUS_RECAP_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });
    let alert_text = AUDIO_ALERT_ACTIVE.load(Ordering::SeqCst).then(|| {
        AUDIO_ALERT_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });
    let bt_alert = BT_ALERT_ACTIVE.load(Ordering::SeqCst).then(|| {
        BT_ALERT_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });

    let (title, subtitle, warn_sub) = if let Some(recap) = focus_recap
        && !recap.is_empty()
    {
        ("Focus Complete".to_owned(), recap, false)
    } else if let Some(bt) = bt_alert
        && !bt.is_empty()
    {
        ("Bluetooth".to_owned(), bt, false)
    } else if let Some(alert) = alert_text
        && !alert.is_empty()
    {
        ("Audio".to_owned(), alert, false)
    } else if timer_finished {
        ("Timer Done".to_owned(), "Tap to restart".to_owned(), true)
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH && stopwatch_running {
        (
            "Stopwatch".to_owned(),
            format_stopwatch(elapsed_seconds),
            false,
        )
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO && focus_running {
        (
            match focus_phase {
                FocusPhase::Focus => "Focus".to_owned(),
                FocusPhase::Break => "Break".to_owned(),
            },
            format_timer(focus_remaining),
            false,
        )
    } else if timer_running {
        ("Timer".to_owned(), format_timer(remaining_seconds), false)
    } else if snaps.media.availability == Availability::Ready {
        let sub = if !snaps.media.artist.is_empty() {
            snaps.media.artist.clone()
        } else if snaps.media.playback == PlaybackState::Playing {
            "Playing".to_owned()
        } else {
            strings.tap_to_open.to_owned()
        };
        (
            media_title(&snaps.media, strings),
            truncate_text(&sub, 20),
            false,
        )
    } else if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        let active = match (snaps.privacy.camera_active, snaps.privacy.microphone_active) {
            (true, true) => "Camera + Mic",
            (true, false) => "Camera Active",
            (false, true) => "Mic Active",
            (false, false) => unreachable!(),
        };
        (active.to_owned(), "Privacy Guard".to_owned(), true)
    } else {
        (
            calendar::format_clock(now_local, settings.clock_24h, false),
            calendar::format_short_date(now_local),
            false,
        )
    };

    if !(settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst)) {
        let glow_mix = SPRING_RIG
            .get()
            .and_then(|m| {
                m.lock()
                    .ok()
                    .map(|r| (r.hover_glow.value / 100.0).clamp(0.0, 1.0))
            })
            .unwrap_or(0.0);
        if glow_mix > 0.02 {
            let pill_radius = (height_dip as f32 * 0.5).min(24.0);
            surface.fill_radial_glow_in_rounded(
                RadialGlowSpec {
                    cx: width_dip as f32 * 0.5,
                    cy: height_dip as f32 * 0.5,
                    rx: width_dip as f32 * 0.48,
                    ry: height_dip as f32 * 0.85,
                    rgb: theme.accent,
                    center_alpha: 0.16 * glow_mix,
                },
                RoundedBounds {
                    x: 0.0,
                    y: 0.0,
                    width: width_dip as f32,
                    height: height_dip as f32,
                    radius: pill_radius,
                },
            );
        }
        if snaps.media.availability == Availability::Ready
            && let Some(art) = snaps.media.art.as_ref()
        {
            surface.fill_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, theme.card_rgb(), 0.9);
            surface.draw_bgra_thumbnail(ThumbnailSpec {
                x: 10,
                y: 8,
                width: 26,
                height: 26,
                img_w: art.width,
                img_h: art.height,
                bgra_top_down: &art.bgra,
            });
            surface.draw_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, 1.0, theme.border_rgb(), 0.5);
        } else {
            let cy = height_dip as f32 * 0.5;
            surface.fill_circle_alpha(20.0, cy, 9.0 + glow_mix * 2.0, theme.accent, 0.22);
            surface.draw_icon(VectorIcon::ModeClock, 20.0, cy, 10.5, theme.accent, 1.0);
        }
    }

    let left_x = if snaps.media.availability == Availability::Ready && snaps.media.art.is_some() {
        42
    } else {
        36
    };
    let right_reserve = if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready
    {
        56
    } else {
        16
    };
    let text_w = (width_dip - left_x - right_reserve).max(90);
    surface.draw_text(
        &truncate_text(&title, 18),
        left_x,
        4,
        text_w,
        theme.text,
        true,
    );
    surface.draw_caption(
        &truncate_text(&subtitle, 22),
        left_x,
        22,
        text_w + 4,
        if warn_sub { theme.warning } else { theme.muted },
    );

    if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready {
        let temp = weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
        surface.draw_text(&temp, width_dip - 52, 10, 40, theme.accent, true);
    }

    if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        surface.fill_circle((width_dip - 12) as f32, 21.0, 3.8, theme.warning);
    } else if settings.respect_dnd && snaps.dnd.active {
        surface.fill_circle((width_dip - 12) as f32, 21.0, 3.2, theme.accent);
    }
}

fn paint_lookup_overlay(
    surface: &mut DrawSurface<'_>,
    theme: theme::Theme,
    strings: &i18n::Strings,
) {
    surface.fill_circle_alpha(24.0, 26.0, 9.0, theme.accent, 0.18);
    surface.draw_icon(VectorIcon::Search, 24.0, 26.0, 10.5, theme.accent, 1.0);
    surface.draw_text("Quick Lookup", 40, 14, 240, theme.accent, true);
    draw_button(surface, strings.hide, LOOKUP_CLOSE_BUTTON, theme, false);
    surface.fill_rounded_rect(20, 52, 366, 30, 8.0, theme.background);
    surface.draw_rounded_rect(RectStrokeSpec {
        x: 20,
        y: 52,
        width: 366,
        height: 30,
        radius: 8.0,
        stroke_width: 1.0,
        rgb: theme.accent,
    });
    let input = LOOKUP_INPUT
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let display = if input.is_empty() {
        "Word, =calc, >app, or @city London".to_owned()
    } else {
        format!("{input}_")
    };
    surface.draw_text(
        &truncate_text(&display, 46),
        28,
        58,
        350,
        if input.is_empty() {
            theme.muted
        } else {
            theme.text
        },
        false,
    );
    draw_button(surface, "RUN", LOOKUP_SEARCH_BUTTON, theme, true);

    if let Some(expr) = input.strip_prefix('=') {
        let trimmed = expr.trim();
        surface.draw_text(
            "Calculator & Converter (=)",
            20,
            92,
            380,
            theme.accent,
            true,
        );
        let preview = if trimmed.is_empty() {
            "Examples: =200+10%, =1250*15%, =2^10, =100 km to mi".to_owned()
        } else if let Some(conv) = convert_text_query(trimmed) {
            conv
        } else {
            match evaluate_expression(trimmed) {
                Ok(val) => format!("= {}", format_calc_result(val)),
                Err(err) => err,
            }
        };
        surface.fill_rounded_rect(20, 118, 456, 68, 10.0, theme.background);
        surface.draw_text(&truncate_text(&preview, 54), 32, 140, 432, theme.text, true);
        surface.draw_text(
            "Press Enter to copy result & open Calculator.",
            20,
            198,
            456,
            theme.muted,
            false,
        );
        return;
    }

    if let Some(app_q) = input.strip_prefix('>') {
        surface.draw_text(
            "Apps & Settings Launcher (>)",
            20,
            92,
            380,
            theme.accent,
            true,
        );
        let matches = search_targets(launch_index(), app_q, 4);
        if matches.is_empty() {
            surface.draw_text(
                "No Start Menu app or setting matched.",
                20,
                122,
                456,
                theme.muted,
                false,
            );
        } else {
            for (idx, item) in matches.iter().enumerate() {
                let ry = 114 + idx as i32 * 26;
                draw_button(
                    surface,
                    &truncate_text(&format!("[{}] {}", item.kind_badge, item.title), 38),
                    ButtonRect::new(20, ry, 326, 22),
                    theme,
                    idx == 0,
                );
                draw_button(
                    surface,
                    "PIN",
                    ButtonRect::new(352, ry, 124, 22),
                    theme,
                    false,
                );
            }
            surface.draw_text(
                "Enter launches top match · PIN adds to File Shelf",
                20,
                228,
                456,
                theme.muted,
                false,
            );
        }
        return;
    }

    let snap = LOOKUP.get().map(LookupClient::snapshot).unwrap_or_default();
    match snap.status {
        LookupStatus::Idle => {
            surface.draw_text(
                "Recent Lookups (Memory Only)",
                20,
                92,
                320,
                theme.muted,
                true,
            );
            draw_button(surface, strings.clear, LOOKUP_CLEAR_BUTTON, theme, false);
            if snap.recent.is_empty() {
                surface.draw_text(
                    "Type word (Dict/Wiki), =math, >app, or @city London.",
                    20,
                    128,
                    456,
                    theme.text,
                    false,
                );
            } else {
                for (idx, item) in snap.recent.iter().enumerate() {
                    let row_y = 114 + idx as i32 * 22;
                    draw_button(
                        surface,
                        &truncate_text(
                            &format!("{} ({}) - {}", item.title, item.source, item.definition),
                            58,
                        ),
                        ButtonRect::new(20, row_y, 456, 20),
                        theme,
                        false,
                    );
                }
            }
        }
        LookupStatus::Loading => {
            surface.draw_text(
                &format!("Searching for \"{}\"...", snap.query),
                20,
                118,
                456,
                theme.text,
                false,
            );
        }
        LookupStatus::Found => {
            surface.draw_text(
                &truncate_text(&format!("{} [{}]", snap.title, snap.source), 48),
                20,
                94,
                456,
                theme.accent,
                true,
            );
            if !snap.subtitle.is_empty() {
                surface.draw_text(
                    &truncate_text(&snap.subtitle, 58),
                    20,
                    114,
                    456,
                    theme.muted,
                    false,
                );
            }
            surface.fill_rounded_rect(20, 138, 456, 84, 8.0, theme.background);
            let chars: Vec<char> = snap.definition.chars().collect();
            let line1: String = chars.iter().take(62).collect();
            let line2: String = chars.iter().skip(62).take(62).collect();
            let line3: String = chars.iter().skip(124).take(62).collect();
            surface.draw_text(&line1, 28, 144, 440, theme.text, false);
            if !line2.is_empty() {
                surface.draw_text(&line2, 28, 165, 440, theme.text, false);
            }
            if !line3.is_empty() {
                surface.draw_text(&truncate_text(&line3, 58), 28, 186, 440, theme.text, false);
            }
            if !snap.example.is_empty() {
                surface.draw_text(
                    &truncate_text(&format!("Ex: {}", snap.example), 62),
                    20,
                    232,
                    456,
                    theme.muted,
                    false,
                );
            }
        }
        LookupStatus::NotFound => {
            surface.draw_text(
                &format!("No dictionary or Wikipedia match for \"{}\".", snap.query),
                20,
                118,
                456,
                theme.warning,
                false,
            );
        }
    }
}

fn paint_media_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    surface.fill_radial_glow(53.0, 125.0, 56.0, 48.0, theme.accent, 0.22);
    if let Some(art) = snaps.media.art.as_ref() {
        surface.draw_bgra_thumbnail(ThumbnailSpec {
            x: 20,
            y: 92,
            width: 66,
            height: 66,
            img_w: art.width,
            img_h: art.height,
            bgra_top_down: &art.bgra,
        });
        surface.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 10.0, 1.0, theme.border_rgb(), 0.55);
    } else {
        surface.fill_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, theme.card_rgb(), 0.92);
        surface.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, 1.0, theme.border_rgb(), 0.4);
        surface.fill_circle_alpha(53.0, 125.0, 18.0, theme.accent, 0.16);
        surface.draw_icon(VectorIcon::TabMedia, 53.0, 125.0, 22.0, theme.accent, 1.0);
    }

    let lyrics_view = MEDIA_LYRICS_VIEW.load(Ordering::SeqCst);
    draw_icon_pill(
        surface,
        if lyrics_view {
            VectorIcon::ChevronLeft
        } else {
            VectorIcon::Lyrics
        },
        MEDIA_LYR_BUTTON,
        theme,
        lyrics_view,
        false,
    );

    if lyrics_view {
        if settings.lyrics_enabled {
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                MEDIA_LYR_CLR_BUTTON,
                theme,
                false,
                false,
            );
            draw_button(surface, "-.1s", MEDIA_LYR_OFFSET_DEC, theme, false);
            draw_button(surface, "+.1s", MEDIA_LYR_OFFSET_INC, theme, false);
        }
        surface.draw_text(
            &media_title(&snaps.media, strings),
            96,
            120,
            380,
            theme.text,
            true,
        );
        let sub = if snaps.media.artist.is_empty() {
            "Live Lyrics".to_owned()
        } else {
            truncate_text(&snaps.media.artist, 46)
        };
        surface.draw_text(&sub, 96, 139, 380, theme.muted, false);
        if !settings.lyrics_enabled {
            surface.draw_text(
                "Live lyrics are off (privacy default).",
                96,
                162,
                380,
                theme.muted,
                false,
            );
            draw_button(
                surface,
                "ENABLE LYRICS",
                MEDIA_ENABLE_LYRICS_BUTTON,
                theme,
                true,
            );
        } else {
            surface.fill_rounded_rect_f(20.0, 162.0, 456.0, 54.0, 10.0, theme.card_rgb(), 0.55);
            let live_pos = interpolated_position_ms(&snaps.media, current_windows_ticks());
            match snaps.lyrics.status {
                LyricsStatus::Fetching => {
                    surface.draw_centered_text(
                        "Fetching synchronized lyrics...",
                        24,
                        174,
                        448,
                        28,
                        theme.muted,
                    );
                }
                LyricsStatus::NotFound | LyricsStatus::Idle | LyricsStatus::Disabled => {
                    surface.draw_centered_text(
                        "No synchronized lyrics found for this track.",
                        24,
                        174,
                        448,
                        28,
                        theme.muted,
                    );
                }
                LyricsStatus::Synced | LyricsStatus::Plain => {
                    let active_idx = lyrics::active_line_index(
                        &snaps.lyrics.lines,
                        live_pos,
                        settings.lyrics_offset_ms,
                    )
                    .unwrap_or(0);
                    let prev_txt = active_idx
                        .checked_sub(1)
                        .and_then(|i| snaps.lyrics.lines.get(i))
                        .map(|l| l.text.as_str())
                        .unwrap_or("");
                    let cur_txt = snaps
                        .lyrics
                        .lines
                        .get(active_idx)
                        .map(|l| l.text.as_str())
                        .unwrap_or("");
                    let next_txt = snaps
                        .lyrics
                        .lines
                        .get(active_idx + 1)
                        .map(|l| l.text.as_str())
                        .unwrap_or("");
                    surface.draw_caption_centered(
                        &truncate_text(prev_txt, 56),
                        24,
                        164,
                        448,
                        14,
                        theme.muted,
                    );
                    surface.draw_centered_text(
                        &truncate_text(cur_txt, 48),
                        24,
                        179,
                        448,
                        20,
                        theme.accent,
                    );
                    surface.draw_caption_centered(
                        &truncate_text(next_txt, 56),
                        24,
                        199,
                        448,
                        14,
                        theme.muted,
                    );
                }
            }
        }
        let prev_rect = ButtonRect::new(20, 222, 142, 36);
        let play_rect = ButtonRect::new(177, 222, 142, 36);
        let next_rect = ButtonRect::new(334, 222, 142, 36);
        draw_button(surface, "", prev_rect, theme, false);
        surface.draw_icon(VectorIcon::Prev, 91.0, 240.0, 12.0, theme.text, 1.0);
        draw_button(
            surface,
            "",
            play_rect,
            theme,
            snaps.media.playback == PlaybackState::Playing,
        );
        let play_fg = if snaps.media.playback == PlaybackState::Playing {
            theme::Theme::contrast_fg(theme.accent)
        } else {
            theme.text
        };
        let play_icon = if snaps.media.playback == PlaybackState::Playing {
            VectorIcon::Pause
        } else {
            VectorIcon::Play
        };
        surface.draw_icon(play_icon, 248.0, 240.0, 13.0, play_fg, 1.0);
        draw_button(surface, "", next_rect, theme, false);
        surface.draw_icon(VectorIcon::Next, 405.0, 240.0, 12.0, theme.text, 1.0);
        return;
    }

    draw_button(
        surface,
        "AUTO",
        ButtonRect::new(96, 92, 56, 26),
        theme,
        snaps.media.sources.len() <= 1,
    );
    for (idx, src) in snaps.media.sources.iter().take(2).enumerate() {
        let bx = 158 + idx as i32 * 96;
        draw_button(
            surface,
            &truncate_text(&src.label, 10),
            ButtonRect::new(bx, 92, 90, 26),
            theme,
            src.aumid == snaps.media.source_id && snaps.media.sources.len() > 1,
        );
    }
    draw_icon_pill(
        surface,
        VectorIcon::Shuffle,
        MEDIA_SHUFFLE_BUTTON,
        theme,
        snaps.media.shuffle == Some(true),
        false,
    );
    let rpt_active = matches!(
        snaps.media.repeat_mode,
        Some(RepeatMode::Track | RepeatMode::List)
    );
    draw_icon_pill(
        surface,
        VectorIcon::Repeat,
        MEDIA_REPEAT_BUTTON,
        theme,
        rpt_active,
        false,
    );
    if snaps.media.repeat_mode == Some(RepeatMode::Track) {
        surface.fill_circle(428.0, 98.0, 3.0, theme::Theme::contrast_fg(theme.accent));
    }

    let playback = match snaps.media.playback {
        PlaybackState::Playing => "Playing",
        PlaybackState::Paused => "Paused",
        PlaybackState::Stopped => "Stopped",
        PlaybackState::Unknown => strings.now_playing,
    };
    let subtitle = if snaps.media.artist.is_empty() {
        playback.to_owned()
    } else {
        format!("{playback} · {}", snaps.media.artist)
    };
    surface.draw_text(
        &media_title(&snaps.media, strings),
        96,
        122,
        380,
        theme.text,
        true,
    );
    surface.draw_text(
        &truncate_text(&subtitle, 46),
        96,
        140,
        380,
        theme.muted,
        false,
    );

    let live_pos = interpolated_position_ms(&snaps.media, current_windows_ticks());
    let frac = timeline_fraction(live_pos, snaps.media.duration_ms);
    surface.fill_rounded_rect_f(20.0, 166.0, 456.0, 5.0, 2.5, theme.card_rgb(), 0.95);
    let fill_w = 456.0 * frac;
    if fill_w > 0.5 {
        surface.fill_rounded_rect_f(20.0, 166.0, fill_w.max(5.0), 5.0, 2.5, theme.accent, 1.0);
    }
    if snaps.media.duration_ms > 0 {
        let kx = 20.0 + fill_w;
        surface.fill_circle_alpha(kx, 168.5, 8.5, theme.accent, 0.28);
        surface.fill_circle(kx, 168.5, 4.5, theme.text);
    }

    surface.draw_caption(&format_duration_ms(live_pos), 20, 177, 56, theme.muted);
    surface.draw_caption(
        &format_duration_ms(snaps.media.duration_ms),
        426,
        177,
        52,
        theme.muted,
    );
    paint_spectrum(
        surface,
        settings.spectrum_style,
        &snaps.spectrum,
        ButtonRect::new(84, 177, 328, 20),
        theme,
    );

    let prev_rect = ButtonRect::new(20, 206, 142, 42);
    let play_rect = ButtonRect::new(177, 206, 142, 42);
    let next_rect = ButtonRect::new(334, 206, 142, 42);
    draw_button(surface, "", prev_rect, theme, false);
    surface.draw_icon(VectorIcon::Prev, 91.0, 227.0, 14.0, theme.text, 1.0);
    draw_button(surface, "", play_rect, theme, true);
    let play_fg = theme::Theme::contrast_fg(theme.accent);
    let play_icon = match snaps.media.playback {
        PlaybackState::Playing => VectorIcon::Pause,
        _ => VectorIcon::Play,
    };
    surface.draw_icon(play_icon, 248.0, 227.0, 15.0, play_fg, 1.0);
    draw_button(surface, "", next_rect, theme, false);
    surface.draw_icon(VectorIcon::Next, 405.0, 227.0, 14.0, theme.text, 1.0);

    if !settings.onboarding_completed {
        surface.draw_text(strings.onboarding_msg, 20, 266, 380, theme.muted, false);
        draw_button(
            surface,
            strings.got_it,
            ONBOARDING_GOT_IT_BUTTON,
            theme,
            true,
        );
    } else {
        let src_name = if snaps.media.source_label.is_empty() {
            "Auto"
        } else {
            &snaps.media.source_label
        };
        let footer = format!(
            "{}  ·  Spectrum: {}  ·  {}",
            src_name,
            settings.spectrum_style.label(),
            settings.theme.effect.label()
        );
        surface.draw_caption(&footer, 20, 268, 456, theme.muted);
    }
}

fn paint_plan_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let now = calendar::current_local_datetime();
    let total_months =
        now.year * 12 + (now.month as i32 - 1) + CALENDAR_OFFSET_MONTHS.load(Ordering::SeqCst);
    let view_year = total_months.div_euclid(12);
    let view_month = (total_months.rem_euclid(12) + 1) as u8;
    let tasks_text = cached_tasks_text();
    let task_days = calendar::open_task_days_in_month(&tasks_text, view_year, view_month);
    let grid = calendar::month_grid(
        view_year,
        view_month,
        (now.year, now.month, now.day),
        settings.first_day_monday,
        &task_days,
    );

    surface.fill_rounded_rect_f(16.0, 88.0, 216.0, 198.0, 12.0, theme.card_rgb(), 0.55);
    draw_icon_pill(
        surface,
        VectorIcon::ChevronLeft,
        CAL_PREV_BUTTON,
        theme,
        false,
        false,
    );
    surface.draw_centered_text(
        &format!("{} {}", calendar::month_full_name(view_month), view_year),
        52,
        92,
        142,
        22,
        theme.text,
    );
    draw_icon_pill(
        surface,
        VectorIcon::ChevronRight,
        CAL_NEXT_BUTTON,
        theme,
        false,
        false,
    );

    for (col, label) in calendar::weekday_headers(settings.first_day_monday)
        .iter()
        .enumerate()
    {
        surface.draw_caption_centered(label, 20 + col as i32 * 29, 122, 28, 16, theme.muted);
    }
    for (idx, cell) in grid.iter().enumerate() {
        let col = (idx % 7) as i32;
        let row = (idx / 7) as i32;
        let cx = 20 + col * 29;
        let cy = 142 + row * 23;
        if cell.is_today {
            surface.fill_rounded_rect(cx, cy, 26, 20, 6.0, theme.accent);
        } else if cell.has_task {
            surface.draw_rounded_rect(RectStrokeSpec {
                x: cx,
                y: cy,
                width: 26,
                height: 20,
                radius: 6.0,
                stroke_width: 1.5,
                rgb: theme.accent,
            });
        }
        let fg = if cell.is_today {
            theme::Theme::contrast_fg(theme.accent)
        } else if cell.in_month {
            theme.text
        } else {
            theme.muted
        };
        surface.draw_centered_text(&cell.day.to_string(), cx, cy, 26, 20, fg);
    }

    surface.fill_rounded_rect_f(240.0, 88.0, 236.0, 76.0, 12.0, theme.card_rgb(), 0.55);
    surface.draw_icon(
        VectorIcon::ModeWeather,
        255.0,
        104.0,
        11.0,
        theme.accent,
        1.0,
    );
    surface.draw_text(strings.weather_label, 269, 94, 160, theme.accent, true);
    draw_button(
        surface,
        if settings.weather_fahrenheit {
            "F"
        } else {
            "C"
        },
        PLAN_WEATHER_UNIT_BUTTON,
        theme,
        false,
    );
    if !settings.weather_enabled {
        surface.draw_caption("Weather off (opt-in)", 248, 114, 220, theme.muted);
        draw_button(
            surface,
            "ENABLE WEATHER",
            PLAN_WEATHER_TOGGLE_BUTTON,
            theme,
            true,
        );
    } else {
        let status_line = match snaps.weather.status {
            WeatherStatus::Ready => format!(
                "{} · {}",
                weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit),
                snaps.weather.condition
            ),
            WeatherStatus::Loading => "Updating weather...".to_owned(),
            WeatherStatus::NeedsCity => "Pick a city below".to_owned(),
            WeatherStatus::Unavailable | WeatherStatus::Disabled => {
                "Weather unavailable".to_owned()
            }
        };
        surface.draw_caption(&truncate_text(&status_line, 30), 248, 114, 220, theme.text);
        let city_lbl = if settings.weather_city.trim().is_empty() {
            "SET CITY".to_owned()
        } else {
            truncate_text(&settings.weather_city, 16)
        };
        draw_button(surface, &city_lbl, PLAN_WEATHER_CITY_BUTTON, theme, false);
        draw_icon_pill(
            surface,
            VectorIcon::Refresh,
            PLAN_WEATHER_REFRESH_BUTTON,
            theme,
            false,
            false,
        );
    }

    surface.fill_rounded_rect_f(240.0, 170.0, 236.0, 116.0, 12.0, theme.card_rgb(), 0.55);
    let (open_cnt, done_cnt) = calendar::open_and_done_task_counts(&tasks_text);
    surface.draw_text(
        &format!("Tasks · {open_cnt} open · {done_cnt} done"),
        248,
        172,
        220,
        theme.accent,
        true,
    );
    let rows = tasks::parse_checklist_rows(&tasks_text, 3);
    if rows.is_empty() {
        surface.draw_caption("No checklist items yet.", 248, 198, 220, theme.muted);
    } else {
        for (idx, row) in rows.iter().enumerate() {
            let ry = 190 + idx as i32 * 19;
            if row.done {
                surface.fill_rounded_rect(248, ry + 2, 13, 13, 4.0, theme.accent);
                surface.draw_icon(
                    VectorIcon::Check,
                    254.5,
                    ry as f32 + 8.5,
                    8.0,
                    theme::Theme::contrast_fg(theme.accent),
                    1.0,
                );
            } else {
                surface.draw_rounded_rect(RectStrokeSpec {
                    x: 248,
                    y: ry + 2,
                    width: 13,
                    height: 13,
                    radius: 4.0,
                    stroke_width: 1.3,
                    rgb: theme.border_rgb(),
                });
            }
            let fg = if row.done { theme.muted } else { theme.text };
            surface.draw_caption(&truncate_text(&row.label, 28), 266, ry + 1, 202, fg);
        }
    }
    let add_lbl = if PLAN_ADD_ACTIVE.load(Ordering::SeqCst) {
        let q = PLAN_ADD_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if q.is_empty() {
            "TYPE + ENTER".to_owned()
        } else {
            format!("+ {q}_")
        }
    } else {
        "+ Quick Task".to_owned()
    };
    draw_button(
        surface,
        &truncate_text(&add_lbl, 18),
        PLAN_ADD_TASK_BUTTON,
        theme,
        PLAN_ADD_ACTIVE.load(Ordering::SeqCst),
    );
    draw_icon_pill(
        surface,
        VectorIcon::EditNote,
        PLAN_NOTES_BUTTON,
        theme,
        false,
        false,
    );
}

fn render_qr_matrix(
    surface: &mut DrawSurface<'_>,
    qr: &qr::QrMatrix,
    ox: i32,
    oy: i32,
    target_px: i32,
) {
    let total_mods = (qr.size + 4) as i32;
    let cell = (target_px / total_mods).max(2);
    let box_px = total_mods * cell;
    surface.fill_rect(ox, oy, box_px, box_px, 0xFFFFFF);
    for my in 0..qr.size {
        for mx in 0..qr.size {
            if qr.get(mx, my) {
                surface.fill_rect(
                    ox + (mx as i32 + 2) * cell,
                    oy + (my as i32 + 2) * cell,
                    cell,
                    cell,
                    0x000000,
                );
            }
        }
    }
}

struct SparklineSpec {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    color: u32,
    bg: u32,
}

fn render_sparkline(surface: &mut DrawSurface<'_>, samples: &[u8], spec: SparklineSpec) {
    surface.fill_rounded_rect(spec.x, spec.y, spec.w, spec.h, 6.0, spec.bg);
    if samples.len() < 2 {
        return;
    }
    let pad_x = 6.0;
    let pad_y = 4.0;
    let span_x = (spec.w as f32 - pad_x * 2.0).max(4.0);
    let span_y = (spec.h as f32 - pad_y * 2.0).max(4.0);
    let denom = (samples.len() - 1) as f32;
    for idx in 0..(samples.len() - 1) {
        let x1 = spec.x as f32 + pad_x + span_x * (idx as f32 / denom);
        let y1 = spec.y as f32 + spec.h as f32 - pad_y - span_y * (samples[idx] as f32 / 100.0);
        let x2 = spec.x as f32 + pad_x + span_x * ((idx + 1) as f32 / denom);
        let y2 = spec.y as f32 + spec.h as f32 - pad_y - span_y * (samples[idx + 1] as f32 / 100.0);
        surface.draw_line(LineSpec {
            x1,
            y1,
            x2,
            y2,
            stroke_width: 1.5,
            rgb: spec.color,
        });
    }
}

fn paint_tools_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    _strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let page = TOOL_PAGE.load(Ordering::SeqCst);
    for (icon, bx, idx) in [
        (VectorIcon::CalcIcon, 20, TOOL_CALC),
        (VectorIcon::SwapUnits, 113, TOOL_CONV),
        (VectorIcon::ColorPicker, 206, TOOL_COLOR),
        (VectorIcon::CameraShot, 299, TOOL_SHOT_OCR),
        (VectorIcon::QrCode, 392, TOOL_QR),
    ] {
        draw_icon_pill(
            surface,
            icon,
            ButtonRect::new(bx, 92, 84, 30),
            theme,
            page == idx,
            false,
        );
    }

    match page {
        TOOL_CALC => {
            let calc = CALC_STATE
                .get_or_init(|| Mutex::new(CalcState::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let typing = CALC_TYPING.load(Ordering::SeqCst);
            surface.fill_rounded_rect(20, 130, 368, 30, 8.0, theme.background);
            if typing {
                surface.draw_rounded_rect(RectStrokeSpec {
                    x: 20,
                    y: 130,
                    width: 368,
                    height: 30,
                    radius: 8.0,
                    stroke_width: 1.5,
                    rgb: theme.accent,
                });
            }
            let input_txt = if calc.input.is_empty() {
                if typing {
                    "_".to_owned()
                } else {
                    "Click to type expression (e.g. 1250*15%)".to_owned()
                }
            } else if typing {
                format!("{}_", calc.input)
            } else {
                calc.input.clone()
            };
            surface.draw_text(
                &truncate_text(&input_txt, 44),
                28,
                136,
                352,
                if calc.input.is_empty() {
                    theme.muted
                } else {
                    theme.text
                },
                false,
            );
            draw_button(surface, "=", ButtonRect::new(396, 130, 80, 30), theme, true);

            draw_button(
                surface,
                "200+10%",
                ButtonRect::new(20, 166, 116, 30),
                theme,
                false,
            );
            draw_button(
                surface,
                "1250*15%",
                ButtonRect::new(144, 166, 116, 30),
                theme,
                false,
            );
            draw_button(
                surface,
                "2^10",
                ButtonRect::new(268, 166, 116, 30),
                theme,
                false,
            );
            let res_lbl = if calc.output.is_empty() {
                "RESULT".to_owned()
            } else {
                truncate_text(&calc.output, 10)
            };
            draw_button(
                surface,
                &res_lbl,
                ButtonRect::new(396, 166, 80, 30),
                theme,
                !calc.output.is_empty(),
            );

            for (idx, entry) in calc.history.iter().take(4).enumerate() {
                let ry = 204 + idx as i32 * 19;
                surface.fill_rounded_rect_f(
                    20.0,
                    ry as f32,
                    456.0,
                    17.0,
                    5.0,
                    theme.card_rgb(),
                    0.48,
                );
                surface.draw_caption(
                    &truncate_text(&format!("{} = {}", entry.expr, entry.result), 56),
                    28,
                    ry + 1,
                    440,
                    theme.text,
                );
            }
        }
        TOOL_CONV => {
            let cat_idx =
                (CONV_CATEGORY.load(Ordering::SeqCst) as usize) % ConverterCategory::ALL.len();
            let category = ConverterCategory::ALL[cat_idx];
            let values = [1.0, 10.0, 25.0, 100.0, 1000.0];
            let v_idx = (CONV_VALUE_IDX.load(Ordering::SeqCst) as usize).min(values.len() - 1);
            let val = values[v_idx];

            draw_button(
                surface,
                category.label(),
                ButtonRect::new(20, 130, 156, 28),
                theme,
                true,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Minus,
                ButtonRect::new(184, 130, 90, 28),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Plus,
                ButtonRect::new(282, 130, 90, 28),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Reset,
                ButtonRect::new(380, 130, 96, 28),
                theme,
                false,
                false,
            );

            let rows = converter_rows(category, val);
            for (idx, row) in rows.iter().take(4).enumerate() {
                let ry = 166 + idx as i32 * 30;
                surface.fill_rounded_rect_f(
                    20.0,
                    ry as f32,
                    456.0,
                    25.0,
                    7.0,
                    theme.card_rgb(),
                    0.65,
                );
                surface.draw_text(
                    &truncate_text(&row.title, 36),
                    28,
                    ry + 4,
                    264,
                    theme.text,
                    true,
                );
                surface.draw_caption(
                    &truncate_text(&row.subtitle, 24),
                    298,
                    ry + 5,
                    168,
                    theme.muted,
                );
            }
        }
        TOOL_COLOR => {
            draw_button(
                surface,
                "PICK SCREEN COLOR",
                ButtonRect::new(20, 132, 206, 30),
                theme,
                true,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY HEX",
                ButtonRect::new(236, 132, 114, 30),
                theme,
                false,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY RGB",
                ButtonRect::new(360, 132, 116, 30),
                theme,
                false,
            );
            let picked = LAST_COLOR_PICK
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(c) = picked {
                let rgb = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
                surface.fill_rounded_rect(20, 174, 96, 96, 14.0, rgb);
                surface.draw_text(&c.hex, 132, 176, 260, theme.accent, true);
                surface.draw_text(&c.rgb_css, 132, 200, 330, theme.text, false);
                surface.draw_text(&c.hsl_css, 132, 222, 330, theme.muted, false);
                surface.draw_text(
                    &format!("WCAG: {}  ·  {}", c.contrast_white, c.contrast_black),
                    132,
                    246,
                    330,
                    theme.text,
                    false,
                );
            } else {
                surface.fill_rounded_rect_f(20.0, 174.0, 456.0, 96.0, 12.0, theme.card_rgb(), 0.52);
                surface.draw_icon(
                    VectorIcon::ColorPicker,
                    248.0,
                    206.0,
                    18.0,
                    theme.accent,
                    0.9,
                );
                surface.draw_centered_text(
                    "Arrow keys nudge 1px · Click picks & copies #HEX",
                    28,
                    228,
                    440,
                    24,
                    theme.muted,
                );
            }
        }
        TOOL_SHOT_OCR => {
            draw_button(
                surface,
                "REGION SCREENSHOT",
                ButtonRect::new(20, 132, 222, 32),
                theme,
                true,
            );
            draw_button(
                surface,
                "REGION OCR TEXT",
                ButtonRect::new(254, 132, 222, 32),
                theme,
                true,
            );
            let ocr_txt = LAST_OCR_TEXT
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let shot_msg = LAST_SHOT_MSG
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            surface.draw_text(
                "Capture & Offline Windows OCR",
                20,
                175,
                320,
                theme.accent,
                true,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY OCR",
                ButtonRect::new(362, 172, 114, 26),
                theme,
                false,
            );
            surface.fill_rounded_rect_f(20.0, 204.0, 456.0, 80.0, 10.0, theme.card_rgb(), 0.62);
            let body = if !ocr_txt.is_empty() {
                ocr_txt
            } else if !shot_msg.is_empty() {
                shot_msg
            } else {
                "Screenshots save to Pictures\\SuperiorIsland + Clipboard + File Shelf.".to_owned()
            };
            surface.draw_text(&truncate_text(&body, 108), 28, 214, 440, theme.text, false);
        }
        TOOL_QR => {
            let use_url = QR_USE_CUSTOM.load(Ordering::SeqCst);
            let payload = if !use_url && let Some(clip) = snaps.clipboard.items.first() {
                clip.clone()
            } else if snaps.lan_drop.active {
                snaps.lan_drop.url.clone()
            } else {
                "https://github.com/Aaradhy-singh/SuperiorIsland".to_owned()
            };
            draw_button(
                surface,
                if use_url {
                    "SOURCE: LAN / REPO"
                } else {
                    "SOURCE: CLIPBOARD"
                },
                ButtonRect::new(20, 132, 216, 30),
                theme,
                true,
            );
            surface.draw_text("Offline ISO 18004 QR", 20, 172, 280, theme.accent, true);
            surface.draw_text(
                &truncate_text(&payload, 72),
                20,
                194,
                286,
                theme.text,
                false,
            );
            surface.draw_caption("Up to 134 bytes encoded locally", 20, 244, 280, theme.muted);
            if let Some(matrix) = qr::encode_qr(payload.as_bytes()) {
                render_qr_matrix(surface, &matrix, 326, 130, 146);
            } else {
                surface.draw_text("Text > 134 B", 340, 180, 120, theme.warning, false);
            }
        }
        _ => {}
    }
}

fn short_swatch_label(name: &str) -> &'static str {
    match name {
        "liquid" => "Liquid",
        "obsidian" => "Obsidn",
        "aurora" => "Aurora",
        "cyber" => "Cyber",
        "nebula" => "Nebula",
        "prism" => "Prism",
        "frosted" => "Frost",
        "ocean" => "Abyss",
        "emerald" => "Emrld",
        "sunset" => "Sunset",
        "crimson" => "Crimsn",
        "violet" => "Violet",
        "sakura" => "Sakura",
        "amber" => "Gold",
        "carbon" => "Carbon",
        "nord" => "Nord",
        "catppuccin" => "Mocha",
        "porcelain" => "Porcln",
        _ => "Custom",
    }
}

fn paint_settings_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let page = STYLE_PAGE.load(Ordering::SeqCst);
    draw_button(
        surface,
        strings.colors,
        STYLE_COLORS_BUTTON,
        theme,
        page == STYLE_PAGE_COLORS,
    );
    draw_button(
        surface,
        strings.options,
        STYLE_OPTIONS_BUTTON,
        theme,
        page == STYLE_PAGE_OPTIONS,
    );
    draw_button(
        surface,
        strings.prefs,
        STYLE_PREFS_BUTTON,
        theme,
        page == STYLE_PAGE_PREFS,
    );
    draw_button(
        surface,
        "SHELL",
        STYLE_SHELL_BUTTON,
        theme,
        page == STYLE_PAGE_SHELL,
    );

    if page == STYLE_PAGE_COLORS {
        for (index, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
            let column = (index % 6) as i32;
            let row = (index / 6) as i32;
            let x = 20 + column * 77;
            let y = 128 + row * 36;
            let rect = ButtonRect::new(x, y, 72, 30);
            let selected = settings.theme.preset_name() == Some(*name);
            let hovered = is_cursor_hovering(rect);
            let swatch = theme::Theme::named(name).unwrap_or_default();
            let card_fill = if selected {
                theme::Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.28)
            } else if hovered {
                theme::Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.16)
            } else {
                theme.card_rgb()
            };
            surface.fill_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                card_fill,
                0.92,
            );
            surface.draw_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                if selected { 1.5 } else { 1.0 },
                if selected || hovered {
                    theme.accent
                } else {
                    theme.border_rgb()
                },
                if selected {
                    0.95
                } else if hovered {
                    0.65
                } else {
                    0.38
                },
            );
            surface.fill_circle_alpha(x as f32 + 11.5, y as f32 + 15.0, 6.2, swatch.surface, 0.96);
            surface.fill_circle(x as f32 + 11.5, y as f32 + 15.0, 3.8, swatch.accent);
            surface.fill_circle(x as f32 + 14.0, y as f32 + 12.2, 1.5, swatch.secondary);
            surface.draw_caption_centered(
                short_swatch_label(name),
                x + 19,
                y + 6,
                50,
                18,
                theme.text,
            );
        }
        draw_button(
            surface,
            &format!("ACCENT: {}", settings.accent_mode.label()),
            STYLE_ACCENT_MODE_BUTTON,
            theme,
            settings.accent_mode != AccentMode::Theme,
        );
        draw_button(
            surface,
            "CUSTOM",
            STYLE_CUSTOM_ACCENT_BUTTON,
            theme,
            settings.theme.preset_name().is_none(),
        );
        draw_button(
            surface,
            &format!("MAT: {}", settings.backdrop_material.label()),
            STYLE_BACKDROP_BUTTON,
            theme,
            settings.backdrop_material != BackdropMaterial::None,
        );
        draw_button(
            surface,
            &format!("ANIM: {}", settings.animation_style.label()),
            STYLE_ANIM_BUTTON,
            theme,
            true,
        );
    } else if page == STYLE_PAGE_OPTIONS {
        draw_button(
            surface,
            if settings.fullscreen_hidden {
                "FULLSCREEN HIDE: ON"
            } else {
                "FULLSCREEN HIDE: OFF"
            },
            STYLE_FULLSCREEN_BUTTON,
            theme,
            settings.fullscreen_hidden,
        );
        draw_button(
            surface,
            &format!("SHAPE: {}", settings.shape.label()),
            STYLE_SHAPE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.start_with_windows {
                "STARTUP: ON"
            } else {
                "STARTUP: OFF"
            },
            STYLE_STARTUP_BUTTON,
            theme,
            settings.start_with_windows,
        );
        draw_button(
            surface,
            if settings.timer_alerts_enabled {
                "TIMER SOUND: ON"
            } else {
                "TIMER SOUND: OFF"
            },
            STYLE_SOUND_BUTTON,
            theme,
            settings.timer_alerts_enabled,
        );
        draw_button(
            surface,
            &format!("SPECTRUM: {}", settings.spectrum_style.label()),
            STYLE_SPECTRUM_BUTTON,
            theme,
            settings.spectrum_style != SpectrumStyle::Off,
        );
        draw_button(
            surface,
            if settings.game_overlay_enabled {
                "TELEMETRY HUD: ON"
            } else {
                "TELEMETRY HUD: OFF"
            },
            STYLE_GAME_HUD_BUTTON,
            theme,
            settings.game_overlay_enabled,
        );
        draw_button(
            surface,
            if settings.lyrics_enabled {
                "LYRICS: ON (LRCLIB)"
            } else {
                "LYRICS: OFF"
            },
            STYLE_LYRICS_BUTTON,
            theme,
            settings.lyrics_enabled,
        );
        draw_button(
            surface,
            if settings.weather_enabled {
                "WEATHER: ON"
            } else {
                "WEATHER: OFF"
            },
            STYLE_WEATHER_BUTTON,
            theme,
            settings.weather_enabled,
        );
    } else if page == STYLE_PAGE_PREFS {
        draw_button(
            surface,
            if settings.reduced_motion {
                "REDUCED MOTION: ON"
            } else {
                "REDUCED MOTION: OFF"
            },
            PREFS_MOTION_BUTTON,
            theme,
            settings.reduced_motion,
        );
        draw_button(
            surface,
            if settings.click_through_collapsed {
                "CLICK-THROUGH: ON"
            } else {
                "CLICK-THROUGH: OFF"
            },
            PREFS_CLICK_THROUGH_BUTTON,
            theme,
            settings.click_through_collapsed,
        );
        draw_button(
            surface,
            settings.follow_mode.label(),
            PREFS_FOLLOW_BUTTON,
            theme,
            settings.follow_mode == MonitorFollowMode::MouseCursor,
        );
        draw_button(
            surface,
            settings.language.label(),
            PREFS_LANG_BUTTON,
            theme,
            false,
        );
        draw_button(
            surface,
            if settings.notifications_enabled {
                "NOTIF LISTENER: ON"
            } else {
                "NOTIF LISTENER: OFF"
            },
            PREFS_NOTIF_BUTTON,
            theme,
            settings.notifications_enabled,
        );
        draw_button(
            surface,
            if settings.shelf_persist {
                "SHELF SAVE: ON"
            } else {
                "SHELF SAVE: OFF"
            },
            PREFS_SHELF_PERSIST_BUTTON,
            theme,
            settings.shelf_persist,
        );
        draw_button(surface, "SHIFT <", PREFS_OFFSET_LEFT_BUTTON, theme, false);
        draw_button(surface, "SHIFT >", PREFS_OFFSET_RIGHT_BUTTON, theme, false);
        draw_button(
            surface,
            if settings.first_day_monday {
                "CAL: MON"
            } else {
                "CAL: SUN"
            },
            PREFS_WEEKDAY_BUTTON,
            theme,
            settings.first_day_monday,
        );
        draw_button(
            surface,
            if settings.clock_24h {
                "CLK: 24H"
            } else {
                "CLK: 12H"
            },
            PREFS_CLOCK_24H_BUTTON,
            theme,
            settings.clock_24h,
        );
    } else {
        for (i, pct) in SCALE_PRESETS.iter().enumerate() {
            draw_button(
                surface,
                &format!("{pct}%"),
                ButtonRect::new(20 + i as i32 * 78, 130, 74, 26),
                theme,
                settings.scale_percent == *pct,
            );
        }
        draw_button(
            surface,
            &format!("TOP GAP: {}PX", settings.effective_top_gap_dip()),
            SHELL_TOP_GAP_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            settings.edge.label(),
            SHELL_EDGE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.hover_open {
                "HOVER: ON"
            } else {
                "HOVER: OFF"
            },
            SHELL_HOVER_BUTTON,
            theme,
            settings.hover_open,
        );
        draw_button(
            surface,
            if settings.slim_on_maximized {
                "SLIM MAX: ON"
            } else {
                "SLIM MAX: OFF"
            },
            SHELL_SLIM_MAX_BUTTON,
            theme,
            settings.slim_on_maximized,
        );
        draw_button(
            surface,
            &format!("PILL: {}", effective_pill_mode(settings).label()),
            SHELL_PILL_MODE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.agents_enabled {
                "AI AGENTS: ON"
            } else {
                "AI AGENTS: OFF"
            },
            SHELL_AGENTS_BUTTON,
            theme,
            settings.agents_enabled,
        );
        draw_button(
            surface,
            if settings.focus_mode {
                "FOCUS: ON"
            } else {
                "FOCUS: OFF"
            },
            SHELL_FOCUS_BUTTON,
            theme,
            settings.focus_mode,
        );
        draw_button(surface, "HIDE PILL", SHELL_HIDE_NOW_BUTTON, theme, false);
        draw_icon_label_pill(
            surface,
            VectorIcon::Startup,
            "RM STARTUP",
            SHELL_REMOVE_STARTUP_BUTTON,
            theme,
            false,
        );
        draw_icon_label_pill(
            surface,
            VectorIcon::PowerExit,
            "QUIT APP",
            SHELL_QUIT_NOW_BUTTON,
            theme,
            true,
        );
    }

    if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption("Could not save settings.", 20, 279, 456, theme.warning);
    } else if page == STYLE_PAGE_OPTIONS && STARTUP_SETTING_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption(
            "Could not update startup entry.",
            20,
            279,
            456,
            theme.warning,
        );
    }
}

fn pill_mode_icon(mode: CollapsedPillMode) -> VectorIcon {
    match mode {
        CollapsedPillMode::ClockMedia => VectorIcon::ModeClock,
        CollapsedPillMode::Telemetry => VectorIcon::ModeCpu,
        CollapsedPillMode::NetSpeed => VectorIcon::ModeNet,
        CollapsedPillMode::Weather => VectorIcon::ModeWeather,
        CollapsedPillMode::Battery => VectorIcon::ModeBattery,
    }
}

fn hovered_tooltip_text(
    settings: &Settings,
    _snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
) -> Option<String> {
    let (hx, hy) = HOVER_POS
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| *g))?;

    if HEADER_THEME_BUTTON.contains(hx, hy) {
        let name = settings
            .theme
            .preset_name()
            .map(theme::Theme::display_label)
            .unwrap_or("Custom");
        return Some(format!("Theme · {name}"));
    }
    if HEADER_PILL_MODE_BUTTON.contains(hx, hy) {
        return Some(format!(
            "Collapsed · {}",
            effective_pill_mode(settings).label()
        ));
    }
    if HEADER_GAP_BUTTON.contains(hx, hy) {
        return Some(format!(
            "Top Spacing · {}px",
            settings.effective_top_gap_dip()
        ));
    }
    if HEADER_SIZE_BUTTON.contains(hx, hy) {
        return Some(format!("Overlay Scale · {}%", settings.scale_percent));
    }
    if PIN_BUTTON.contains(hx, hy) {
        return Some(
            if PINNED_EXPANDED.load(Ordering::SeqCst) {
                "Unpin Panel"
            } else {
                "Pin Panel Open"
            }
            .to_owned(),
        );
    }
    if HIDE_BUTTON.contains(hx, hy) {
        return Some("Collapse Pill".to_owned());
    }
    if QUIT_BUTTON.contains(hx, hy) {
        return Some("Quit SuperiorIsland".to_owned());
    }

    if let Some(tab) = tab_at(hx, hy) {
        let label = match tab {
            TAB_MEDIA => "Media & Lyrics",
            TAB_VOLUME => "Volume, Display & Controls",
            TAB_CLIPBOARD => "Clipboard History",
            TAB_TIMER => "Countdown, Stopwatch & Focus",
            TAB_SYSTEM => "Telemetry, Privacy & Water",
            TAB_PLAN => "Calendar, Tasks & Weather",
            TAB_SHELF => "File Shelf & LAN Drop",
            TAB_TOOLS => "Tools · Calc · Color · OCR · QR",
            TAB_SETTINGS => "Themes, Shader FX & Shell",
            _ => "",
        };
        if !label.is_empty() {
            return Some(label.to_owned());
        }
    }

    if hy >= 88 {
        match ACTIVE_TAB.load(Ordering::SeqCst) {
            TAB_MEDIA => {
                if MEDIA_SHUFFLE_BUTTON.contains(hx, hy) {
                    return Some("Toggle Shuffle".to_owned());
                }
                if MEDIA_REPEAT_BUTTON.contains(hx, hy) {
                    return Some("Cycle Repeat Mode".to_owned());
                }
                if MEDIA_LYR_BUTTON.contains(hx, hy) {
                    return Some(format!("Toggle {}", strings.lyrics_btn));
                }
                if (158..=180).contains(&hy) && (20..=476).contains(&hx) {
                    return Some("Scrub Track Timeline".to_owned());
                }
                if (206..=248).contains(&hy) {
                    if (20..162).contains(&hx) {
                        return Some("Previous Track".to_owned());
                    }
                    if (177..319).contains(&hx) {
                        return Some("Play / Pause".to_owned());
                    }
                    if (334..476).contains(&hx) {
                        return Some("Next Track".to_owned());
                    }
                }
            }
            TAB_VOLUME => {
                if (130..=158).contains(&hy) {
                    if (28..86).contains(&hx) {
                        return Some("Volume -5%".to_owned());
                    }
                    if (94..166).contains(&hx) {
                        return Some("Toggle Output Mute".to_owned());
                    }
                    if (174..234).contains(&hx) {
                        return Some("Volume +5%".to_owned());
                    }
                    if (262..360).contains(&hx) {
                        return Some("Brightness -10%".to_owned());
                    }
                    if (370..468).contains(&hx) {
                        return Some("Brightness +10%".to_owned());
                    }
                }
                if (174..=204).contains(&hy) {
                    if (20..104).contains(&hx) {
                        return Some("Wi-Fi Settings".to_owned());
                    }
                    if (113..197).contains(&hx) {
                        return Some("Bluetooth Settings".to_owned());
                    }
                    if (206..290).contains(&hx) {
                        return Some("Mute Microphone (Ctrl+Alt+M)".to_owned());
                    }
                    if (299..383).contains(&hx) {
                        return Some("Toggle Night Light".to_owned());
                    }
                    if (392..476).contains(&hx) {
                        return Some("Toggle Focus Mode".to_owned());
                    }
                }
            }
            TAB_CLIPBOARD if CLIP_CLEAR_BUTTON.contains(hx, hy) => {
                return Some("Clear Unpinned Items".to_owned());
            }
            TAB_SYSTEM if WATER_RESET_BUTTON.contains(hx, hy) => {
                return Some("Reset Hydration Timer".to_owned());
            }
            TAB_PLAN => {
                if CAL_PREV_BUTTON.contains(hx, hy) {
                    return Some("Previous Month".to_owned());
                }
                if CAL_NEXT_BUTTON.contains(hx, hy) {
                    return Some("Next Month".to_owned());
                }
                if PLAN_WEATHER_REFRESH_BUTTON.contains(hx, hy) {
                    return Some("Refresh Weather".to_owned());
                }
                if PLAN_NOTES_BUTTON.contains(hx, hy) {
                    return Some("Open Notes & Tasks Editor".to_owned());
                }
            }
            TAB_SHELF if SHELF_CLEAR_BUTTON.contains(hx, hy) => {
                return Some("Clear Shelf".to_owned());
            }
            TAB_TOOLS if (92..=122).contains(&hy) => {
                let name = match hx {
                    20..=104 => Some(strings.calc_label),
                    113..=197 => Some(strings.convert_label),
                    206..=290 => Some(strings.color_label),
                    299..=383 => Some("Region Shot & OCR"),
                    392..=476 => Some(strings.qr_label),
                    _ => None,
                };
                if let Some(n) = name {
                    return Some(n.to_owned());
                }
            }
            TAB_SETTINGS if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS => {
                if let Some(idx) = settings_palette_index(hx, hy)
                    && let Some(name) = theme::Theme::PRESET_NAMES.get(idx)
                    && let Some(th) = theme::Theme::named(name)
                {
                    return Some(format!(
                        "{} · {}",
                        theme::Theme::display_label(name),
                        th.effect.label()
                    ));
                }
            }
            _ => {}
        }
    }
    None
}

fn paint_overlay_surface_with_snaps(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expanded: bool,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) {
    let theme = effective_theme(settings, &snaps.media);
    let strings = i18n::strings(settings.language);

    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) && expanded && height_dip >= 180 {
        paint_lookup_overlay(surface, theme, strings);
        return;
    }

    if !expanded || height_dip < 140 {
        paint_collapsed_overlay(
            surface, width_dip, height_dip, settings, theme, snaps, strings,
        );
        return;
    }

    // Header Row (pure icons + floating center tooltip/status capsule)
    draw_icon_pill(
        surface,
        VectorIcon::Palette,
        HEADER_THEME_BUTTON,
        theme,
        false,
        false,
    );
    surface.fill_circle(43.0, 19.0, 3.2, theme.accent);
    surface.fill_circle(43.0, 32.0, 2.2, theme.secondary);
    draw_icon_pill(
        surface,
        pill_mode_icon(effective_pill_mode(settings)),
        HEADER_PILL_MODE_BUTTON,
        theme,
        effective_pill_mode(settings) != CollapsedPillMode::ClockMedia,
        false,
    );

    if let Some(tip) = hovered_tooltip_text(settings, snaps, strings) {
        surface.fill_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, theme.card_rgb(), 0.92);
        surface.draw_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, 1.0, theme.accent, 0.55);
        surface.draw_caption_centered(&truncate_text(&tip, 32), 102, 16, 200, 20, theme.text);
    } else if settings.focus_mode {
        surface.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        surface.draw_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, 1.0, theme.accent, 0.5);
        surface.draw_caption_centered(strings.focus_mode_label, 124, 16, 156, 20, theme.accent);
    } else if settings.respect_dnd && snaps.dnd.active {
        surface.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        surface.draw_caption_centered(
            snaps.dnd.reason.short_label(),
            124,
            16,
            156,
            20,
            theme.accent,
        );
    } else {
        surface.fill_rounded_rect_f(132.0, 14.0, 140.0, 24.0, 12.0, theme.card_rgb(), 0.62);
        surface.fill_circle(152.0, 26.0, 3.2, theme.accent);
        surface.draw_caption_centered("SuperiorIsland", 158, 16, 102, 20, theme.muted);
    }

    // Top-spacing icon pill (top screen bar + floating pill indicator)
    let gap_hov = is_cursor_hovering(HEADER_GAP_BUTTON);
    surface.fill_rounded_rect_f(
        HEADER_GAP_BUTTON.x as f32,
        HEADER_GAP_BUTTON.y as f32,
        HEADER_GAP_BUTTON.width as f32,
        HEADER_GAP_BUTTON.height as f32,
        10.0,
        if gap_hov {
            theme::Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
        } else {
            theme.card_rgb()
        },
        if gap_hov { 0.92 } else { 0.78 },
    );
    surface.draw_rounded_rect_f(
        HEADER_GAP_BUTTON.x as f32,
        HEADER_GAP_BUTTON.y as f32,
        HEADER_GAP_BUTTON.width as f32,
        HEADER_GAP_BUTTON.height as f32,
        10.0,
        1.0,
        if gap_hov {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if gap_hov { 0.60 } else { 0.35 },
    );
    surface.draw_line_alpha(324.0, 19.0, 340.0, 19.0, 1.4, theme.text, 0.85);
    surface.fill_rounded_rect_f(325.0, 24.0, 14.0, 6.0, 3.0, theme.accent, 0.95);

    draw_icon_pill(
        surface,
        VectorIcon::Resize,
        HEADER_SIZE_BUTTON,
        theme,
        settings.scale_percent != 100,
        false,
    );
    let pinned = PINNED_EXPANDED.load(Ordering::SeqCst);
    draw_icon_pill(surface, VectorIcon::Pin, PIN_BUTTON, theme, pinned, false);
    draw_icon_pill(surface, VectorIcon::Hide, HIDE_BUTTON, theme, false, false);
    draw_icon_pill(
        surface,
        VectorIcon::PowerExit,
        QUIT_BUTTON,
        theme,
        false,
        true,
    );

    // Floating Glass Icon-Only 9-Tab Rail (x=16, y=44, w=464, h=34)
    let (pill_slot, slide_dx) = SPRING_RIG
        .get()
        .and_then(|m| {
            m.lock()
                .ok()
                .map(|r| (r.tab_pill_slot.value / 100.0, r.tab_slide_px.value))
        })
        .unwrap_or_else(|| (ACTIVE_TAB.load(Ordering::SeqCst) as f32, 0.0));

    surface.fill_rounded_rect_f(16.0, 44.0, 464.0, 34.0, 12.0, theme.card_rgb(), 0.72);
    surface.draw_rounded_rect_f(16.0, 44.0, 464.0, 34.0, 12.0, 1.0, theme.border_rgb(), 0.35);

    let indicator_x = 20.0 + pill_slot.clamp(0.0, (TAB_COUNT - 1) as f32) * 51.0;
    surface.fill_rounded_gradient_v(GradientRoundedSpec {
        x: indicator_x,
        y: 47.0,
        width: 48.0,
        height: 28.0,
        radius: 9.0,
        top_rgb: theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
        top_alpha: 0.96,
        bottom_rgb: theme.accent,
        bottom_alpha: 0.94,
    });

    let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
    for (idx, (icon, tab)) in [
        (VectorIcon::TabMedia, TAB_MEDIA),
        (VectorIcon::TabVolume, TAB_VOLUME),
        (VectorIcon::TabClip, TAB_CLIPBOARD),
        (VectorIcon::TabTimer, TAB_TIMER),
        (VectorIcon::TabSystem, TAB_SYSTEM),
        (VectorIcon::TabPlan, TAB_PLAN),
        (VectorIcon::TabShelf, TAB_SHELF),
        (VectorIcon::OverflowDots, TAB_TOOLS),
        (VectorIcon::TabStyle, TAB_SETTINGS),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = ButtonRect::new(20 + idx as i32 * 51, 47, 48, 28);
        let is_active = active_tab == tab;
        if !is_active && is_cursor_hovering(rect) {
            surface.fill_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                9.0,
                theme.text,
                0.09,
            );
        }
        let fg = if is_active {
            theme::Theme::contrast_fg(theme.accent)
        } else {
            theme.text
        };
        surface.draw_icon(icon, rect.x as f32 + 24.0, 61.0, 12.5, fg, 1.0);
    }

    surface.draw_line_alpha(
        18.0,
        82.5,
        (width_dip - 18) as f32,
        82.5,
        1.0,
        theme.border_rgb(),
        0.35,
    );

    surface.push_clip_translate(
        0.0,
        84.0,
        width_dip as f32,
        (height_dip - 84).max(1) as f32,
        slide_dx,
    );

    let (remaining_seconds, timer_running, timer_finished) = countdown_status(Instant::now());
    let (elapsed_seconds, stopwatch_running) = stopwatch_status(Instant::now());
    let (focus_phase, completed_focus_sessions, focus_remaining, focus_running) =
        with_pomodoro(|pomodoro| {
            (
                pomodoro.phase(),
                pomodoro.completed_focus_sessions(),
                pomodoro.remaining_seconds(Instant::now()),
                pomodoro.is_running(),
            )
        });

    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => paint_media_tab(surface, settings, snaps, strings, theme),
        TAB_VOLUME => {
            surface.fill_rounded_rect_f(20.0, 92.0, 222.0, 72.0, 12.0, theme.card_rgb(), 0.62);
            let vol_lbl = match snaps.audio.availability {
                AudioAvailability::Ready => {
                    let v = snaps
                        .audio
                        .volume_percent
                        .map(|p| format!("{p}%"))
                        .unwrap_or_else(|| "N/A".to_owned());
                    let m = if snaps.audio.muted == Some(true) {
                        "Muted"
                    } else {
                        "Live"
                    };
                    format!("Output {v} · {m}")
                }
                AudioAvailability::Unavailable => strings.output_unavailable.to_owned(),
            };
            surface.draw_text(
                &truncate_text(&vol_lbl, 22),
                28,
                96,
                206,
                theme.accent,
                true,
            );
            surface.fill_rounded_rect(28, 117, 206, 6, 3.0, theme.background);
            if let Some(pct) = snaps.audio.volume_percent {
                let fill = (206 * pct.min(100) as i32) / 100;
                if fill > 0 {
                    surface.fill_rounded_rect(28, 117, fill.max(4), 6, 3.0, theme.accent);
                }
            }
            draw_icon_pill(
                surface,
                VectorIcon::VolDown,
                ButtonRect::new(28, 130, 58, 28),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::VolMute,
                ButtonRect::new(94, 130, 72, 28),
                theme,
                snaps.audio.muted == Some(true),
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::VolUp,
                ButtonRect::new(174, 130, 60, 28),
                theme,
                false,
                false,
            );

            surface.fill_rounded_rect_f(254.0, 92.0, 222.0, 72.0, 12.0, theme.card_rgb(), 0.62);
            let bri_lbl = snaps
                .brightness
                .percent
                .map(|p| format!("Display {p}%"))
                .unwrap_or_else(|| "Display N/A".to_owned());
            surface.draw_text(&bri_lbl, 262, 96, 206, theme.accent, true);
            surface.fill_rounded_rect(262, 117, 206, 6, 3.0, theme.background);
            if let Some(bp) = snaps.brightness.percent {
                let fill = (206 * bp.min(100) as i32) / 100;
                if fill > 0 {
                    surface.fill_rounded_rect(262, 117, fill.max(4), 6, 3.0, theme.accent);
                }
            }
            draw_icon_pill(
                surface,
                VectorIcon::BrightDown,
                ButtonRect::new(262, 130, 98, 28),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::BrightUp,
                ButtonRect::new(370, 130, 98, 28),
                theme,
                false,
                false,
            );

            draw_icon_pill(
                surface,
                VectorIcon::Wifi,
                ButtonRect::new(20, 174, 84, 30),
                theme,
                snaps.controls.wifi_on == Some(true),
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Bluetooth,
                ButtonRect::new(113, 174, 84, 30),
                theme,
                snaps.controls.bluetooth_on == Some(true),
                false,
            );
            draw_icon_pill(
                surface,
                if snaps.audio.mic_muted == Some(true) {
                    VectorIcon::MicOff
                } else {
                    VectorIcon::Mic
                },
                ButtonRect::new(206, 174, 84, 30),
                theme,
                snaps.audio.mic_muted == Some(true),
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::NightTint,
                ButtonRect::new(299, 174, 84, 30),
                theme,
                snaps.controls.night_tint_on,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::FocusMoon,
                ButtonRect::new(392, 174, 84, 30),
                theme,
                settings.focus_mode,
                false,
            );

            if snaps.audio.sessions.is_empty() {
                surface.fill_rounded_rect_f(20.0, 214.0, 456.0, 68.0, 10.0, theme.card_rgb(), 0.45);
                surface.draw_centered_text(
                    "No active audio streams — play audio to mix per-app",
                    28,
                    230,
                    440,
                    34,
                    theme.muted,
                );
            } else {
                for (idx, sess) in snaps.audio.sessions.iter().take(3).enumerate() {
                    let ry = 214 + idx as i32 * 23;
                    let muted_tag = if sess.muted { " [M]" } else { "" };
                    surface.fill_rounded_rect_f(
                        20.0,
                        ry as f32,
                        290.0,
                        20.0,
                        6.0,
                        theme.card_rgb(),
                        0.45,
                    );
                    surface.draw_caption(
                        &truncate_text(
                            &format!("{} {}%{muted_tag}", sess.label, sess.volume_percent),
                            34,
                        ),
                        28,
                        ry + 2,
                        274,
                        if sess.muted { theme.muted } else { theme.text },
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::Minus,
                        ButtonRect::new(316, ry, 46, 20),
                        theme,
                        false,
                        false,
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::Plus,
                        ButtonRect::new(368, ry, 46, 20),
                        theme,
                        false,
                        false,
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::VolMute,
                        ButtonRect::new(420, ry, 56, 20),
                        theme,
                        sess.muted,
                        false,
                    );
                }
            }
        }
        TAB_CLIPBOARD => {
            draw_button(
                surface,
                if snaps.clipboard.enabled {
                    strings.capture_on
                } else {
                    strings.capture_off
                },
                CLIP_CAPTURE_BUTTON,
                theme,
                snaps.clipboard.enabled,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::ImageIcon,
                if snaps.clipboard.images_enabled {
                    "IMAGES"
                } else {
                    "IMG OFF"
                },
                CLIP_IMAGES_BUTTON,
                theme,
                snaps.clipboard.images_enabled,
            );
            let search_query = CLIP_SEARCH_QUERY
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let search_lbl = if CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst) {
                if search_query.is_empty() {
                    "TYPE FILTER_".to_owned()
                } else {
                    format!("Q: {search_query}_")
                }
            } else if search_query.is_empty() {
                "SEARCH".to_owned()
            } else {
                format!("Q: {search_query}")
            };
            draw_button(
                surface,
                &truncate_text(&search_lbl, 16),
                CLIP_SEARCH_BUTTON,
                theme,
                CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst) || !search_query.is_empty(),
            );
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                CLIP_CLEAR_BUTTON,
                theme,
                false,
                false,
            );

            if let Some(pin) = snaps.clipboard.pinned.first() {
                surface.fill_rounded_rect_f(20.0, 126.0, 414.0, 22.0, 7.0, theme.card_rgb(), 0.72);
                surface.draw_icon(VectorIcon::PinSmall, 32.0, 137.0, 9.0, theme.accent, 1.0);
                surface.draw_caption(&truncate_text(pin, 50), 44, 129, 382, theme.accent);
                draw_icon_pill(
                    surface,
                    VectorIcon::Close,
                    ButtonRect::new(440, 126, 36, 22),
                    theme,
                    false,
                    false,
                );
            }

            let list_top = if snaps.clipboard.pinned.is_empty() {
                128
            } else {
                156
            };
            if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
                surface.draw_text(
                    "Could not save setting.",
                    20,
                    list_top + 10,
                    456,
                    theme.warning,
                    false,
                );
            } else if !snaps.clipboard.enabled {
                surface.draw_text(
                    strings.clipboard_off_msg,
                    20,
                    list_top + 16,
                    456,
                    theme.muted,
                    false,
                );
            } else if snaps.clipboard.items.is_empty() && snaps.clipboard.images.is_empty() {
                surface.draw_text(
                    strings.clipboard_empty,
                    20,
                    list_top + 16,
                    456,
                    theme.muted,
                    false,
                );
            } else {
                let filtered = clipboard::filter_clips(&snaps.clipboard.items, &search_query);
                let text_limit = if snaps.clipboard.images.is_empty() {
                    4
                } else {
                    2
                };
                for (vis_idx, (_, item)) in filtered.iter().take(text_limit).enumerate() {
                    let row_y = list_top + vis_idx as i32 * 22;
                    surface.fill_rounded_rect_f(
                        20.0,
                        row_y as f32,
                        374.0,
                        20.0,
                        6.0,
                        theme.card_rgb(),
                        0.50,
                    );
                    surface.draw_caption(&truncate_text(item, 48), 28, row_y + 2, 358, theme.text);
                    draw_icon_pill(
                        surface,
                        VectorIcon::PinSmall,
                        ButtonRect::new(400, row_y, 36, 20),
                        theme,
                        false,
                        false,
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::Trash,
                        ButtonRect::new(440, row_y, 36, 20),
                        theme,
                        false,
                        false,
                    );
                }
                if let Some(image) = snaps.clipboard.images.first() {
                    surface.draw_bgra_thumbnail(ThumbnailSpec {
                        x: 20,
                        y: 218,
                        width: 56,
                        height: 36,
                        img_w: image.thumb_w,
                        img_h: image.thumb_h,
                        bgra_top_down: &image.thumb_bgra,
                    });
                    surface.draw_text(
                        &format!("Image {}x{} (memory only)", image.width, image.height),
                        84,
                        225,
                        344,
                        theme.text,
                        false,
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::Close,
                        ButtonRect::new(440, 222, 36, 24),
                        theme,
                        false,
                        false,
                    );
                }
            }
            surface.draw_caption(
                "Password managers auto-skipped · Pin survives Clear · Memory only",
                20,
                272,
                456,
                theme.muted,
            );
        }
        TAB_TIMER => {
            let countdown_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN;
            let stopwatch_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH;
            draw_button(
                surface,
                "COUNTDOWN",
                ButtonRect::new(20, 92, 144, 30),
                theme,
                countdown_selected,
            );
            draw_button(
                surface,
                "STOPWATCH",
                ButtonRect::new(176, 92, 144, 30),
                theme,
                stopwatch_selected,
            );
            draw_button(
                surface,
                "FOCUS",
                ButtonRect::new(332, 92, 144, 30),
                theme,
                TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO,
            );
            if countdown_selected {
                let timer_label = if timer_finished {
                    "00:00  ·  COMPLETE".to_owned()
                } else {
                    format_timer(remaining_seconds)
                };
                surface.draw_centered_text(&timer_label, 20, 128, 456, 30, theme.text);
                draw_button(
                    surface,
                    "5 MIN",
                    ButtonRect::new(20, 164, 144, 30),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "10 MIN",
                    ButtonRect::new(176, 164, 144, 30),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "25 MIN",
                    ButtonRect::new(332, 164, 144, 30),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "- 1 MIN",
                    ButtonRect::new(20, 204, 144, 42),
                    theme,
                    false,
                );
                let toggle_icon = if timer_finished {
                    VectorIcon::Reset
                } else if timer_running {
                    VectorIcon::Pause
                } else {
                    VectorIcon::Play
                };
                draw_icon_pill(
                    surface,
                    toggle_icon,
                    ButtonRect::new(176, 204, 144, 42),
                    theme,
                    timer_running,
                    false,
                );
                draw_button(
                    surface,
                    "+ 1 MIN",
                    ButtonRect::new(332, 204, 144, 42),
                    theme,
                    false,
                );
            } else if stopwatch_selected {
                surface.draw_centered_text(
                    &format_stopwatch(elapsed_seconds),
                    20,
                    136,
                    456,
                    36,
                    theme.text,
                );
                draw_icon_pill(
                    surface,
                    VectorIcon::LapFlag,
                    ButtonRect::new(20, 194, 144, 40),
                    theme,
                    false,
                    false,
                );
                draw_icon_pill(
                    surface,
                    VectorIcon::Reset,
                    ButtonRect::new(176, 194, 144, 40),
                    theme,
                    false,
                    false,
                );
                draw_icon_pill(
                    surface,
                    if stopwatch_running {
                        VectorIcon::Pause
                    } else {
                        VectorIcon::Play
                    },
                    ButtonRect::new(332, 194, 144, 40),
                    theme,
                    stopwatch_running,
                    false,
                );
                let laps: Vec<String> = with_stopwatch(|sw| {
                    sw.laps()
                        .iter()
                        .enumerate()
                        .map(|(i, s)| format!("L{}: {}", i + 1, format_stopwatch(*s)))
                        .collect()
                });
                let lap_line = if laps.is_empty() {
                    "Tap Flag while running to record split laps.".to_owned()
                } else {
                    laps.join("  ·  ")
                };
                surface.draw_caption_centered(
                    &truncate_text(&lap_line, 64),
                    20,
                    250,
                    456,
                    20,
                    theme.muted,
                );
            } else {
                let title = match focus_phase {
                    FocusPhase::Focus => format!("FOCUS  {} / 4", completed_focus_sessions % 4 + 1),
                    FocusPhase::Break if completed_focus_sessions.is_multiple_of(4) => {
                        "LONG BREAK".to_owned()
                    }
                    FocusPhase::Break => "SHORT BREAK".to_owned(),
                };
                surface.draw_centered_text(&title, 20, 130, 456, 24, theme.accent);
                surface.draw_centered_text(
                    &format_timer(focus_remaining),
                    20,
                    156,
                    456,
                    32,
                    theme.text,
                );
                draw_icon_pill(
                    surface,
                    VectorIcon::Reset,
                    ButtonRect::new(84, 198, 150, 40),
                    theme,
                    false,
                    false,
                );
                draw_icon_pill(
                    surface,
                    if focus_running {
                        VectorIcon::Pause
                    } else {
                        VectorIcon::Play
                    },
                    ButtonRect::new(262, 198, 150, 40),
                    theme,
                    focus_running,
                    false,
                );
            }
        }
        TAB_SYSTEM => {
            let cpu_pct = snaps
                .system
                .cpu_percent
                .map(|v| format!("CPU {v}%"))
                .unwrap_or_else(|| "CPU --".to_owned());
            let gpu_pct = snaps
                .system
                .gpu_percent
                .map(|v| format!("GPU {v}%"))
                .unwrap_or_else(|| "GPU --".to_owned());
            let ram_pct = snaps
                .system
                .memory_percent
                .map(|v| format!("RAM {v}%"))
                .unwrap_or_else(|| "RAM --".to_owned());
            let net_txt = match (
                snaps.system.download_bytes_per_second,
                snaps.system.upload_bytes_per_second,
            ) {
                (Some(d), Some(u)) => {
                    format!("NET {}/{}", format_network_rate(d), format_network_rate(u))
                }
                _ => "NET --".to_owned(),
            };
            surface.draw_text(&cpu_pct, 20, 92, 144, theme.accent, true);
            surface.draw_text(&gpu_pct, 176, 92, 144, theme.warning, true);
            surface.draw_text(
                &truncate_text(&net_txt, 20),
                332,
                92,
                144,
                theme.accent,
                true,
            );

            let cpu_hist = spark_samples(&SPARK_CPU);
            let gpu_hist = spark_samples(&SPARK_GPU);
            let net_hist = spark_samples(&SPARK_NET);
            render_sparkline(
                surface,
                &cpu_hist,
                SparklineSpec {
                    x: 20,
                    y: 114,
                    w: 144,
                    h: 38,
                    color: theme.accent,
                    bg: theme.background,
                },
            );
            render_sparkline(
                surface,
                &gpu_hist,
                SparklineSpec {
                    x: 176,
                    y: 114,
                    w: 144,
                    h: 38,
                    color: theme.warning,
                    bg: theme.background,
                },
            );
            render_sparkline(
                surface,
                &net_hist,
                SparklineSpec {
                    x: 332,
                    y: 114,
                    w: 144,
                    h: 38,
                    color: theme.text,
                    bg: theme.background,
                },
            );

            let disk = snaps
                .system
                .disk_used_percent
                .map(|v| format!("Disk {v}%"))
                .unwrap_or_else(|| "Disk --".to_owned());
            let battery = match snaps.system.battery {
                BatteryStatus::Percent(v) => format!("Bat {v}%"),
                BatteryStatus::NoBattery => "AC".to_owned(),
                BatteryStatus::Unavailable => "Bat --".to_owned(),
            };
            let lock_status = format!(
                "{ram_pct} · {disk} · {battery} · CAPS:{} NUM:{}",
                if snaps.lock_keys.caps_lock {
                    "ON"
                } else {
                    "off"
                },
                if snaps.lock_keys.num_lock {
                    "ON"
                } else {
                    "off"
                }
            );
            surface.draw_text(
                &truncate_text(&lock_status, 62),
                20,
                162,
                456,
                theme.text,
                false,
            );

            let isolated_count = with_watchdog(|w| {
                w.snapshot()
                    .into_iter()
                    .filter(|p| p.state == ProviderHealthState::Isolated)
                    .count()
            });
            let privacy_text = format!(
                "Cam:{} Mic:{} · DND:{} · {}",
                if snaps.privacy.camera_active {
                    "ON"
                } else {
                    "off"
                },
                if snaps.privacy.microphone_active {
                    "ON"
                } else {
                    "off"
                },
                if snaps.dnd.active { "ON" } else { "off" },
                if snaps.notifs.enabled {
                    match snaps.notifs.access {
                        NotificationAccess::Allowed => snaps
                            .notifs
                            .items
                            .first()
                            .map(|n| format!("{}: {}", n.app, n.title))
                            .unwrap_or_else(|| "Notif: none".to_owned()),
                        NotificationAccess::RequiresPackageIdentity => {
                            "Notif: needs MSIX".to_owned()
                        }
                        NotificationAccess::PermissionDenied => "Notif: denied".to_owned(),
                        NotificationAccess::Unavailable => "Notif: N/A".to_owned(),
                        NotificationAccess::Disabled => "Notif: off".to_owned(),
                    }
                } else if isolated_count > 0 {
                    format!("Faults: {isolated_count}")
                } else {
                    "Health: OK".to_owned()
                }
            );
            surface.draw_text(
                &truncate_text(&privacy_text, 62),
                20,
                186,
                456,
                if snaps.privacy.camera_active
                    || snaps.privacy.microphone_active
                    || isolated_count > 0
                {
                    theme.warning
                } else {
                    theme.muted
                },
                false,
            );

            let bottom_info = if settings.agents_enabled {
                if snaps.agents.entries.is_empty() {
                    "AI Agents: none detected (~/.claude, ~/.codex)".to_owned()
                } else {
                    snaps
                        .agents
                        .entries
                        .iter()
                        .map(|a| format!("{} {} ({})", a.name, a.status.badge(), a.age_label))
                        .collect::<Vec<_>>()
                        .join(" · ")
                }
            } else if snaps.bluetooth.enabled
                && let Some(first) = snaps.bluetooth.connected.first()
            {
                let bat = first
                    .battery_percent
                    .map(|p| format!(" {p}%"))
                    .unwrap_or_default();
                format!("BT [{}]: {}{}", first.category.badge(), first.name, bat)
            } else {
                "Bluetooth: no active device · AI Agents in Style -> Shell".to_owned()
            };
            surface.draw_text(
                &truncate_text(&bottom_info, 62),
                20,
                210,
                456,
                theme.text,
                false,
            );

            let reminder_running = with_water_reminder(|reminder| reminder.is_running());
            let reminder_remaining =
                with_water_reminder(|reminder| reminder.remaining_seconds(Instant::now()));
            let reminder_label = if reminder_running {
                format!("WATER IN {}", format_timer(reminder_remaining))
            } else if reminder_remaining < 60 * 60 {
                format!("RESUME WATER IN {}", format_timer(reminder_remaining))
            } else {
                "START HOURLY WATER REMINDER".to_owned()
            };
            draw_button(
                surface,
                &reminder_label,
                WATER_TOGGLE_BUTTON,
                theme,
                reminder_running,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Reset,
                WATER_RESET_BUTTON,
                theme,
                false,
                false,
            );
        }
        TAB_PLAN => paint_plan_tab(surface, settings, snaps, strings, theme),
        TAB_TOOLS => paint_tools_tab(surface, snaps, strings, theme),
        TAB_SHELF => {
            draw_button(surface, strings.paste, SHELF_PASTE_BUTTON, theme, false);
            draw_button(surface, strings.notes, SHELF_NOTES_BUTTON, theme, false);
            draw_button(surface, "PIN APP", SHELF_PIN_APP_BUTTON, theme, false);
            draw_icon_label_pill(
                surface,
                VectorIcon::WifiDrop,
                strings.lan_drop_label,
                SHELF_LANDROP_BUTTON,
                theme,
                snaps.lan_drop.active,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                SHELF_CLEAR_BUTTON,
                theme,
                false,
                false,
            );

            let row_w = if snaps.lan_drop.active { 294 } else { 414 };
            if snaps.shelf_items.is_empty() {
                surface.draw_text(strings.shelf_drop_hint, 20, 144, row_w, theme.text, false);
                surface.draw_text(
                    "Drag files out onto Chrome, Explorer, or Discord.",
                    20,
                    170,
                    row_w,
                    theme.muted,
                    false,
                );
            } else {
                for (index, item) in snaps.shelf_items.iter().enumerate() {
                    let row_y = 128 + index as i32 * 26;
                    draw_button(
                        surface,
                        &truncate_text(&item.label(), if snaps.lan_drop.active { 30 } else { 48 }),
                        ButtonRect::new(20, row_y, row_w, 22),
                        theme,
                        false,
                    );
                    draw_icon_pill(
                        surface,
                        VectorIcon::Close,
                        ButtonRect::new(
                            if snaps.lan_drop.active { 320 } else { 440 },
                            row_y,
                            36,
                            22,
                        ),
                        theme,
                        false,
                        false,
                    );
                }
            }

            if snaps.lan_drop.active {
                if let Some(matrix) = qr::encode_qr(snaps.lan_drop.url.as_bytes()) {
                    render_qr_matrix(surface, &matrix, 368, 126, 98);
                }
                draw_button(
                    surface,
                    "COPY LAN URL",
                    ButtonRect::new(326, 230, 150, 28),
                    theme,
                    true,
                );
                surface.draw_caption(
                    &truncate_text(
                        &format!(
                            "Rx {} · {}",
                            snaps.lan_drop.uploaded_count, snaps.lan_drop.last_event
                        ),
                        42,
                    ),
                    20,
                    268,
                    456,
                    theme.accent,
                );
            } else if SHELF_OPEN_ERROR.load(Ordering::SeqCst) {
                surface.draw_caption(
                    "Could not open or copy that item.",
                    20,
                    268,
                    456,
                    theme.warning,
                );
            } else {
                let mode = if settings.shelf_persist {
                    "Saved locally in shelf.json · Drag item out or click to open."
                } else {
                    "Memory-only shelf · Drag file out onto any app."
                };
                surface.draw_caption(mode, 20, 268, 456, theme.muted);
            }
        }
        TAB_SETTINGS => paint_settings_tab(surface, settings, strings, theme),
        _ => {
            ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        }
    }
    surface.pop_clip_translate(slide_dx);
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
        paint_overlay_surface_with_snaps(s, width_dip, height_dip, expanded, settings, &snaps);
    }) {
        return Ok(backend);
    }
    let tw = width_dip + SHADOW_PAD * 2;
    let th = height_dip + SHADOW_PAD * 2;
    render_to_bmp(path, tw, th, dpi, |s| {
        paint_layered_overlay_with_snaps(
            s, width_dip, height_dip, SHADOW_PAD, expanded, settings, &snaps,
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

    let mut aurora = settings.clone();
    aurora.theme = theme::Theme::named("aurora").unwrap_or_default();
    ACTIVE_TAB.store(TAB_SYSTEM, Ordering::SeqCst);
    let b5 = render_preview_bmp(
        &dir.join("aurora.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &aurora,
    );

    let mut cyber = settings.clone();
    cyber.theme = theme::Theme::named("cyber").unwrap_or_default();
    ACTIVE_TAB.store(TAB_VOLUME, Ordering::SeqCst);
    let b6 = render_preview_bmp(
        &dir.join("cyber.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &cyber,
    );

    let mut porcelain = settings.clone();
    porcelain.theme = theme::Theme::named("porcelain").unwrap_or_default();
    ACTIVE_TAB.store(TAB_PLAN, Ordering::SeqCst);
    let b7 = render_preview_bmp(
        &dir.join("porcelain.bmp"),
        EXPANDED_WIDTH,
        EXPANDED_HEIGHT,
        96,
        true,
        &porcelain,
    );

    ACTIVE_TAB.store(prev_tab, Ordering::SeqCst);

    match (b1, b2, b3, b4, b5, b6, b7) {
        (Ok(s1), Ok(s2), Ok(s3), Ok(s4), Ok(s5), Ok(s6), Ok(s7)) => {
            println!(
                "Screenshot selftest succeeded ({s1} / {s2} / {s3} / {s4} / {s5} / {s6} / {s7}) in {}",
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
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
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
        let (lyrics_client, _lyrics_worker) =
            LyricsClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = LYRICS.set(lyrics_client);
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

        refresh_cached_snapshots();
        update_click_through_style(hwnd);
        present_overlay(hwnd);
        update_countdown_timer(hwnd);

        DragAcceptFiles(hwnd, BOOL(1));
        let taskbar_created_name = wstr("TaskbarCreated");
        let taskbar_created = RegisterWindowMessageW(PCWSTR(taskbar_created_name.as_ptr()));
        if taskbar_created == 0 {
            eprintln!("Could not register for notification-area recovery.");
        }
        TASKBAR_CREATED_MESSAGE.store(taskbar_created, Ordering::SeqCst);
        add_tray_icon(hwnd);
        reload_task_reminders();
        update_task_reminder_timer(hwnd);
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

        let waitable_handle = GPU_COMPOSITOR.get().and_then(|m| {
            m.lock()
                .ok()
                .and_then(|g| g.as_ref().map(|c| c.waitable_handle()))
        });
        let mut quit = false;
        let mut msg = MSG::default();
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
            if should_drive_vsync_frames(&settings_now) {
                set_high_res_timer(true);
                if let Some(handle) = waitable_handle {
                    let handles = [handle];
                    let wait = MsgWaitForMultipleObjectsEx(
                        Some(&handles),
                        16,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                    if wait == WAIT_OBJECT_0 || wait == WAIT_TIMEOUT {
                        step_expand_animation(hwnd);
                    }
                } else {
                    let _ = WaitMessage();
                }
            } else {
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
        if let Some(guard) = LAN_DROP.get()
            && let Ok(mut slot) = guard.lock()
            && let Some(server) = slot.take()
        {
            server.stop();
        }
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
        if let Some(lyrics) = LYRICS.get() {
            lyrics.shutdown();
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
        rgb_from_colorref, scale_for_dpi, settings_palette_index, should_suppress_for_fullscreen,
        tab_at, window_height, window_width,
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
        assert_eq!(window_width(false), COLLAPSED_WIDTH);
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
    fn style_palette_hit_targets_match_the_eighteen_theme_grid() {
        assert_eq!(settings_palette_index(20, 128), Some(0));
        assert_eq!(settings_palette_index(475, 157), Some(5));
        assert_eq!(settings_palette_index(475, 229), Some(17));
        assert_eq!(settings_palette_index(92, 130), None);
        assert_eq!(settings_palette_index(100, 160), None);
        assert_eq!(settings_palette_index(0, 128), None);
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
        settings.theme = Theme::named("porcelain").unwrap();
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
