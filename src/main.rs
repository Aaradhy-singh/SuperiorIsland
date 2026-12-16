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
    DrawSurface, LineSpec, RectStrokeSpec, Renderer, ThumbnailSpec, adaptive_frame_interval_ms,
    colorref, lerp_i32, render_to_bmp, rgb_from_colorref, scale_for_dpi, spring_settle,
};
use settings::{
    AccentMode, BackdropMaterial, EdgePosition, MonitorFollowMode, OverlayShape, Settings,
    SpectrumStyle,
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
use std::sync::{Mutex, OnceLock};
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
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};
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
const COLLAPSED_WIDTH: i32 = 180;
const EXPANDED_WIDTH: i32 = 452;
const COLLAPSED_HEIGHT: i32 = 48;
const EXPANDED_HEIGHT: i32 = 272;
const SLIM_COLLAPSED_WIDTH: i32 = 140;
const SLIM_COLLAPSED_HEIGHT: i32 = 32;
const GAME_HUD_WIDTH: i32 = 340;
const GAME_HUD_HEIGHT: i32 = 54;
const TAB_MEDIA: u32 = 0;
const TAB_VOLUME: u32 = 1;
const TAB_CLIPBOARD: u32 = 2;
const TAB_TIMER: u32 = 3;
const TAB_SYSTEM: u32 = 4;
const TAB_PLAN: u32 = 5;
const TAB_TOOLS: u32 = 6;
const TAB_SHELF: u32 = 7;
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
const ANIMATION_DURATION_MS: u64 = 180;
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

const HIDE_BUTTON: ButtonRect = ButtonRect::new(370, 9, 68, 26);
const ONBOARDING_GOT_IT_BUTTON: ButtonRect = ButtonRect::new(366, 236, 68, 20);
const MEDIA_LYR_BUTTON: ButtonRect = ButtonRect::new(384, 82, 48, 20);
const MEDIA_SHUFFLE_BUTTON: ButtonRect = ButtonRect::new(268, 82, 54, 20);
const MEDIA_REPEAT_BUTTON: ButtonRect = ButtonRect::new(326, 82, 54, 20);
const MEDIA_LYR_CLR_BUTTON: ButtonRect = ButtonRect::new(230, 82, 46, 20);
const MEDIA_LYR_OFFSET_DEC: ButtonRect = ButtonRect::new(280, 82, 48, 20);
const MEDIA_LYR_OFFSET_INC: ButtonRect = ButtonRect::new(332, 82, 48, 20);
const MEDIA_ENABLE_LYRICS_BUTTON: ButtonRect = ButtonRect::new(146, 152, 160, 28);
const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 82, 114, 26);
const CLIP_IMAGES_BUTTON: ButtonRect = ButtonRect::new(140, 82, 102, 26);
const CLIP_SEARCH_BUTTON: ButtonRect = ButtonRect::new(248, 82, 118, 26);
const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(372, 82, 60, 26);
const SHELF_PASTE_BUTTON: ButtonRect = ButtonRect::new(20, 82, 74, 26);
const SHELF_NOTES_BUTTON: ButtonRect = ButtonRect::new(100, 82, 76, 26);
const SHELF_PIN_APP_BUTTON: ButtonRect = ButtonRect::new(182, 82, 84, 26);
const SHELF_LANDROP_BUTTON: ButtonRect = ButtonRect::new(272, 82, 92, 26);
const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(370, 82, 62, 26);
const WATER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(20, 226, 296, 26);
const WATER_RESET_BUTTON: ButtonRect = ButtonRect::new(324, 226, 108, 26);
const CAL_PREV_BUTTON: ButtonRect = ButtonRect::new(18, 82, 24, 20);
const CAL_NEXT_BUTTON: ButtonRect = ButtonRect::new(190, 82, 24, 20);
const PLAN_WEATHER_UNIT_BUTTON: ButtonRect = ButtonRect::new(394, 86, 36, 18);
const PLAN_WEATHER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(236, 122, 192, 22);
const PLAN_WEATHER_CITY_BUTTON: ButtonRect = ButtonRect::new(236, 126, 124, 20);
const PLAN_WEATHER_REFRESH_BUTTON: ButtonRect = ButtonRect::new(366, 126, 62, 20);
const PLAN_ADD_TASK_BUTTON: ButtonRect = ButtonRect::new(236, 236, 122, 20);
const PLAN_NOTES_BUTTON: ButtonRect = ButtonRect::new(364, 236, 64, 20);
const LOOKUP_CLOSE_BUTTON: ButtonRect = ButtonRect::new(370, 9, 68, 26);
const LOOKUP_SEARCH_BUTTON: ButtonRect = ButtonRect::new(358, 48, 74, 28);
const LOOKUP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(364, 84, 68, 20);

const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(18, 82, 98, 24);
const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(124, 82, 98, 24);
const STYLE_PREFS_BUTTON: ButtonRect = ButtonRect::new(230, 82, 98, 24);
const STYLE_SHELL_BUTTON: ButtonRect = ButtonRect::new(336, 82, 98, 24);
const STYLE_ACCENT_MODE_BUTTON: ButtonRect = ButtonRect::new(18, 212, 134, 22);
const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(160, 212, 132, 22);
const STYLE_BACKDROP_BUTTON: ButtonRect = ButtonRect::new(300, 212, 134, 22);

const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(18, 136, 202, 24);
const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(232, 136, 202, 24);
const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(18, 168, 202, 24);
const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(232, 168, 202, 24);
const STYLE_SPECTRUM_BUTTON: ButtonRect = ButtonRect::new(18, 200, 202, 24);
const STYLE_GAME_HUD_BUTTON: ButtonRect = ButtonRect::new(232, 200, 202, 24);
const STYLE_LYRICS_BUTTON: ButtonRect = ButtonRect::new(18, 232, 202, 24);
const STYLE_WEATHER_BUTTON: ButtonRect = ButtonRect::new(232, 232, 202, 24);

const PREFS_MOTION_BUTTON: ButtonRect = ButtonRect::new(18, 136, 202, 24);
const PREFS_CLICK_THROUGH_BUTTON: ButtonRect = ButtonRect::new(232, 136, 202, 24);
const PREFS_FOLLOW_BUTTON: ButtonRect = ButtonRect::new(18, 168, 202, 24);
const PREFS_LANG_BUTTON: ButtonRect = ButtonRect::new(232, 168, 202, 24);
const PREFS_NOTIF_BUTTON: ButtonRect = ButtonRect::new(18, 200, 202, 24);
const PREFS_SHELF_PERSIST_BUTTON: ButtonRect = ButtonRect::new(232, 200, 202, 24);
const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(18, 232, 98, 24);
const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(122, 232, 98, 24);
const PREFS_WEEKDAY_BUTTON: ButtonRect = ButtonRect::new(232, 232, 98, 24);
const PREFS_CLOCK_24H_BUTTON: ButtonRect = ButtonRect::new(336, 232, 98, 24);

const SHELL_EDGE_BUTTON: ButtonRect = ButtonRect::new(18, 136, 202, 24);
const SHELL_HOVER_BUTTON: ButtonRect = ButtonRect::new(232, 136, 202, 24);
const SHELL_SLIM_MAX_BUTTON: ButtonRect = ButtonRect::new(18, 168, 202, 24);
const SHELL_AGENTS_BUTTON: ButtonRect = ButtonRect::new(232, 168, 202, 24);
const SHELL_FOCUS_BUTTON: ButtonRect = ButtonRect::new(18, 200, 202, 24);
const SHELL_RESET_OFFSET_BUTTON: ButtonRect = ButtonRect::new(232, 200, 202, 24);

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
static ANIM_FROM_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
static ANIM_FROM_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
static ANIM_TARGET_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
static ANIM_TARGET_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
static ANIM_CURRENT_W: AtomicI32 = AtomicI32::new(COLLAPSED_WIDTH);
static ANIM_CURRENT_H: AtomicI32 = AtomicI32::new(COLLAPSED_HEIGHT);
static ANIM_STARTED_AT: OnceLock<Mutex<Instant>> = OnceLock::new();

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

fn dip(value: i32) -> i32 {
    scale_for_dpi(value, DPI.load(Ordering::SeqCst).max(1))
}

fn unscale(value: i32) -> i32 {
    ((value as i64 * 96) / DPI.load(Ordering::SeqCst).max(1) as i64) as i32
}

fn compute_idle_width_dip(
    settings: &Settings,
    weather: &weather::WeatherSnapshot,
    dnd_active: bool,
) -> i32 {
    if settings.game_overlay_enabled {
        return GAME_HUD_WIDTH;
    }
    if settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst) {
        return SLIM_COLLAPSED_WIDTH;
    }
    let mut w = COLLAPSED_WIDTH;
    if settings.weather_enabled && weather.status == WeatherStatus::Ready {
        w += 52;
    }
    if settings.respect_dnd && dnd_active {
        w += 22;
    }
    w.clamp(COLLAPSED_WIDTH, 280)
}

fn active_collapsed_dims() -> (i32, i32) {
    let settings = settings_snapshot().unwrap_or_default();
    if settings.game_overlay_enabled {
        return (GAME_HUD_WIDTH, GAME_HUD_HEIGHT);
    }
    if settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst) {
        return (SLIM_COLLAPSED_WIDTH, SLIM_COLLAPSED_HEIGHT);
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
    } else if settings_snapshot().is_some_and(|s| s.game_overlay_enabled) {
        GAME_HUD_HEIGHT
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

unsafe fn position_overlay_with_dims(hwnd: HWND, width_dip: i32, height_dip: i32) {
    unsafe {
        let width = dip(width_dip);
        let height = dip(height_dip);
        let settings = settings_snapshot().unwrap_or_default();
        let top_offset = dip(settings.shape.top_offset_dip());
        let (x, y) = target_monitor_info(hwnd, settings.follow_mode)
            .map(|(work, device, _)| {
                let offset_px = dip(settings.monitor_offset_dip(&device));
                compute_overlay_origin_for_edge(
                    work,
                    width,
                    height,
                    settings.edge,
                    top_offset,
                    offset_px,
                )
            })
            .unwrap_or_else(|| ((GetSystemMetrics(SM_CXSCREEN) - width) / 2, top_offset));
        let _ = SetWindowPos(
            hwnd,
            HWND::default(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        sync_backdrop(hwnd, x, y, width, height);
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
    let rect = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    let dpi = DPI.load(Ordering::SeqCst).max(96);
    manager.sync(BackdropSyncSpec {
        overlay_hwnd: hwnd,
        rect,
        dpi,
        shape: settings.shape,
        material: settings.backdrop_material,
        tint_rgb: settings.theme.surface,
        visible,
    });
}

unsafe fn position_overlay(hwnd: HWND) {
    let (w, h) = current_dimensions_dip();
    unsafe {
        position_overlay_with_dims(hwnd, w, h);
    }
}

unsafe fn set_window_shape_with_dims(hwnd: HWND, width_dip: i32, height_dip: i32) {
    unsafe {
        let width = dip(width_dip);
        let height = dip(height_dip);
        let shape = settings_snapshot()
            .map(|settings| settings.shape)
            .unwrap_or_default();
        let radius = dip(shape.corner_radius_dip());
        let region = if shape == OverlayShape::Notch {
            let rounded = CreateRoundRectRgn(0, -radius, width, height, radius, radius);
            let bounds = CreateRectRgn(0, 0, width, height);
            let combined = CreateRectRgn(0, 0, 0, 0);
            let _ = CombineRgn(combined, rounded, bounds, RGN_AND);
            let _ = DeleteObject(rounded);
            let _ = DeleteObject(bounds);
            combined
        } else {
            CreateRoundRectRgn(0, 0, width, height, radius, radius)
        };
        if SetWindowRgn(hwnd, region, true) == 0 {
            let _ = DeleteObject(region);
        }
    }
}

unsafe fn set_window_shape(hwnd: HWND, expanded: bool) {
    unsafe {
        set_window_shape_with_dims(hwnd, window_width(expanded), window_height(expanded));
    }
}

unsafe fn update_click_through_style(hwnd: HWND) {
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let lookup_open = LOOKUP_UI_OPEN.load(Ordering::SeqCst);
    let settings = settings_snapshot().unwrap_or_default();
    let slim_max = settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst);
    let click_through = !expanded
        && !lookup_open
        && (settings.click_through_collapsed || settings.game_overlay_enabled || slim_max);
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

unsafe fn begin_expand_transition(hwnd: HWND, target_expanded: bool) {
    EXPANDED.store(target_expanded, Ordering::SeqCst);
    if !target_expanded {
        OPENED_BY_HOVER.store(false, Ordering::SeqCst);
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
    let settings = settings_snapshot().unwrap_or_default();
    let target_w = window_width(target_expanded);
    let target_h = window_height(target_expanded);

    if settings.reduced_motion {
        ANIM_ACTIVE.store(false, Ordering::SeqCst);
        ANIM_CURRENT_W.store(target_w, Ordering::SeqCst);
        ANIM_CURRENT_H.store(target_h, Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
            set_window_shape_with_dims(hwnd, target_w, target_h);
            position_overlay_with_dims(hwnd, target_w, target_h);
        }
        return;
    }

    let (from_w, from_h) = current_dimensions_dip();
    ANIM_FROM_W.store(from_w, Ordering::SeqCst);
    ANIM_FROM_H.store(from_h, Ordering::SeqCst);
    ANIM_TARGET_W.store(target_w, Ordering::SeqCst);
    ANIM_TARGET_H.store(target_h, Ordering::SeqCst);
    *ANIM_STARTED_AT
        .get_or_init(|| Mutex::new(Instant::now()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Instant::now();
    ANIM_ACTIVE.store(true, Ordering::SeqCst);

    let monitor_hz = unsafe { target_monitor_info(hwnd, settings.follow_mode) }
        .map(|(_, _, hz)| hz)
        .unwrap_or(60);
    let interval_ms = adaptive_frame_interval_ms(monitor_hz, settings.target_fps);
    unsafe {
        let _ = SetTimer(hwnd, ANIMATION_TIMER_ID, interval_ms, None);
    }
}

unsafe fn step_expand_animation(hwnd: HWND) {
    if !ANIM_ACTIVE.load(Ordering::SeqCst) {
        unsafe {
            let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
        }
        return;
    }
    let started = *ANIM_STARTED_AT
        .get_or_init(|| Mutex::new(Instant::now()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let raw =
        (started.elapsed().as_secs_f32() / (ANIMATION_DURATION_MS as f32 / 1000.0)).clamp(0.0, 1.0);
    let eased = spring_settle(raw);
    let cur_w = lerp_i32(
        ANIM_FROM_W.load(Ordering::SeqCst),
        ANIM_TARGET_W.load(Ordering::SeqCst),
        eased,
    );
    let cur_h = lerp_i32(
        ANIM_FROM_H.load(Ordering::SeqCst),
        ANIM_TARGET_H.load(Ordering::SeqCst),
        eased,
    );
    ANIM_CURRENT_W.store(cur_w, Ordering::SeqCst);
    ANIM_CURRENT_H.store(cur_h, Ordering::SeqCst);

    unsafe {
        set_window_shape_with_dims(hwnd, cur_w, cur_h);
        position_overlay_with_dims(hwnd, cur_w, cur_h);
    }
    if raw >= 1.0 {
        ANIM_ACTIVE.store(false, Ordering::SeqCst);
        unsafe {
            let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
        }
    }
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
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

fn draw_button(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    let fill = if selected {
        theme.accent
    } else {
        theme.background
    };
    surface.fill_rounded_rect(
        rect.x,
        rect.y,
        rect.width,
        rect.height,
        (rect.height as f32 / 2.0).min(12.0),
        fill,
    );
    let text_color = if selected { theme.surface } else { theme.text };
    surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, text_color);
}

unsafe fn update_active_provider_timer(hwnd: HWND, enabled: bool) {
    unsafe {
        let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
        let settings = settings_snapshot().unwrap_or_default();
        let game_hud = !enabled && settings.game_overlay_enabled;
        let provider_active = matches!(active_tab, TAB_MEDIA | TAB_VOLUME | TAB_SYSTEM | TAB_PLAN);
        if ((enabled && provider_active) || game_hud) && IsWindowVisible(hwnd).as_bool() {
            let interval = if active_tab == TAB_SYSTEM || game_hud {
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
        && !settings.game_overlay_enabled
        && settings.spectrum_style != SpectrumStyle::Off;
    if let Some(spectrum) = SPECTRUM.get() {
        spectrum.set_active(active);
    }
    unsafe {
        if active {
            let _ = SetTimer(hwnd, SPECTRUM_TIMER_ID, SPECTRUM_REFRESH_MS, None);
        } else {
            let _ = KillTimer(hwnd, SPECTRUM_TIMER_ID);
        }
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
    if !EXPANDED.load(Ordering::SeqCst) && settings.game_overlay_enabled {
        if let Some(system) = SYSTEM.get() {
            system.refresh();
        }
        return;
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
    if !(42..=68).contains(&y) {
        return None;
    }
    let rel = x - 12;
    if rel < 0 {
        return None;
    }
    let idx = rel / 48;
    let in_slot = rel % 48;
    if idx < TAB_COUNT && in_slot < 44 {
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
        134..=159 => 0,
        166..=191 => 1,
        _ => return None,
    };
    let column = match x {
        18..=115 => 0,
        124..=221 => 1,
        230..=327 => 2,
        336..=433 => 3,
        _ => return None,
    };
    Some(row * 4 + column)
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
            position_overlay(hwnd);
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            position_overlay(hwnd);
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
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe fn close_quick_lookup(hwnd: HWND) {
    LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
    unsafe {
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, false);
        update_active_provider_timer(hwnd, false);
        update_countdown_timer(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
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
    let _ = unsafe { InvalidateRect(hwnd, None, false) };
}

unsafe fn toggle_game_hud(hwnd: HWND) {
    let next = !settings_snapshot().is_some_and(|s| s.game_overlay_enabled);
    if update_saved_settings(|s| s.game_overlay_enabled = next) {
        if next {
            EXPANDED.store(false, Ordering::SeqCst);
            LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
        }
        unsafe {
            update_click_through_style(hwnd);
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            position_overlay(hwnd);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

unsafe fn reveal_overlay(hwnd: HWND) {
    unsafe {
        if settings_snapshot().is_some_and(|s| s.click_through_collapsed) {
            let _ = update_saved_settings(|s| s.click_through_collapsed = false);
            update_click_through_style(hwnd);
        }
        position_overlay(hwnd);
        set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        update_countdown_timer(hwnd);
        update_fullscreen_state(hwnd);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    unsafe {
        let menu = match CreatePopupMenu() {
            Ok(menu) => menu,
            Err(error) => {
                eprintln!("Could not create the notification-area menu: {error}");
                return;
            }
        };
        let show_label = wstr("Show / Hide SuperiorIsland");
        let focus_label = wstr("Focus Overlay (Keyboard Nav)");
        let lookup_label = wstr("Quick Lookup (Ctrl+Alt+Space)");
        let game_hud_on = settings_snapshot().is_some_and(|s| s.game_overlay_enabled);
        let game_hud_label = wstr(if game_hud_on {
            "Disable Game HUD (Ctrl+Alt+G)"
        } else {
            "Enable Game HUD (Ctrl+Alt+G)"
        });
        let click_through_on = settings_snapshot().is_some_and(|s| s.click_through_collapsed);
        let click_label = wstr(if click_through_on {
            "Disable Click-Through"
        } else {
            "Enable Click-Through (Collapsed)"
        });
        let exit_label = wstr("Exit");
        let items = [
            (TRAY_SHOW_COMMAND, &show_label),
            (TRAY_FOCUS_COMMAND, &focus_label),
            (TRAY_LOOKUP_COMMAND, &lookup_label),
            (TRAY_GAME_HUD_COMMAND, &game_hud_label),
            (TRAY_CLICK_THROUGH_COMMAND, &click_label),
        ];
        for (cmd, label) in items {
            if AppendMenuW(menu, MF_STRING, cmd, PCWSTR(label.as_ptr())).is_err() {
                let _ = DestroyMenu(menu);
                return;
            }
        }
        if AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()).is_err()
            || AppendMenuW(
                menu,
                MF_STRING,
                TRAY_EXIT_COMMAND,
                PCWSTR(exit_label.as_ptr()),
            )
            .is_err()
        {
            let _ = DestroyMenu(menu);
            return;
        }
        let mut point = POINT::default();
        let _ = GetCursorPos(&mut point);
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, None);
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
    }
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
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
                    let _ = InvalidateRect(hwnd, None, false);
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
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_DESTROY => {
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == BT_ALERT_TIMER_ID => {
                BT_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == SPECTRUM_TIMER_ID => {
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HOVER_OPEN_TIMER_ID => {
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                if settings_snapshot().is_some_and(|s| s.hover_open && !s.game_overlay_enabled)
                    && !EXPANDED.load(Ordering::SeqCst)
                {
                    OPENED_BY_HOVER.store(true, Ordering::SeqCst);
                    begin_expand_transition(hwnd, true);
                    update_active_provider_timer(hwnd, true);
                    update_countdown_timer(hwnd);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HOVER_CLOSE_TIMER_ID => {
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                if OPENED_BY_HOVER.load(Ordering::SeqCst)
                    && EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                {
                    begin_expand_transition(hwnd, false);
                    update_active_provider_timer(hwnd, false);
                    update_countdown_timer(hwnd);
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == PROVIDER_TIMER_ID => {
                if let Some(media) = MEDIA.get()
                    && ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA
                {
                    media.refresh();
                }
                if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_VOLUME {
                    if let Some(audio) = AUDIO.get() {
                        audio.refresh();
                    }
                    if let Some(brightness) = BRIGHTNESS.get() {
                        brightness.refresh(window_monitor_id(hwnd));
                    }
                }
                if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_SYSTEM
                    && let Some(system) = SYSTEM.get()
                {
                    system.refresh();
                }
                let _ = InvalidateRect(hwnd, None, false);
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TASK_REMINDER_TIMER_ID => {
                let due = with_task_reminders(|reminders| reminders.due_titles(unix_now_seconds()));
                show_task_notifications(hwnd, &due);
                update_task_reminder_timer(hwnd);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_SHOW_COMMAND => {
                toggle_overlay(hwnd);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_FOCUS_COMMAND => {
                reveal_overlay(hwnd);
                begin_expand_transition(hwnd, true);
                update_active_provider_timer(hwnd, true);
                update_countdown_timer(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_CLICK_THROUGH_COMMAND => {
                let next = !settings_snapshot().is_some_and(|s| s.click_through_collapsed);
                if update_saved_settings(|s| s.click_through_collapsed = next) {
                    update_click_through_style(hwnd);
                }
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_LOOKUP_COMMAND => {
                open_quick_lookup(hwnd);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_GAME_HUD_COMMAND => {
                toggle_game_hud(hwnd);
                LRESULT(0)
            }
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_EXIT_COMMAND => {
                let _ = DestroyWindow(hwnd);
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
                    let _ = InvalidateRect(hwnd, None, false);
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
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_SHELF_OPEN_RESULT => {
                SHELF_OPEN_ERROR.store(wparam.0 != 0, Ordering::SeqCst);
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if new_dpi > 0 {
                    DPI.store(new_dpi, Ordering::SeqCst);
                }
                set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
                position_overlay(hwnd);
                update_fullscreen_state(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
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
                    let _ = InvalidateRect(hwnd, None, false);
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
                    let _ = InvalidateRect(hwnd, None, false);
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
                        let _ = cycle_tab(-1);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                    VK_RIGHT | VK_TAB if EXPANDED.load(Ordering::SeqCst) => {
                        let _ = cycle_tab(1);
                        update_active_provider_timer(hwnd, true);
                        update_countdown_timer(hwnd);
                    }
                    VK_1 | VK_2 | VK_3 | VK_4 | VK_5 | VK_6 | VK_7 | VK_8 | VK_9
                        if EXPANDED.load(Ordering::SeqCst) =>
                    {
                        ACTIVE_TAB.store((vk.0 - VK_1.0) as u32, Ordering::SeqCst);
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
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_MOUSEWHEEL
                if EXPANDED.load(Ordering::SeqCst) && !LOOKUP_UI_OPEN.load(Ordering::SeqCst) =>
            {
                let delta = ((wparam.0 >> 16) as u16) as i16;
                if delta != 0 {
                    let _ = cycle_tab(if delta < 0 { 1 } else { -1 });
                    update_active_provider_timer(hwnd, true);
                    update_countdown_timer(hwnd);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONDOWN => {
                let x = unscale((lparam.0 as u16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
                if EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                    && active_tab == TAB_MEDIA
                    && !MEDIA_LYRICS_VIEW.load(Ordering::SeqCst)
                    && (144..=168).contains(&y)
                    && (20..=432).contains(&x)
                    && MEDIA.get().is_some_and(|m| m.snapshot().duration_ms > 0)
                {
                    IS_SCRUBBING.store(true, Ordering::SeqCst);
                    let _ = SetCapture(hwnd);
                    seek_media_at_x(x);
                    let _ = InvalidateRect(hwnd, None, false);
                } else if EXPANDED.load(Ordering::SeqCst)
                    && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
                    && active_tab == TAB_SHELF
                    && (120..=216).contains(&y)
                    && (20..=320).contains(&x)
                {
                    let row = ((y - 120) / 24) as usize;
                    *SHELF_DRAG_CANDIDATE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some((row, x, y));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x = unscale(((lparam.0 as u16) as i16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                if IS_SCRUBBING.load(Ordering::SeqCst) {
                    seek_media_at_x(x);
                    let _ = InvalidateRect(hwnd, None, false);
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
                    if settings_snapshot().is_some_and(|s| s.hover_open && !s.game_overlay_enabled)
                    {
                        let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                        if !EXPANDED.load(Ordering::SeqCst) {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            let _ = SetTimer(hwnd, HOVER_OPEN_TIMER_ID, 320, None);
                        } else if OPENED_BY_HOVER.load(Ordering::SeqCst) {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                if OPENED_BY_HOVER.load(Ordering::SeqCst) && EXPANDED.load(Ordering::SeqCst) {
                    let _ = SetTimer(hwnd, HOVER_CLOSE_TIMER_ID, 380, None);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x = unscale((lparam.0 as u16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                *SHELF_DRAG_CANDIDATE
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                if IS_SCRUBBING.swap(false, Ordering::SeqCst) {
                    let _ = ReleaseCapture();
                    seek_media_at_x(x);
                } else {
                    OPENED_BY_HOVER.store(false, Ordering::SeqCst);
                    handle_click(hwnd, x, y);
                }
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let (w_dip, h_dip) = current_dimensions_dip();
                let expanded = EXPANDED.load(Ordering::SeqCst);
                let paint_w = dip(w_dip);
                let paint_h = dip(h_dip);
                let dpi = DPI.load(Ordering::SeqCst).max(96);
                let mem_dc = CreateCompatibleDC(dc);
                let mem_bmp = if !mem_dc.0.is_null() {
                    CreateCompatibleBitmap(dc, paint_w, paint_h)
                } else {
                    HBITMAP::default()
                };
                if !mem_dc.0.is_null() && !mem_bmp.0.is_null() {
                    let old_bmp = SelectObject(mem_dc, mem_bmp);
                    render_frame(mem_dc, w_dip, h_dip, dpi, expanded);
                    let _ = BitBlt(dc, 0, 0, paint_w, paint_h, mem_dc, 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, old_bmp);
                    let _ = DeleteObject(mem_bmp);
                    let _ = DeleteDC(mem_dc);
                } else {
                    if !mem_dc.0.is_null() {
                        let _ = DeleteDC(mem_dc);
                    }
                    render_frame(dc, w_dip, h_dip, dpi, expanded);
                }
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
    let frac = ((x - 20) as f32 / 412.0).clamp(0.0, 1.0);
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
        if settings_snapshot().is_some_and(|s| s.game_overlay_enabled) {
            return;
        }
        unsafe {
            begin_expand_transition(hwnd, true);
            update_active_provider_timer(hwnd, true);
            update_countdown_timer(hwnd);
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
        CLIP_SEARCH_ACTIVE.store(false, Ordering::SeqCst);
        PLAN_ADD_ACTIVE.store(false, Ordering::SeqCst);
        CALC_TYPING.store(false, Ordering::SeqCst);
        ACTIVE_TAB.store(tab, Ordering::SeqCst);
        unsafe {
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
    if !lyrics_view && (82..=104).contains(&y) {
        if let Some(media) = MEDIA.get() {
            if (86..=128).contains(&x) {
                media.select_source(None);
            } else if (132..=194).contains(&x) {
                if let Some(src) = media.snapshot().sources.first() {
                    media.select_source(Some(src.aumid.clone()));
                }
            } else if (198..=260).contains(&x)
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
        (212..=246).contains(&y)
    } else {
        (188..=222).contains(&y)
    };
    if transport_row && let Some(media) = MEDIA.get() {
        let action = if (20..148).contains(&x) {
            Some(TransportAction::Previous)
        } else if (162..290).contains(&x) {
            Some(TransportAction::TogglePlayback)
        } else if (304..432).contains(&x) {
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
    // Master output buttons: y = 112..136
    if (112..=136).contains(&y) && x < 226 {
        if let Some(audio) = AUDIO.get() {
            let action = if (20..78).contains(&x) {
                Some(AudioAction::Down)
            } else if (82..148).contains(&x) {
                Some(AudioAction::ToggleMute)
            } else if (152..216).contains(&x) {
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
    // Brightness buttons: y = 112..136, right side
    if (112..=136).contains(&y) && x >= 232 {
        if let Some(brightness) = BRIGHTNESS.get() {
            if (234..300).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Down);
            } else if (366..432).contains(&x) {
                brightness.action(window_monitor_id(hwnd), BrightnessAction::Up);
            }
        }
        return;
    }
    // Quick Controls strip: y = 144..166 (WIFI, BT, MIC, NIGHT, FOCUS)
    if (144..=166).contains(&y) {
        if (20..98).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleWifi);
            }
        } else if (102..180).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleBluetooth);
            }
        } else if (184..266).contains(&x) {
            if let Some(audio) = AUDIO.get() {
                audio.action(AudioAction::ToggleMicMute);
            }
        } else if (270..350).contains(&x) {
            if let Some(ctrl) = CONTROLS.get() {
                ctrl.action(ControlsAction::ToggleNightTint);
            }
        } else if (354..432).contains(&x) {
            toggle_focus_mode(hwnd);
        }
        return;
    }
    // Per-app audio sessions: y = 176..256 (up to 3 rows x 24px)
    if (176..=256).contains(&y)
        && let Some(audio) = AUDIO.get()
    {
        let row = ((y - 176) / 24) as usize;
        let snap = audio.snapshot();
        if let Some(sess) = snap.sessions.get(row) {
            let pid = sess.pid;
            if (264..310).contains(&x) {
                audio.action(AudioAction::AppDelta {
                    pid,
                    increase: false,
                });
            } else if (314..360).contains(&x) {
                audio.action(AudioAction::AppDelta {
                    pid,
                    increase: true,
                });
            } else if (364..432).contains(&x) {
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
    if has_pinned && (114..=134).contains(&y) {
        if x >= 398 {
            clipboard.unpin_item(0);
        } else {
            clipboard.copy_pinned(0);
        }
        return;
    }
    let list_top = if has_pinned { 138 } else { 116 };
    if (list_top..=236).contains(&y) {
        let image_rows = snap.images.len().min(1);
        if image_rows > 0 && y >= 198 {
            if x >= 398 {
                clipboard.delete_image(0);
            }
            return;
        }
        let vis_row = ((y - list_top) / 20) as usize;
        let query = CLIP_SEARCH_QUERY
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let filtered = clipboard::filter_clips(&snap.items, &query);
        if let Some((orig_idx, _)) = filtered.get(vis_row) {
            if x >= 400 {
                clipboard.delete(*orig_idx);
            } else if x >= 364 {
                clipboard.pin_item(*orig_idx);
            } else {
                clipboard.copy_item(*orig_idx);
            }
        }
    }
}

fn handle_timer_click(hwnd: HWND, x: i32, y: i32) {
    if (82..=110).contains(&y) {
        let mode = match x {
            20..=148 => Some(TIMER_MODE_COUNTDOWN),
            161..=291 => Some(TIMER_MODE_STOPWATCH),
            302..=432 => Some(TIMER_MODE_POMODORO),
            _ => None,
        };
        if let Some(mode) = mode {
            TIMER_MODE.store(mode, Ordering::SeqCst);
            unsafe { update_countdown_timer(hwnd) };
        }
        return;
    }
    let mode = TIMER_MODE.load(Ordering::SeqCst);
    if mode == TIMER_MODE_COUNTDOWN && (148..=176).contains(&y) {
        let minutes = match x {
            20..=148 => Some(5),
            161..=291 => Some(10),
            302..=432 => Some(25),
            _ => None,
        };
        if let Some(minutes) = minutes {
            with_countdown(|timer| timer.select_minutes(minutes));
            unsafe { update_countdown_timer(hwnd) };
        }
    } else if mode == TIMER_MODE_COUNTDOWN && (186..=224).contains(&y) {
        match x {
            20..=148 => with_countdown(|timer| timer.adjust_minutes(-1, Instant::now())),
            161..=291 => with_countdown(|timer| {
                if timer.is_finished() {
                    timer.reset();
                }
                timer.toggle(Instant::now());
            }),
            302..=432 => with_countdown(|timer| timer.adjust_minutes(1, Instant::now())),
            _ => {}
        }
        unsafe { update_countdown_timer(hwnd) };
    } else if mode == TIMER_MODE_STOPWATCH && (172..=208).contains(&y) {
        match x {
            20..=148 => {
                let _ = with_stopwatch(|sw| sw.record_lap(Instant::now()));
            }
            161..=291 => with_stopwatch(Stopwatch::reset),
            302..=432 => with_stopwatch(|stopwatch| stopwatch.toggle(Instant::now())),
            _ => {}
        }
        unsafe { update_countdown_timer(hwnd) };
    } else if mode == TIMER_MODE_POMODORO && (178..=216).contains(&y) {
        match x {
            70..=200 => with_pomodoro(PomodoroTimer::reset),
            246..=376 => with_pomodoro(|pomodoro| pomodoro.toggle(Instant::now())),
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
    } else if (232..=434).contains(&x) && (176..=232).contains(&y) {
        let row_idx = ((y - 176) / 18) as usize;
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
    if (82..=106).contains(&y) {
        let page = match x {
            20..=98 => Some(TOOL_CALC),
            102..=180 => Some(TOOL_CONV),
            184..=262 => Some(TOOL_COLOR),
            266..=348 => Some(TOOL_SHOT_OCR),
            352..=432 => Some(TOOL_QR),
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
            if (114..=144).contains(&y) && (20..=348).contains(&x) {
                CALC_TYPING.store(!CALC_TYPING.load(Ordering::SeqCst), Ordering::SeqCst);
            } else if (114..=144).contains(&y) && (354..=432).contains(&x) {
                let mut calc = CALC_STATE
                    .get_or_init(|| Mutex::new(CalcState::default()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                let expr = calc.input.clone();
                if let Ok(res) = calc.evaluate_and_record(&expr) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &res);
                }
                CALC_TYPING.store(false, Ordering::SeqCst);
            } else if (150..=178).contains(&y) {
                // Quick keypad presets / copy
                if x >= 354 {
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
                        20..=126 => "200+10%",
                        132..=238 => "1250*15%",
                        244..=348 => "2^10",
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
            } else if (184..=258).contains(&y) {
                let row = ((y - 184) / 18) as usize;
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
            if (114..=140).contains(&y) {
                if (20..=156).contains(&x) {
                    let next = (CONV_CATEGORY.load(Ordering::SeqCst) + 1)
                        % ConverterCategory::ALL.len() as u32;
                    CONV_CATEGORY.store(next, Ordering::SeqCst);
                } else if (164..=248).contains(&x) {
                    let cur = CONV_VALUE_IDX.load(Ordering::SeqCst);
                    CONV_VALUE_IDX.store((cur - 1).max(0), Ordering::SeqCst);
                } else if (256..=340).contains(&x) {
                    let cur = CONV_VALUE_IDX.load(Ordering::SeqCst);
                    CONV_VALUE_IDX.store((cur + 1).min(4), Ordering::SeqCst);
                } else if (348..=432).contains(&x) {
                    CONV_VALUE_IDX.store(2, Ordering::SeqCst);
                }
            }
        }
        TOOL_COLOR => {
            if (116..=146).contains(&y) && (20..=210).contains(&x) {
                let _ = start_capture_session(
                    CaptureMode::ColorPicker,
                    hwnd.0 as isize,
                    WM_CAPTURE_FINISHED,
                );
            } else if (116..=146).contains(&y)
                && let Some(picked) = LAST_COLOR_PICK
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
            {
                if (218..=322).contains(&x) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &picked.hex);
                } else if (328..=432).contains(&x) {
                    let _ = copy_unicode_text_to_clipboard(hwnd, &picked.rgb_css);
                }
            }
        }
        TOOL_SHOT_OCR => {
            if (116..=148).contains(&y) {
                if (20..=222).contains(&x) {
                    let _ = start_capture_session(
                        CaptureMode::Screenshot,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                } else if (230..=432).contains(&x) {
                    let _ = start_capture_session(
                        CaptureMode::Ocr,
                        hwnd.0 as isize,
                        WM_CAPTURE_FINISHED,
                    );
                }
            } else if (156..=180).contains(&y) && (324..=432).contains(&x) {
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
        TOOL_QR if (116..=144).contains(&y) && (20..=210).contains(&x) => {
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
        if drop_snap.active && (214..=240).contains(&y) && (296..=432).contains(&x) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &drop_snap.url);
            return;
        }
        if (120..=216).contains(&y) {
            let row = ((y - 120) / 24) as usize;
            let right_limit = if drop_snap.active { 290 } else { 398 };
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
    if STYLE_COLORS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_COLORS, Ordering::SeqCst);
        return;
    }
    if STYLE_OPTIONS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_OPTIONS, Ordering::SeqCst);
        return;
    }
    if STYLE_PREFS_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_PREFS, Ordering::SeqCst);
        return;
    }
    if STYLE_SHELL_BUTTON.contains(x, y) {
        STYLE_PAGE.store(STYLE_PAGE_SHELL, Ordering::SeqCst);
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
                    unsafe { position_overlay(hwnd) };
                }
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
            if SHELL_EDGE_BUTTON.contains(x, y) {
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
            } else if SHELL_AGENTS_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.agents_enabled);
                let _ = update_saved_settings(|s| s.agents_enabled = next);
            } else if SHELL_FOCUS_BUTTON.contains(x, y) {
                toggle_focus_mode(hwnd);
            } else if SHELL_RESET_OFFSET_BUTTON.contains(x, y) {
                let _ = update_saved_settings(|s| s.per_monitor_offsets.clear());
                unsafe { position_overlay(hwnd) };
            }
        }
        _ => {}
    }
}

fn render_frame(dc: HDC, width_dip: i32, height_dip: i32, dpi: u32, expanded: bool) {
    let renderer = RENDERER.get_or_init(|| Mutex::new(Renderer::default()));
    let mut renderer = renderer
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let settings = settings_snapshot().unwrap_or_default();
    renderer.render_hdc(dc, width_dip, height_dip, dpi, |surface| {
        paint_overlay_surface(surface, width_dip, height_dip, expanded, &settings);
    });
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

fn draw_button_accent(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    draw_button(surface, text, rect, theme, selected);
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
                surface.fill_rounded_rect(x, y, bar_w, fill_h, 2.0, color);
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
    if settings.game_overlay_enabled && !LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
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
        surface.draw_text("HUD", 28, 8, 40, theme.accent, true);
        surface.draw_text(
            &format!("{cpu}  ·  {gpu}  ·  {ram}  ·  {disk}"),
            28,
            26,
            width_dip - 40,
            theme.text,
            false,
        );
        return;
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
        surface.draw_text(&slim_lbl, 26, 7, width_dip - 32, theme.text, true);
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
        ("FOCUS COMPLETE".to_owned(), recap, false)
    } else if let Some(bt) = bt_alert
        && !bt.is_empty()
    {
        ("BLUETOOTH".to_owned(), bt, false)
    } else if let Some(alert) = alert_text
        && !alert.is_empty()
    {
        ("AUDIO".to_owned(), alert, false)
    } else if timer_finished {
        (
            "TIMER FINISHED".to_owned(),
            "Tap to restart".to_owned(),
            true,
        )
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH && stopwatch_running {
        (
            "STOPWATCH".to_owned(),
            format!("Elapsed {}", format_stopwatch(elapsed_seconds)),
            false,
        )
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO && focus_running {
        (
            match focus_phase {
                FocusPhase::Focus => "FOCUS SESSION".to_owned(),
                FocusPhase::Break => "BREAK".to_owned(),
            },
            format!("Remaining {}", format_timer(focus_remaining)),
            false,
        )
    } else if timer_running {
        (
            "TIMER".to_owned(),
            format!("Remaining {}", format_timer(remaining_seconds)),
            false,
        )
    } else if snaps.media.availability == Availability::Ready {
        (
            media_title(&snaps.media, strings),
            truncate_text(
                if snaps.media.artist.is_empty() {
                    strings.tap_to_open
                } else {
                    &snaps.media.artist
                },
                24,
            ),
            false,
        )
    } else if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        let active = match (snaps.privacy.camera_active, snaps.privacy.microphone_active) {
            (true, true) => "CAM + MIC ACTIVE",
            (true, false) => "CAMERA ACTIVE",
            (false, true) => "MICROPHONE ACTIVE",
            (false, false) => unreachable!(),
        };
        ("SUPERIOR ISLAND".to_owned(), active.to_owned(), true)
    } else {
        (
            calendar::format_clock(now_local, settings.clock_24h, false),
            calendar::format_short_date(now_local),
            false,
        )
    };

    let right_reserve = if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready
    {
        60
    } else {
        16
    };
    let text_w = (width_dip - 32 - right_reserve).max(90);
    surface.draw_text(&truncate_text(&title, 20), 32, 6, text_w, theme.text, true);
    surface.draw_text(
        &truncate_text(&subtitle, 22),
        32,
        25,
        text_w + 8,
        if warn_sub { theme.warning } else { theme.muted },
        false,
    );

    if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready {
        let temp = weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
        surface.draw_text(&temp, width_dip - 54, 15, 44, theme.accent, true);
    }

    if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        surface.fill_circle((width_dip - 12) as f32, 24.0, 4.0, theme.warning);
    } else if settings.respect_dnd && snaps.dnd.active {
        surface.fill_circle((width_dip - 12) as f32, 24.0, 3.5, theme.accent);
    }
    let _ = height_dip;
}

fn paint_lookup_overlay(
    surface: &mut DrawSurface<'_>,
    theme: theme::Theme,
    strings: &i18n::Strings,
) {
    surface.draw_text("COMMAND & LOOKUP", 42, 11, 240, theme.accent, true);
    draw_button(surface, strings.hide, LOOKUP_CLOSE_BUTTON, theme, false);
    surface.fill_rounded_rect(20, 46, 332, 30, 8.0, theme.background);
    surface.draw_rounded_rect(RectStrokeSpec {
        x: 20,
        y: 46,
        width: 332,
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
        &truncate_text(&display, 42),
        28,
        53,
        316,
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
            "LIVE CALCULATOR / CONVERTER (=)",
            20,
            86,
            360,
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
        surface.fill_rounded_rect(20, 114, 412, 60, 10.0, theme.background);
        surface.draw_text(&truncate_text(&preview, 48), 32, 134, 388, theme.text, true);
        surface.draw_text(
            "Press Enter to copy result & open Calculator.",
            20,
            186,
            412,
            theme.muted,
            false,
        );
        return;
    }

    if let Some(app_q) = input.strip_prefix('>') {
        surface.draw_text(
            "APPS & SETTINGS LAUNCHER (>)",
            20,
            86,
            360,
            theme.accent,
            true,
        );
        let matches = search_targets(launch_index(), app_q, 4);
        if matches.is_empty() {
            surface.draw_text(
                "No Start Menu app or setting matched.",
                20,
                116,
                412,
                theme.muted,
                false,
            );
        } else {
            for (idx, item) in matches.iter().enumerate() {
                let ry = 112 + idx as i32 * 26;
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
                    ButtonRect::new(352, ry, 80, 22),
                    theme,
                    false,
                );
            }
            surface.draw_text(
                "Enter launches top match · PIN adds to File Shelf",
                20,
                224,
                412,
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
                "RECENT LOOKUPS (MEMORY ONLY)",
                20,
                86,
                280,
                theme.muted,
                true,
            );
            draw_button(surface, strings.clear, LOOKUP_CLEAR_BUTTON, theme, false);
            if snap.recent.is_empty() {
                surface.draw_text(
                    "Type word (Dict/Wiki), =math, >app, or @city London.",
                    20,
                    124,
                    412,
                    theme.text,
                    false,
                );
            } else {
                for (idx, item) in snap.recent.iter().enumerate() {
                    let row_y = 112 + idx as i32 * 24;
                    draw_button(
                        surface,
                        &truncate_text(
                            &format!("{} ({}) - {}", item.title, item.source, item.definition),
                            52,
                        ),
                        ButtonRect::new(20, row_y, 412, 20),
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
                110,
                412,
                theme.text,
                false,
            );
        }
        LookupStatus::Found => {
            surface.draw_text(
                &truncate_text(&format!("{} [{}]", snap.title, snap.source), 44),
                20,
                92,
                412,
                theme.accent,
                true,
            );
            if !snap.subtitle.is_empty() {
                surface.draw_text(
                    &truncate_text(&snap.subtitle, 52),
                    20,
                    112,
                    412,
                    theme.muted,
                    false,
                );
            }
            surface.fill_rounded_rect(20, 134, 412, 76, 8.0, theme.background);
            let chars: Vec<char> = snap.definition.chars().collect();
            let line1: String = chars.iter().take(56).collect();
            let line2: String = chars.iter().skip(56).take(56).collect();
            let line3: String = chars.iter().skip(112).take(56).collect();
            surface.draw_text(&line1, 28, 140, 396, theme.text, false);
            if !line2.is_empty() {
                surface.draw_text(&line2, 28, 159, 396, theme.text, false);
            }
            if !line3.is_empty() {
                surface.draw_text(&truncate_text(&line3, 52), 28, 178, 396, theme.text, false);
            }
            if !snap.example.is_empty() {
                surface.draw_text(
                    &truncate_text(&format!("Ex: {}", snap.example), 56),
                    20,
                    220,
                    412,
                    theme.muted,
                    false,
                );
            }
        }
        LookupStatus::NotFound => {
            surface.draw_text(
                &format!("No dictionary or Wikipedia match for \"{}\".", snap.query),
                20,
                110,
                412,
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
    if let Some(art) = snaps.media.art.as_ref() {
        surface.draw_bgra_thumbnail(ThumbnailSpec {
            x: 20,
            y: 82,
            width: 58,
            height: 58,
            img_w: art.width,
            img_h: art.height,
            bgra_top_down: &art.bgra,
        });
    } else {
        surface.fill_rounded_rect(20, 82, 58, 58, 10.0, theme.background);
        surface.draw_circle(49.0, 111.0, 17.0, 2.0, theme.muted);
        surface.fill_circle(49.0, 111.0, 5.0, theme.accent);
    }

    let lyrics_view = MEDIA_LYRICS_VIEW.load(Ordering::SeqCst);
    draw_button_accent(
        surface,
        if lyrics_view {
            "BACK"
        } else {
            strings.lyrics_btn
        },
        MEDIA_LYR_BUTTON,
        theme,
        lyrics_view,
    );

    if lyrics_view {
        if settings.lyrics_enabled {
            draw_button(surface, strings.clear, MEDIA_LYR_CLR_BUTTON, theme, false);
            draw_button(surface, "-100ms", MEDIA_LYR_OFFSET_DEC, theme, false);
            draw_button(surface, "+100ms", MEDIA_LYR_OFFSET_INC, theme, false);
        }
        surface.draw_text(
            &media_title(&snaps.media, strings),
            88,
            106,
            344,
            theme.text,
            true,
        );
        surface.draw_text(
            &truncate_text(
                if snaps.media.artist.is_empty() {
                    "Artist unavailable"
                } else {
                    &snaps.media.artist
                },
                42,
            ),
            88,
            124,
            344,
            theme.muted,
            false,
        );
        if !settings.lyrics_enabled {
            surface.draw_text(
                "Live lyrics are off (privacy default).",
                88,
                148,
                344,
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
            let live_pos = interpolated_position_ms(&snaps.media, current_windows_ticks());
            match snaps.lyrics.status {
                LyricsStatus::Fetching => {
                    surface.draw_text(
                        "Fetching lyrics from lrclib.net...",
                        22,
                        162,
                        410,
                        theme.muted,
                        false,
                    );
                }
                LyricsStatus::NotFound | LyricsStatus::Idle | LyricsStatus::Disabled => {
                    surface.draw_text(
                        "No synchronized lyrics found for track.",
                        22,
                        162,
                        410,
                        theme.muted,
                        false,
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
                    surface.draw_text(
                        &truncate_text(prev_txt, 50),
                        22,
                        148,
                        410,
                        theme.muted,
                        false,
                    );
                    surface.draw_text(
                        &truncate_text(cur_txt, 44),
                        22,
                        168,
                        410,
                        theme.accent,
                        true,
                    );
                    surface.draw_text(
                        &truncate_text(next_txt, 50),
                        22,
                        190,
                        410,
                        theme.muted,
                        false,
                    );
                }
            }
        }
        let toggle_label = match snaps.media.playback {
            PlaybackState::Playing => "PAUSE",
            PlaybackState::Paused | PlaybackState::Stopped => "PLAY",
            PlaybackState::Unknown => "PLAY / PAUSE",
        };
        draw_button(
            surface,
            "PREV",
            ButtonRect::new(20, 214, 128, 32),
            theme,
            false,
        );
        draw_button(
            surface,
            toggle_label,
            ButtonRect::new(162, 214, 128, 32),
            theme,
            snaps.media.playback == PlaybackState::Playing,
        );
        draw_button(
            surface,
            "NEXT",
            ButtonRect::new(304, 214, 128, 32),
            theme,
            false,
        );
        return;
    }

    draw_button(
        surface,
        "AUTO",
        ButtonRect::new(86, 82, 42, 20),
        theme,
        snaps.media.sources.len() <= 1,
    );
    for (idx, src) in snaps.media.sources.iter().take(2).enumerate() {
        let bx = 132 + idx as i32 * 66;
        draw_button(
            surface,
            &truncate_text(&src.label, 8),
            ButtonRect::new(bx, 82, 62, 20),
            theme,
            src.aumid == snaps.media.source_id && snaps.media.sources.len() > 1,
        );
    }
    draw_button(
        surface,
        "SHUF",
        MEDIA_SHUFFLE_BUTTON,
        theme,
        snaps.media.shuffle == Some(true),
    );
    let rpt_label = match snaps.media.repeat_mode {
        Some(RepeatMode::Track) => "RPT:1",
        Some(RepeatMode::List) => "RPT:A",
        _ => "RPT",
    };
    draw_button(
        surface,
        rpt_label,
        MEDIA_REPEAT_BUTTON,
        theme,
        matches!(
            snaps.media.repeat_mode,
            Some(RepeatMode::Track | RepeatMode::List)
        ),
    );

    let playback = match snaps.media.playback {
        PlaybackState::Playing => "Playing",
        PlaybackState::Paused => "Paused",
        PlaybackState::Stopped => "Stopped",
        PlaybackState::Unknown => strings.now_playing,
    };
    let artist = if snaps.media.artist.is_empty() {
        "Artist unavailable"
    } else {
        &snaps.media.artist
    };
    surface.draw_text(
        &media_title(&snaps.media, strings),
        88,
        106,
        344,
        theme.text,
        true,
    );
    surface.draw_text(
        &truncate_text(&format!("{playback} · {artist}"), 44),
        88,
        125,
        344,
        theme.muted,
        false,
    );

    let live_pos = interpolated_position_ms(&snaps.media, current_windows_ticks());
    let frac = timeline_fraction(live_pos, snaps.media.duration_ms);
    surface.fill_rounded_rect(20, 152, 412, 6, 3.0, theme.background);
    let fill_w = (412.0 * frac).round() as i32;
    if fill_w > 0 {
        surface.fill_rounded_rect(20, 152, fill_w.max(4), 6, 3.0, theme.accent);
    }
    if snaps.media.duration_ms > 0 {
        surface.fill_circle(20.0 + 412.0 * frac, 155.0, 5.0, theme.text);
    }

    surface.draw_text(
        &format_duration_ms(live_pos),
        20,
        163,
        52,
        theme.muted,
        false,
    );
    surface.draw_text(
        &format_duration_ms(snaps.media.duration_ms),
        388,
        163,
        48,
        theme.muted,
        false,
    );
    paint_spectrum(
        surface,
        settings.spectrum_style,
        &snaps.spectrum,
        ButtonRect::new(78, 163, 302, 18),
        theme,
    );

    let toggle_label = match snaps.media.playback {
        PlaybackState::Playing => "PAUSE",
        PlaybackState::Paused | PlaybackState::Stopped => "PLAY",
        PlaybackState::Unknown => "PLAY / PAUSE",
    };
    draw_button(
        surface,
        "PREVIOUS",
        ButtonRect::new(20, 188, 128, 34),
        theme,
        false,
    );
    draw_button(
        surface,
        toggle_label,
        ButtonRect::new(162, 188, 128, 34),
        theme,
        snaps.media.playback == PlaybackState::Playing,
    );
    draw_button(
        surface,
        "NEXT",
        ButtonRect::new(304, 188, 128, 34),
        theme,
        false,
    );

    if !settings.onboarding_completed {
        surface.draw_text(strings.onboarding_msg, 20, 238, 336, theme.muted, false);
        draw_button(
            surface,
            strings.got_it,
            ONBOARDING_GOT_IT_BUTTON,
            theme,
            true,
        );
    } else {
        let footer = format!(
            "Source: {} · Spectrum: {} · Ctrl+Alt+M Mic Mute",
            if snaps.media.source_label.is_empty() {
                "Auto"
            } else {
                &snaps.media.source_label
            },
            settings.spectrum_style.label()
        );
        surface.draw_text(&footer, 20, 238, 412, theme.muted, false);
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

    draw_button(surface, "<", CAL_PREV_BUTTON, theme, false);
    surface.draw_centered_text(
        &format!("{} {}", calendar::month_full_name(view_month), view_year),
        44,
        82,
        144,
        20,
        theme.text,
    );
    draw_button(surface, ">", CAL_NEXT_BUTTON, theme, false);

    for (col, label) in calendar::weekday_headers(settings.first_day_monday)
        .iter()
        .enumerate()
    {
        surface.draw_centered_text(label, 18 + col as i32 * 28, 105, 24, 16, theme.muted);
    }
    for (idx, cell) in grid.iter().enumerate() {
        let col = (idx % 7) as i32;
        let row = (idx / 7) as i32;
        let cx = 18 + col * 28;
        let cy = 123 + row * 21;
        if cell.is_today {
            surface.fill_rounded_rect(cx, cy, 24, 18, 6.0, theme.accent);
        } else if cell.has_task {
            surface.draw_rounded_rect(RectStrokeSpec {
                x: cx,
                y: cy,
                width: 24,
                height: 18,
                radius: 5.0,
                stroke_width: 1.5,
                rgb: theme.accent,
            });
        }
        let fg = if cell.is_today {
            theme.surface
        } else if cell.in_month {
            theme.text
        } else {
            theme.muted
        };
        surface.draw_centered_text(&cell.day.to_string(), cx, cy, 24, 18, fg);
    }

    surface.fill_rounded_rect(228, 82, 206, 68, 10.0, theme.background);
    surface.draw_text(strings.weather_label, 236, 86, 140, theme.accent, true);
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
        surface.draw_text("Weather off (opt-in)", 236, 104, 190, theme.muted, false);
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
        surface.draw_text(
            &truncate_text(&status_line, 26),
            236,
            105,
            190,
            theme.text,
            false,
        );
        let city_lbl = if settings.weather_city.trim().is_empty() {
            "SET CITY".to_owned()
        } else {
            truncate_text(&settings.weather_city, 14)
        };
        draw_button(surface, &city_lbl, PLAN_WEATHER_CITY_BUTTON, theme, false);
        draw_button(surface, "SYNC", PLAN_WEATHER_REFRESH_BUTTON, theme, false);
    }

    surface.fill_rounded_rect(228, 154, 206, 106, 10.0, theme.background);
    let (open_cnt, done_cnt) = calendar::open_and_done_task_counts(&tasks_text);
    surface.draw_text(
        &format!("TASKS: {open_cnt} open · {done_cnt} done"),
        236,
        158,
        192,
        theme.accent,
        true,
    );
    let rows = tasks::parse_checklist_rows(&tasks_text, 3);
    if rows.is_empty() {
        surface.draw_text(
            "No open checklist tasks.",
            236,
            182,
            190,
            theme.muted,
            false,
        );
    } else {
        for (idx, row) in rows.iter().enumerate() {
            let ry = 176 + idx as i32 * 18;
            let mark = if row.done { "[x]" } else { "[ ]" };
            let fg = if row.done { theme.muted } else { theme.text };
            surface.draw_text(
                &truncate_text(&format!("{mark} {}", row.label), 25),
                236,
                ry,
                192,
                fg,
                false,
            );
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
        "+ QUICK TASK".to_owned()
    };
    draw_button(
        surface,
        &truncate_text(&add_lbl, 16),
        PLAN_ADD_TASK_BUTTON,
        theme,
        PLAN_ADD_ACTIVE.load(Ordering::SeqCst),
    );
    draw_button(surface, "EDIT", PLAN_NOTES_BUTTON, theme, false);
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
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let page = TOOL_PAGE.load(Ordering::SeqCst);
    for (label, bx, bw, idx) in [
        (strings.calc_label, 20, 78, TOOL_CALC),
        (strings.convert_label, 102, 78, TOOL_CONV),
        (strings.color_label, 184, 78, TOOL_COLOR),
        ("SHOT/OCR", 266, 82, TOOL_SHOT_OCR),
        (strings.qr_label, 352, 80, TOOL_QR),
    ] {
        draw_button(
            surface,
            label,
            ButtonRect::new(bx, 82, bw, 24),
            theme,
            page == idx,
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
            surface.fill_rounded_rect(20, 114, 328, 30, 8.0, theme.background);
            if typing {
                surface.draw_rounded_rect(RectStrokeSpec {
                    x: 20,
                    y: 114,
                    width: 328,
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
                &truncate_text(&input_txt, 38),
                28,
                120,
                312,
                if calc.input.is_empty() {
                    theme.muted
                } else {
                    theme.text
                },
                false,
            );
            draw_button(surface, "=", ButtonRect::new(354, 114, 78, 30), theme, true);

            draw_button(
                surface,
                "200+10%",
                ButtonRect::new(20, 150, 106, 26),
                theme,
                false,
            );
            draw_button(
                surface,
                "1250*15%",
                ButtonRect::new(132, 150, 106, 26),
                theme,
                false,
            );
            draw_button(
                surface,
                "2^10",
                ButtonRect::new(244, 150, 104, 26),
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
                ButtonRect::new(354, 150, 78, 26),
                theme,
                !calc.output.is_empty(),
            );

            surface.draw_text(
                "RECENT EXPRESSIONS (click copies result)",
                20,
                184,
                380,
                theme.muted,
                false,
            );
            for (idx, entry) in calc.history.iter().take(3).enumerate() {
                let ry = 202 + idx as i32 * 18;
                surface.draw_text(
                    &truncate_text(&format!("{} = {}", entry.expr, entry.result), 48),
                    24,
                    ry,
                    404,
                    theme.text,
                    false,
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
                &format!("CAT: {}", category.label()),
                ButtonRect::new(20, 114, 136, 26),
                theme,
                true,
            );
            draw_button(
                surface,
                "VAL -",
                ButtonRect::new(164, 114, 84, 26),
                theme,
                false,
            );
            draw_button(
                surface,
                "VAL +",
                ButtonRect::new(256, 114, 84, 26),
                theme,
                false,
            );
            draw_button(
                surface,
                "RESET",
                ButtonRect::new(348, 114, 84, 26),
                theme,
                false,
            );

            let rows = converter_rows(category, val);
            for (idx, row) in rows.iter().take(4).enumerate() {
                let ry = 148 + idx as i32 * 28;
                surface.fill_rounded_rect(20, ry, 412, 24, 6.0, theme.background);
                surface.draw_text(
                    &truncate_text(&row.title, 34),
                    28,
                    ry + 3,
                    250,
                    theme.text,
                    true,
                );
                surface.draw_text(
                    &truncate_text(&row.subtitle, 22),
                    282,
                    ry + 4,
                    144,
                    theme.muted,
                    false,
                );
            }
        }
        TOOL_COLOR => {
            draw_button(
                surface,
                "PICK SCREEN COLOR",
                ButtonRect::new(20, 116, 190, 28),
                theme,
                true,
            );
            draw_button(
                surface,
                "COPY HEX",
                ButtonRect::new(218, 116, 104, 28),
                theme,
                false,
            );
            draw_button(
                surface,
                "COPY RGB",
                ButtonRect::new(328, 116, 104, 28),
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
                surface.fill_rounded_rect(20, 156, 86, 86, 12.0, rgb);
                surface.draw_text(&c.hex, 120, 158, 220, theme.accent, true);
                surface.draw_text(&c.rgb_css, 120, 180, 300, theme.text, false);
                surface.draw_text(&c.hsl_css, 120, 200, 300, theme.muted, false);
                surface.draw_text(
                    &format!(
                        "WCAG Contrast: {}  ·  {}",
                        c.contrast_white, c.contrast_black
                    ),
                    120,
                    222,
                    312,
                    theme.text,
                    false,
                );
            } else {
                surface.draw_text(
                    "Arrow keys nudge 1px · Click picks & copies #HEX.",
                    20,
                    166,
                    412,
                    theme.muted,
                    false,
                );
            }
        }
        TOOL_SHOT_OCR => {
            draw_button(
                surface,
                "REGION SCREENSHOT",
                ButtonRect::new(20, 116, 202, 30),
                theme,
                true,
            );
            draw_button(
                surface,
                "REGION OCR TEXT",
                ButtonRect::new(230, 116, 202, 30),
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
                "LATEST CAPTURE / WINDOWS OFFLINE OCR",
                20,
                158,
                290,
                theme.accent,
                true,
            );
            draw_button(
                surface,
                "COPY OCR",
                ButtonRect::new(324, 154, 108, 24),
                theme,
                false,
            );
            surface.fill_rounded_rect(20, 184, 412, 72, 8.0, theme.background);
            let body = if !ocr_txt.is_empty() {
                ocr_txt
            } else if !shot_msg.is_empty() {
                shot_msg
            } else {
                "Screenshots save to Pictures\\SuperiorIsland + Clipboard + Shelf.".to_owned()
            };
            surface.draw_text(&truncate_text(&body, 96), 28, 194, 396, theme.text, false);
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
                ButtonRect::new(20, 116, 190, 26),
                theme,
                true,
            );
            surface.draw_text("PURE-RUST ISO 18004 QR", 20, 152, 230, theme.accent, true);
            surface.draw_text(
                &truncate_text(&payload, 64),
                20,
                174,
                270,
                theme.text,
                false,
            );
            surface.draw_text(
                "Up to 134 bytes encoded completely offline.",
                20,
                214,
                270,
                theme.muted,
                false,
            );
            if let Some(matrix) = qr::encode_qr(payload.as_bytes()) {
                render_qr_matrix(surface, &matrix, 306, 114, 128);
            } else {
                surface.draw_text("Text >134B", 312, 160, 116, theme.warning, false);
            }
        }
        _ => {}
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
    let status_hint = if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
        "Could not save settings."
    } else if page == STYLE_PAGE_OPTIONS && STARTUP_SETTING_ERROR.load(Ordering::SeqCst) {
        "Could not update startup setting."
    } else if page == STYLE_PAGE_COLORS {
        "Palettes, dynamic accent & DWM backdrop"
    } else if page == STYLE_PAGE_OPTIONS {
        "Behavior, shape, audio visualizer & feeds"
    } else if page == STYLE_PAGE_PREFS {
        "Motion, monitors, persistence & clock"
    } else {
        "Docking edge, hover open, RAM trim, Focus & AI Agents"
    };
    surface.draw_text(status_hint, 18, 112, 416, theme.muted, false);

    if page == STYLE_PAGE_COLORS {
        for (index, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
            let column = (index % 4) as i32;
            let row = (index / 4) as i32;
            let x = 18 + column * 106;
            let y = 134 + row * 32;
            let selected = settings.theme.preset_name() == Some(*name);
            draw_button(
                surface,
                &name.to_uppercase(),
                ButtonRect::new(x, y, 98, 26),
                theme,
                selected,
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
            "CUSTOM ACCENT",
            STYLE_CUSTOM_ACCENT_BUTTON,
            theme,
            settings.theme.preset_name().is_none(),
        );
        draw_button(
            surface,
            &format!("BACKDROP: {}", settings.backdrop_material.label()),
            STYLE_BACKDROP_BUTTON,
            theme,
            settings.backdrop_material != BackdropMaterial::None,
        );
        surface.draw_text(
            "Blur/Acrylic renders on live desktop overlay.",
            18,
            242,
            416,
            theme.muted,
            false,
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
                "GAME HUD: ON"
            } else {
                "GAME HUD: OFF"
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
                "HOVER OPEN: ON"
            } else {
                "HOVER OPEN: OFF"
            },
            SHELL_HOVER_BUTTON,
            theme,
            settings.hover_open,
        );
        draw_button(
            surface,
            if settings.slim_on_maximized {
                "SLIM ON MAX: ON"
            } else {
                "SLIM ON MAX: OFF"
            },
            SHELL_SLIM_MAX_BUTTON,
            theme,
            settings.slim_on_maximized,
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
                "FOCUS MODE: ON"
            } else {
                "FOCUS MODE: OFF"
            },
            SHELL_FOCUS_BUTTON,
            theme,
            settings.focus_mode,
        );
        draw_button(
            surface,
            "RESET MONITOR OFFSETS",
            SHELL_RESET_OFFSET_BUTTON,
            theme,
            false,
        );
        surface.draw_text(
            "Focus defers non-urgent alerts · AI reads timestamps only.",
            18,
            240,
            416,
            theme.muted,
            false,
        );
    }
}

fn paint_overlay_surface(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expanded: bool,
    settings: &Settings,
) {
    let media = MEDIA
        .get()
        .map(MediaClient::snapshot)
        .unwrap_or_else(MediaSnapshot::no_session);
    let theme = effective_theme(settings, &media);
    let strings = i18n::strings(settings.language);
    surface.fill_rect(0, 0, width_dip, height_dip, theme.surface);

    if expanded {
        surface.fill_rounded_rect(20, 17, 12, 12, 3.0, theme.accent);
    } else {
        surface.fill_rounded_rect(15, 19, 10, 10, 3.0, theme.accent);
    }

    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) && expanded && height_dip >= 180 {
        paint_lookup_overlay(surface, theme, strings);
        return;
    }

    let snaps = ExpandedSnapshots {
        media,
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
    };

    if !expanded || height_dip < 140 {
        paint_collapsed_overlay(
            surface, width_dip, height_dip, settings, theme, &snaps, strings,
        );
        return;
    }

    surface.draw_text("SUPERIOR ISLAND", 40, 11, 210, theme.text, true);
    if settings.focus_mode {
        draw_button(
            surface,
            strings.focus_mode_label,
            ButtonRect::new(292, 11, 70, 22),
            theme,
            true,
        );
    } else if settings.respect_dnd && snaps.dnd.active {
        draw_button(
            surface,
            snaps.dnd.reason.short_label(),
            ButtonRect::new(292, 11, 70, 22),
            theme,
            true,
        );
    }
    draw_button(surface, strings.hide, HIDE_BUTTON, theme, false);
    for (idx, (label, tab)) in [
        ("MED", TAB_MEDIA),
        ("VOL", TAB_VOLUME),
        ("CLIP", TAB_CLIPBOARD),
        ("TMR", TAB_TIMER),
        ("SYS", TAB_SYSTEM),
        ("PLAN", TAB_PLAN),
        ("TLS", TAB_TOOLS),
        ("FILE", TAB_SHELF),
        ("STYLE", TAB_SETTINGS),
    ]
    .into_iter()
    .enumerate()
    {
        draw_button(
            surface,
            label,
            ButtonRect::new(12 + idx as i32 * 48, 42, 44, 26),
            theme,
            ACTIVE_TAB.load(Ordering::SeqCst) == tab,
        );
    }
    surface.fill_rect(18, 76, EXPANDED_WIDTH - 36, 1, theme.background);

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
        TAB_MEDIA => paint_media_tab(surface, settings, &snaps, strings, theme),
        TAB_VOLUME => {
            surface.fill_rounded_rect(20, 82, 204, 58, 10.0, theme.background);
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
                    format!("OUT {v} · {m}")
                }
                AudioAvailability::Unavailable => strings.output_unavailable.to_owned(),
            };
            surface.draw_text(
                &truncate_text(&vol_lbl, 22),
                26,
                84,
                192,
                theme.accent,
                true,
            );
            surface.fill_rounded_rect(26, 102, 192, 6, 3.0, theme.surface);
            if let Some(pct) = snaps.audio.volume_percent {
                let fill = (192 * pct.min(100) as i32) / 100;
                if fill > 0 {
                    surface.fill_rounded_rect(26, 102, fill.max(4), 6, 3.0, theme.accent);
                }
            }
            draw_button(
                surface,
                "-5%",
                ButtonRect::new(24, 112, 54, 24),
                theme,
                false,
            );
            draw_button(
                surface,
                if snaps.audio.muted == Some(true) {
                    "UNM"
                } else {
                    "MUTE"
                },
                ButtonRect::new(82, 112, 64, 24),
                theme,
                snaps.audio.muted == Some(true),
            );
            draw_button(
                surface,
                "+5%",
                ButtonRect::new(150, 112, 66, 24),
                theme,
                false,
            );

            surface.fill_rounded_rect(232, 82, 200, 58, 10.0, theme.background);
            let bri_lbl = snaps
                .brightness
                .percent
                .map(|p| format!("BRIGHT {p}%"))
                .unwrap_or_else(|| "BRIGHT N/A".to_owned());
            surface.draw_text(&bri_lbl, 240, 84, 184, theme.accent, true);
            surface.fill_rounded_rect(240, 102, 184, 6, 3.0, theme.surface);
            if let Some(bp) = snaps.brightness.percent {
                let fill = (184 * bp.min(100) as i32) / 100;
                if fill > 0 {
                    surface.fill_rounded_rect(240, 102, fill.max(4), 6, 3.0, theme.accent);
                }
            }
            draw_button(
                surface,
                "DIM -",
                ButtonRect::new(236, 112, 64, 24),
                theme,
                false,
            );
            draw_button(
                surface,
                "BRI +",
                ButtonRect::new(364, 112, 64, 24),
                theme,
                false,
            );

            draw_button(
                surface,
                match snaps.controls.wifi_on {
                    Some(true) => "WIFI ON",
                    Some(false) => "WIFI OFF",
                    None => "WIFI",
                },
                ButtonRect::new(20, 144, 78, 22),
                theme,
                snaps.controls.wifi_on == Some(true),
            );
            draw_button(
                surface,
                match snaps.controls.bluetooth_on {
                    Some(true) => "BT ON",
                    Some(false) => "BT OFF",
                    None => "BT",
                },
                ButtonRect::new(102, 144, 78, 22),
                theme,
                snaps.controls.bluetooth_on == Some(true),
            );
            draw_button(
                surface,
                if snaps.audio.mic_muted == Some(true) {
                    "MIC MUT"
                } else {
                    "MIC ON"
                },
                ButtonRect::new(184, 144, 82, 22),
                theme,
                snaps.audio.mic_muted == Some(true),
            );
            draw_button(
                surface,
                if snaps.controls.night_tint_on {
                    "NIGHT ON"
                } else {
                    "NIGHT"
                },
                ButtonRect::new(270, 144, 80, 22),
                theme,
                snaps.controls.night_tint_on,
            );
            draw_button(
                surface,
                if settings.focus_mode {
                    "FOCUS ON"
                } else {
                    "FOCUS"
                },
                ButtonRect::new(354, 144, 78, 22),
                theme,
                settings.focus_mode,
            );

            if snaps.audio.sessions.is_empty() {
                surface.draw_text(
                    "No active audio streams — play audio to mix per-app.",
                    20,
                    184,
                    412,
                    theme.muted,
                    false,
                );
            } else {
                for (idx, sess) in snaps.audio.sessions.iter().take(3).enumerate() {
                    let ry = 176 + idx as i32 * 24;
                    let muted_tag = if sess.muted { " [M]" } else { "" };
                    surface.draw_text(
                        &truncate_text(
                            &format!("{} {}%{muted_tag}", sess.label, sess.volume_percent),
                            28,
                        ),
                        20,
                        ry + 2,
                        236,
                        if sess.muted { theme.muted } else { theme.text },
                        false,
                    );
                    draw_button(
                        surface,
                        "-10%",
                        ButtonRect::new(264, ry, 46, 20),
                        theme,
                        false,
                    );
                    draw_button(
                        surface,
                        "+10%",
                        ButtonRect::new(314, ry, 46, 20),
                        theme,
                        false,
                    );
                    draw_button(
                        surface,
                        if sess.muted { "UNM" } else { "MUTE" },
                        ButtonRect::new(364, ry, 68, 20),
                        theme,
                        sess.muted,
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
            draw_button(
                surface,
                if snaps.clipboard.images_enabled {
                    "IMAGES ON"
                } else {
                    "IMAGES OFF"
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
                &truncate_text(&search_lbl, 14),
                CLIP_SEARCH_BUTTON,
                theme,
                CLIP_SEARCH_ACTIVE.load(Ordering::SeqCst) || !search_query.is_empty(),
            );
            draw_button(surface, strings.clear, CLIP_CLEAR_BUTTON, theme, false);

            if let Some(pin) = snaps.clipboard.pinned.first() {
                surface.fill_rounded_rect(20, 114, 372, 20, 5.0, theme.background);
                surface.draw_text(
                    &truncate_text(&format!("PIN: {pin}"), 44),
                    26,
                    116,
                    360,
                    theme.accent,
                    false,
                );
                draw_button(
                    surface,
                    "X",
                    ButtonRect::new(398, 114, 34, 20),
                    theme,
                    false,
                );
            }

            let list_top = if snaps.clipboard.pinned.is_empty() {
                116
            } else {
                138
            };
            if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
                surface.draw_text(
                    "Could not save setting.",
                    20,
                    list_top + 10,
                    412,
                    theme.warning,
                    false,
                );
            } else if !snaps.clipboard.enabled {
                surface.draw_text(
                    strings.clipboard_off_msg,
                    20,
                    list_top + 14,
                    412,
                    theme.muted,
                    false,
                );
            } else if snaps.clipboard.items.is_empty() && snaps.clipboard.images.is_empty() {
                surface.draw_text(
                    strings.clipboard_empty,
                    20,
                    list_top + 14,
                    412,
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
                    let row_y = list_top + vis_idx as i32 * 20;
                    surface.draw_text(&truncate_text(item, 44), 20, row_y, 338, theme.text, false);
                    draw_button(
                        surface,
                        "PIN",
                        ButtonRect::new(364, row_y, 32, 18),
                        theme,
                        false,
                    );
                    draw_button(
                        surface,
                        "X",
                        ButtonRect::new(400, row_y, 32, 18),
                        theme,
                        false,
                    );
                }
                if let Some(image) = snaps.clipboard.images.first() {
                    surface.draw_bgra_thumbnail(ThumbnailSpec {
                        x: 20,
                        y: 198,
                        width: 52,
                        height: 34,
                        img_w: image.thumb_w,
                        img_h: image.thumb_h,
                        bgra_top_down: &image.thumb_bgra,
                    });
                    surface.draw_text(
                        &format!("Image {}x{} (memory only)", image.width, image.height),
                        80,
                        206,
                        310,
                        theme.text,
                        false,
                    );
                    draw_button(
                        surface,
                        "X",
                        ButtonRect::new(398, 206, 34, 18),
                        theme,
                        false,
                    );
                }
            }
            surface.draw_text(
                "Password managers auto-skipped · PIN survives Clear · mem only",
                20,
                244,
                412,
                theme.muted,
                false,
            );
        }
        TAB_TIMER => {
            let countdown_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN;
            let stopwatch_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH;
            draw_button(
                surface,
                "COUNTDOWN",
                ButtonRect::new(20, 82, 128, 28),
                theme,
                countdown_selected,
            );
            draw_button(
                surface,
                "STOPWATCH",
                ButtonRect::new(161, 82, 130, 28),
                theme,
                stopwatch_selected,
            );
            draw_button(
                surface,
                "FOCUS",
                ButtonRect::new(302, 82, 130, 28),
                theme,
                TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO,
            );
            if countdown_selected {
                let timer_label = if timer_finished {
                    "00:00 - COMPLETE".to_owned()
                } else {
                    format_timer(remaining_seconds)
                };
                surface.draw_text(&timer_label, 20, 120, 412, theme.text, true);
                draw_button(
                    surface,
                    "5 MIN",
                    ButtonRect::new(20, 148, 128, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "10 MIN",
                    ButtonRect::new(161, 148, 130, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "25 MIN",
                    ButtonRect::new(302, 148, 130, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "- 1 MIN",
                    ButtonRect::new(20, 186, 128, 38),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    if timer_finished {
                        "RESTART"
                    } else if timer_running {
                        "PAUSE"
                    } else {
                        "START"
                    },
                    ButtonRect::new(161, 186, 130, 38),
                    theme,
                    timer_running,
                );
                draw_button(
                    surface,
                    "+ 1 MIN",
                    ButtonRect::new(302, 186, 130, 38),
                    theme,
                    false,
                );
            } else if stopwatch_selected {
                surface.draw_text(
                    &format_stopwatch(elapsed_seconds),
                    20,
                    132,
                    412,
                    theme.text,
                    true,
                );
                draw_button(
                    surface,
                    "LAP",
                    ButtonRect::new(20, 172, 128, 36),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "RESET",
                    ButtonRect::new(161, 172, 130, 36),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    if stopwatch_running {
                        "PAUSE"
                    } else {
                        "START / RESUME"
                    },
                    ButtonRect::new(302, 172, 130, 36),
                    theme,
                    stopwatch_running,
                );
                let laps: Vec<String> = with_stopwatch(|sw| {
                    sw.laps()
                        .iter()
                        .enumerate()
                        .map(|(i, s)| format!("L{}: {}", i + 1, format_stopwatch(*s)))
                        .collect()
                });
                let lap_line = if laps.is_empty() {
                    "Click LAP while running to record split times.".to_owned()
                } else {
                    laps.join("  ·  ")
                };
                surface.draw_text(
                    &truncate_text(&lap_line, 54),
                    20,
                    222,
                    412,
                    theme.muted,
                    false,
                );
            } else {
                let title = match focus_phase {
                    FocusPhase::Focus => format!("FOCUS {}/4", completed_focus_sessions % 4 + 1),
                    FocusPhase::Break if completed_focus_sessions.is_multiple_of(4) => {
                        "LONG BREAK".to_owned()
                    }
                    FocusPhase::Break => "SHORT BREAK".to_owned(),
                };
                surface.draw_text(&title, 20, 128, 412, theme.accent, true);
                surface.draw_text(
                    &format_timer(focus_remaining),
                    20,
                    148,
                    412,
                    theme.text,
                    false,
                );
                draw_button(
                    surface,
                    "RESET",
                    ButtonRect::new(70, 178, 130, 38),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    if focus_running { "PAUSE" } else { "START" },
                    ButtonRect::new(246, 178, 130, 38),
                    theme,
                    focus_running,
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
            surface.draw_text(&cpu_pct, 20, 82, 120, theme.accent, true);
            surface.draw_text(&gpu_pct, 160, 82, 120, theme.accent, true);
            let net_txt = match (
                snaps.system.download_bytes_per_second,
                snaps.system.upload_bytes_per_second,
            ) {
                (Some(d), Some(u)) => {
                    format!("NET {}/{}", format_network_rate(d), format_network_rate(u))
                }
                _ => "NET --".to_owned(),
            };
            surface.draw_text(
                &truncate_text(&net_txt, 18),
                300,
                82,
                132,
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
                    y: 102,
                    w: 132,
                    h: 34,
                    color: theme.accent,
                    bg: theme.background,
                },
            );
            render_sparkline(
                surface,
                &gpu_hist,
                SparklineSpec {
                    x: 160,
                    y: 102,
                    w: 132,
                    h: 34,
                    color: theme.warning,
                    bg: theme.background,
                },
            );
            render_sparkline(
                surface,
                &net_hist,
                SparklineSpec {
                    x: 300,
                    y: 102,
                    w: 132,
                    h: 34,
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
                &truncate_text(&lock_status, 56),
                20,
                144,
                412,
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
                &truncate_text(&privacy_text, 56),
                20,
                164,
                412,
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
                "BT: no connected devices · Enable AI Agents in STYLE->SHELL".to_owned()
            };
            surface.draw_text(
                &truncate_text(&bottom_info, 56),
                20,
                186,
                412,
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
            draw_button(surface, "RESET", WATER_RESET_BUTTON, theme, false);
        }
        TAB_PLAN => paint_plan_tab(surface, settings, &snaps, strings, theme),
        TAB_TOOLS => paint_tools_tab(surface, &snaps, strings, theme),
        TAB_SHELF => {
            draw_button(surface, strings.paste, SHELF_PASTE_BUTTON, theme, false);
            draw_button(surface, strings.notes, SHELF_NOTES_BUTTON, theme, false);
            draw_button(surface, "PIN APP", SHELF_PIN_APP_BUTTON, theme, false);
            draw_button(
                surface,
                strings.lan_drop_label,
                SHELF_LANDROP_BUTTON,
                theme,
                snaps.lan_drop.active,
            );
            draw_button(surface, strings.clear, SHELF_CLEAR_BUTTON, theme, false);

            let row_w = if snaps.lan_drop.active { 260 } else { 370 };
            if snaps.shelf_items.is_empty() {
                surface.draw_text(strings.shelf_drop_hint, 20, 134, row_w, theme.text, false);
                surface.draw_text(
                    "Drag files out onto Chrome/Explorer/Discord!",
                    20,
                    158,
                    row_w,
                    theme.muted,
                    false,
                );
            } else {
                for (index, item) in snaps.shelf_items.iter().enumerate() {
                    let row_y = 120 + index as i32 * 24;
                    draw_button(
                        surface,
                        &truncate_text(&item.label(), if snaps.lan_drop.active { 28 } else { 42 }),
                        ButtonRect::new(20, row_y, row_w, 20),
                        theme,
                        false,
                    );
                    draw_button(
                        surface,
                        "X",
                        ButtonRect::new(20 + row_w + 6, row_y, 32, 20),
                        theme,
                        false,
                    );
                }
            }

            if snaps.lan_drop.active {
                if let Some(matrix) = qr::encode_qr(snaps.lan_drop.url.as_bytes()) {
                    render_qr_matrix(surface, &matrix, 336, 114, 96);
                }
                draw_button(
                    surface,
                    "COPY LAN URL",
                    ButtonRect::new(296, 214, 136, 24),
                    theme,
                    true,
                );
                surface.draw_text(
                    &truncate_text(
                        &format!(
                            "Rx {} · {}",
                            snaps.lan_drop.uploaded_count, snaps.lan_drop.last_event
                        ),
                        36,
                    ),
                    20,
                    244,
                    412,
                    theme.accent,
                    false,
                );
            } else if SHELF_OPEN_ERROR.load(Ordering::SeqCst) {
                surface.draw_text(
                    "Could not open or copy that item.",
                    20,
                    244,
                    412,
                    theme.warning,
                    false,
                );
            } else {
                let mode = if settings.shelf_persist {
                    "Saved locally in shelf.json · Drag item out or click to open."
                } else {
                    "Memory-only shelf · Drag file out onto any app · X removes."
                };
                surface.draw_text(mode, 20, 244, 412, theme.muted, false);
            }
        }
        TAB_SETTINGS => paint_settings_tab(surface, settings, strings, theme),
        _ => {
            ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        }
    }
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
    std::thread::sleep(std::time::Duration::from_millis(300));
    system.refresh();
    std::thread::sleep(std::time::Duration::from_millis(300));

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

fn screenshot_selftest(out_dir: &str) {
    let dir = PathBuf::from(out_dir);
    let settings = Settings::load();
    let collapsed = dir.join("collapsed.bmp");
    let expanded = dir.join("expanded.bmp");
    let hidpi = dir.join("expanded-hidpi.bmp");

    let backend_1 = render_to_bmp(&collapsed, COLLAPSED_WIDTH, COLLAPSED_HEIGHT, 96, |s| {
        paint_overlay_surface(s, COLLAPSED_WIDTH, COLLAPSED_HEIGHT, false, &settings);
    });
    let backend_2 = render_to_bmp(&expanded, EXPANDED_WIDTH, EXPANDED_HEIGHT, 96, |s| {
        paint_overlay_surface(s, EXPANDED_WIDTH, EXPANDED_HEIGHT, true, &settings);
    });
    let backend_3 = render_to_bmp(&hidpi, EXPANDED_WIDTH, EXPANDED_HEIGHT, 144, |s| {
        paint_overlay_surface(s, EXPANDED_WIDTH, EXPANDED_HEIGHT, true, &settings);
    });

    match (backend_1, backend_2, backend_3) {
        (Ok(b1), Ok(b2), Ok(b3)) => {
            println!(
                "Screenshot selftest succeeded ({b1} / {b2} / {b3}) in {}",
                dir.display()
            );
        }
        (r1, r2, r3) => {
            eprintln!("Screenshot selftest failed: {r1:?}, {r2:?}, {r3:?}");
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

    let mut settings = Settings::load();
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
        let class_name = wstr(CLASS_NAME);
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

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            PCWSTR(class_name.as_ptr()),
            w!("SuperiorIsland"),
            WS_POPUP,
            (GetSystemMetrics(SM_CXSCREEN) - dip(COLLAPSED_WIDTH)) / 2,
            dip(settings.shape.top_offset_dip()),
            dip(COLLAPSED_WIDTH),
            dip(COLLAPSED_HEIGHT),
            None,
            None,
            instance,
            None,
        )
        .unwrap_or_default();

        if hwnd.0.is_null() {
            return;
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        update_click_through_style(hwnd);
        set_window_shape(hwnd, false);
        position_overlay(hwnd);
        update_countdown_timer(hwnd);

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
            let _ = DestroyWindow(hwnd);
            return;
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
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        position_overlay(hwnd);
        update_fullscreen_state(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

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
        if ole_ok {
            OleUninitialize();
        }
        drop(mutex);
    }

    let _ = feature_modules;
}

#[cfg(test)]
mod tests {
    use super::{
        ACTIVE_TAB, COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH,
        GAME_HUD_WIDTH, TAB_MEDIA, TAB_PLAN, TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM, TAB_TOOLS,
        colorref, compute_idle_width_dip, compute_overlay_origin, compute_overlay_origin_for_edge,
        countdown_tick_interval_ms, cycle_tab, format_network_rate, format_stopwatch,
        is_shell_desktop_class, paint_overlay_surface, rect_covers_monitor, render_to_bmp,
        resolve_accent_color, rgb_from_colorref, scale_for_dpi, settings_palette_index,
        should_suppress_for_fullscreen, tab_at, window_height, window_width,
    };
    use crate::media::{MediaArt, MediaSnapshot};
    use crate::settings::{AccentMode, EdgePosition, Settings};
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
    fn idle_width_expands_cleanly_for_weather_dnd_and_game_hud() {
        let mut settings = Settings::default();
        let mut weather = WeatherSnapshot::default();
        assert_eq!(
            compute_idle_width_dip(&settings, &weather, false),
            COLLAPSED_WIDTH
        );

        settings.weather_enabled = true;
        weather.status = WeatherStatus::Ready;
        assert_eq!(compute_idle_width_dip(&settings, &weather, false), 232);
        assert_eq!(compute_idle_width_dip(&settings, &weather, true), 254);

        settings.game_overlay_enabled = true;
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
        assert_eq!(compute_overlay_origin(work, 420, 0, 0), (2670, 0));
        assert_eq!(compute_overlay_origin(work, 420, 14, -5000), (1920, 14));
        assert_eq!(compute_overlay_origin(work, 420, 8, 5000), (3420, 8));
    }

    #[test]
    fn style_palette_hit_targets_match_the_four_by_two_grid() {
        assert_eq!(settings_palette_index(18, 134), Some(0));
        assert_eq!(settings_palette_index(433, 191), Some(7));
        assert_eq!(settings_palette_index(120, 145), None);
        assert_eq!(settings_palette_index(200, 162), None);
        assert_eq!(settings_palette_index(0, 130), None);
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
        assert_eq!(tab_at(12, 42), Some(TAB_MEDIA));
        assert_eq!(tab_at(204, 68), Some(TAB_SYSTEM));
        assert_eq!(tab_at(252, 50), Some(TAB_PLAN));
        assert_eq!(tab_at(300, 50), Some(TAB_TOOLS));
        assert_eq!(tab_at(348, 50), Some(TAB_SHELF));
        assert_eq!(tab_at(396, 50), Some(TAB_SETTINGS));
        assert_eq!(tab_at(57, 50), None);
        assert_eq!(tab_at(200, 69), None);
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
            compute_overlay_origin_for_edge(work, 180, 48, EdgePosition::Top, 8, 0),
            (870, 8)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 180, 48, EdgePosition::Bottom, 8, 0),
            (870, 984)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 180, 48, EdgePosition::Left, 8, 0),
            (8, 496)
        );
        assert_eq!(
            compute_overlay_origin_for_edge(work, 180, 48, EdgePosition::Right, 8, 0),
            (1732, 496)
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
        settings.theme = Theme::named("light").unwrap();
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
        ACTIVE_TAB.store(TAB_PLAN, Ordering::SeqCst);
        let backend = render_to_bmp(&out, EXPANDED_WIDTH, EXPANDED_HEIGHT, 144, |surface| {
            paint_overlay_surface(surface, EXPANDED_WIDTH, EXPANDED_HEIGHT, true, &settings);
        })
        .unwrap();
        ACTIVE_TAB.store(TAB_TOOLS, Ordering::SeqCst);
        let out_tools = std::env::temp_dir().join("superior_island_tools_96.bmp");
        let _ = render_to_bmp(&out_tools, EXPANDED_WIDTH, EXPANDED_HEIGHT, 96, |surface| {
            paint_overlay_surface(surface, EXPANDED_WIDTH, EXPANDED_HEIGHT, true, &settings);
        });
        let _ = std::fs::remove_file(&out_tools);
        ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        assert!(!backend.is_empty());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[0..2], b"BM");
        // 452 * 1.5 = 678 px, 272 * 1.5 = 408 px => 54 + 678 * 408 * 4 = 1106550
        assert_eq!(bytes.len(), 54 + 678 * 408 * 4);
        let _ = std::fs::remove_file(&out);
    }
}
