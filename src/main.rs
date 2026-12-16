#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod brightness;
mod clipboard;
mod i18n;
mod media;
mod modules;
mod notes;
mod notifications;
mod privacy;
mod render;
mod settings;
mod shelf;
mod startup;
mod system;
mod tasks;
mod theme;
mod timer;

use audio::{AudioAction, AudioAvailability, AudioClient, AudioSnapshot};
use brightness::{BrightnessAction, BrightnessClient};
use clipboard::ClipboardClient;
use media::{Availability, MediaClient, MediaSnapshot, PlaybackState, TransportAction};
use modules::{ProviderHealthState, with_watchdog};
use notifications::{NotificationAccess, NotificationClient};
use privacy::{PrivacyClient, read_lock_keys};
use render::{
    DrawSurface, Renderer, ThumbnailSpec, adaptive_frame_interval_ms, colorref, lerp_i32,
    render_to_bmp, rgb_from_colorref, scale_for_dpi, spring_settle,
};
use settings::{MonitorFollowMode, OverlayShape, Settings};
use shelf::{FileShelf, MAX_SHELF_ITEMS};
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
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::CreateMutexW;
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
const COLLAPSED_WIDTH: i32 = 180;
const EXPANDED_WIDTH: i32 = 380;
const COLLAPSED_HEIGHT: i32 = 48;
const EXPANDED_HEIGHT: i32 = 224;
const TAB_MEDIA: u32 = 0;
const TAB_VOLUME: u32 = 1;
const TAB_CLIPBOARD: u32 = 2;
const TAB_TIMER: u32 = 3;
const TAB_SYSTEM: u32 = 4;
const TAB_SHELF: u32 = 5;
const TAB_SETTINGS: u32 = 6;
const PROVIDER_TIMER_ID: usize = 2;
const COUNTDOWN_TIMER_ID: usize = 3;
const TASK_REMINDER_TIMER_ID: usize = 4;
const ANIMATION_TIMER_ID: usize = 5;
const AUDIO_ALERT_TIMER_ID: usize = 6;
const PROVIDER_REFRESH_MS: u32 = 750;
const SYSTEM_REFRESH_MS: u32 = 1000;
const ANIMATION_DURATION_MS: u64 = 180;
const AUDIO_ALERT_MS: u32 = 2200;
const WM_FOREGROUND_CHANGED: u32 = WM_APP + 1;
const WM_SHELF_OPEN_RESULT: u32 = WM_APP + 2;
const WM_TRAY_CALLBACK: u32 = WM_APP + 3;
const WM_ACTIVATE_EXISTING: u32 = WM_APP + 5;
const WM_PROVIDER_UPDATED: u32 = WM_APP + 6;
const TRAY_ICON_ID: u32 = 1;
const TRAY_SHOW_COMMAND: usize = 1001;
const TRAY_EXIT_COMMAND: usize = 1002;
const TRAY_FOCUS_COMMAND: usize = 1003;
const TRAY_CLICK_THROUGH_COMMAND: usize = 1004;
const TIMER_MODE_COUNTDOWN: u32 = 0;
const TIMER_MODE_STOPWATCH: u32 = 1;
const TIMER_MODE_POMODORO: u32 = 2;
const STYLE_PAGE_COLORS: u32 = 0;
const STYLE_PAGE_OPTIONS: u32 = 1;
const STYLE_PAGE_PREFS: u32 = 2;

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

const HIDE_BUTTON: ButtonRect = ButtonRect::new(296, 9, 66, 26);
const ONBOARDING_GOT_IT_BUTTON: ButtonRect = ButtonRect::new(294, 197, 64, 22);
const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 86, 134, 28);
const CLIP_IMAGES_BUTTON: ButtonRect = ButtonRect::new(160, 86, 118, 28);
const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(284, 86, 78, 28);
const SHELF_NOTES_BUTTON: ButtonRect = ButtonRect::new(190, 86, 80, 28);
const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(278, 86, 84, 28);
const WATER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(22, 200, 224, 22);
const WATER_RESET_BUTTON: ButtonRect = ButtonRect::new(254, 200, 104, 22);
const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(20, 86, 108, 26);
const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(136, 86, 108, 26);
const STYLE_PREFS_BUTTON: ButtonRect = ButtonRect::new(252, 86, 108, 26);
const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(18, 200, 344, 22);
const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(18, 134, 344, 24);
const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(18, 166, 168, 24);
const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(194, 166, 168, 24);
const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(18, 198, 344, 24);
const PREFS_MOTION_BUTTON: ButtonRect = ButtonRect::new(18, 134, 168, 24);
const PREFS_CLICK_THROUGH_BUTTON: ButtonRect = ButtonRect::new(194, 134, 168, 24);
const PREFS_FOLLOW_BUTTON: ButtonRect = ButtonRect::new(18, 166, 168, 24);
const PREFS_LANG_BUTTON: ButtonRect = ButtonRect::new(194, 166, 168, 24);
const PREFS_NOTIF_BUTTON: ButtonRect = ButtonRect::new(18, 198, 168, 24);
const PREFS_OFFSET_LEFT_BUTTON: ButtonRect = ButtonRect::new(194, 198, 80, 24);
const PREFS_OFFSET_RIGHT_BUTTON: ButtonRect = ButtonRect::new(282, 198, 80, 24);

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
static AUDIO: OnceLock<AudioClient> = OnceLock::new();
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
            with_task_reminders(|reminders| reminders.replace_from_text(""));
        }
        Ok(_) => match std::fs::read_to_string(path) {
            Ok(text) => with_task_reminders(|reminders| reminders.replace_from_text(&text)),
            Err(error) => eprintln!("Could not read the task checklist for reminders: {error}"),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            with_task_reminders(|reminders| reminders.replace_from_text(""));
        }
        Err(error) => eprintln!("Could not inspect the task checklist for reminders: {error}"),
    }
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

fn show_water_notification(hwnd: HWND) {
    show_tray_notification(
        hwnd,
        "Water break",
        "Take a moment to drink some water.",
        "Could not show the water reminder notification.",
    );
}

fn show_task_notifications(hwnd: HWND, titles: &[String]) {
    if titles.is_empty() {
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

fn window_height(expanded: bool) -> i32 {
    if expanded {
        EXPANDED_HEIGHT
    } else {
        COLLAPSED_HEIGHT
    }
}

fn window_width(expanded: bool) -> i32 {
    if expanded {
        EXPANDED_WIDTH
    } else {
        COLLAPSED_WIDTH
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
        (window_width(expanded), window_height(expanded))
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

fn compute_overlay_origin(
    work: RECT,
    width_px: i32,
    top_offset_px: i32,
    x_offset_px: i32,
) -> (i32, i32) {
    let min_x = work.left;
    let max_x = (work.right - width_px).max(work.left);
    let centered = work.left + (work.right - work.left - width_px).max(0) / 2;
    let x = (centered + x_offset_px).clamp(min_x, max_x);
    (x, work.top + top_offset_px)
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
                compute_overlay_origin(work, width, top_offset, offset_px)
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
    }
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
    let click_through = !expanded
        && settings_snapshot()
            .map(|s| s.click_through_collapsed)
            .unwrap_or(false);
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

unsafe fn update_fullscreen_state(hwnd: HWND) {
    unsafe {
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
                let _ = ShowWindow(hwnd, SW_HIDE);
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
                let _ = ShowWindow(hwnd, SW_HIDE);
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
        let provider_active = matches!(active_tab, TAB_MEDIA | TAB_VOLUME | TAB_SYSTEM);
        if enabled && provider_active && IsWindowVisible(hwnd).as_bool() {
            let interval = if active_tab == TAB_SYSTEM {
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
    }
}

fn window_monitor_id(hwnd: HWND) -> isize {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize }
}

fn refresh_active_provider(hwnd: HWND) {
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
            if let Some(brightness) = BRIGHTNESS.get() {
                brightness.refresh(window_monitor_id(hwnd));
            }
        }
        TAB_SYSTEM => {
            if let Some(system) = SYSTEM.get() {
                system.refresh();
            }
            if let Some(notifications) = NOTIFICATIONS.get() {
                notifications.refresh();
            }
        }
        TAB_CLIPBOARD | TAB_TIMER | TAB_SHELF | TAB_SETTINGS => {}
        _ => ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst),
    }
}

fn tab_at(x: i32, y: i32) -> Option<u32> {
    if !(42..=70).contains(&y) {
        return None;
    }
    match x {
        12..=55 => Some(TAB_MEDIA),
        64..=107 => Some(TAB_VOLUME),
        116..=159 => Some(TAB_CLIPBOARD),
        168..=211 => Some(TAB_TIMER),
        220..=263 => Some(TAB_SYSTEM),
        272..=315 => Some(TAB_SHELF),
        324..=367 => Some(TAB_SETTINGS),
        _ => None,
    }
}

fn cycle_tab(delta: i32) -> u32 {
    let cur = ACTIVE_TAB.load(Ordering::SeqCst) as i32;
    let next = (cur + delta).rem_euclid(7) as u32;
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
        136..=162 => 0,
        168..=194 => 1,
        _ => return None,
    };
    let column = match x {
        18..=100 => 0,
        104..=186 => 1,
        190..=272 => 2,
        276..=358 => 3,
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
    let shelf = FILE_SHELF.get_or_init(|| Mutex::new(FileShelf::default()));
    let mut shelf = shelf
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    update(&mut shelf)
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

fn open_shelf_item(hwnd: HWND, index: usize) {
    let path = with_file_shelf(|shelf| shelf.items().get(index).cloned());
    if let Some(path) = path {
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
            update_active_provider_timer(hwnd, false);
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else {
            position_overlay(hwnd);
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
            update_fullscreen_state(hwnd);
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
        TAB_SHELF => notes::open(hwnd),
        _ => {}
    }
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, COUNTDOWN_TIMER_ID);
                let _ = KillTimer(hwnd, TASK_REMINDER_TIMER_ID);
                let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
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
            WM_COMMAND if (wparam.0 & 0xFFFF) == TRAY_EXIT_COMMAND => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
                toggle_overlay(hwnd);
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
                    VK_1 | VK_2 | VK_3 | VK_4 | VK_5 | VK_6 | VK_7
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
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONUP => {
                let x = unscale((lparam.0 as u16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                handle_click(hwnd, x, y);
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

unsafe fn handle_click(hwnd: HWND, x: i32, y: i32) {
    if !EXPANDED.load(Ordering::SeqCst) {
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
        ACTIVE_TAB.store(tab, Ordering::SeqCst);
        unsafe {
            update_active_provider_timer(hwnd, true);
            update_countdown_timer(hwnd);
        }
        return;
    }

    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA
            if !settings_snapshot().is_some_and(|s| s.onboarding_completed)
                && ONBOARDING_GOT_IT_BUTTON.contains(x, y) =>
        {
            let _ = update_saved_settings(|s| s.onboarding_completed = true);
        }
        TAB_MEDIA if (153..=191).contains(&y) => {
            if let Some(media) = MEDIA.get() {
                let action = if (22..122).contains(&x) {
                    Some(TransportAction::Previous)
                } else if (140..240).contains(&x) {
                    Some(TransportAction::TogglePlayback)
                } else if (258..358).contains(&x) {
                    Some(TransportAction::Next)
                } else {
                    None
                };
                if let Some(action) = action {
                    media.transport(action);
                }
            }
        }
        TAB_VOLUME if (153..=191).contains(&y) => {
            if let Some(audio) = AUDIO.get() {
                let action = if (22..122).contains(&x) {
                    Some(AudioAction::Down)
                } else if (140..240).contains(&x) {
                    Some(AudioAction::ToggleMute)
                } else if (258..358).contains(&x) {
                    Some(AudioAction::Up)
                } else {
                    None
                };
                if let Some(action) = action {
                    audio.action(action);
                }
            }
        }
        TAB_VOLUME if (198..=222).contains(&y) => {
            if let Some(brightness) = BRIGHTNESS.get() {
                if (22..122).contains(&x) {
                    brightness.action(window_monitor_id(hwnd), BrightnessAction::Down);
                } else if (258..358).contains(&x) {
                    brightness.action(window_monitor_id(hwnd), BrightnessAction::Up);
                }
            }
        }
        TAB_CLIPBOARD if CLIP_CAPTURE_BUTTON.contains(x, y) => {
            if let Some(clipboard) = CLIPBOARD.get() {
                let enabled = clipboard.snapshot().enabled;
                let _ = save_clipboard_setting(!enabled);
            }
        }
        TAB_CLIPBOARD if CLIP_IMAGES_BUTTON.contains(x, y) => {
            if let Some(clipboard) = CLIPBOARD.get() {
                let enabled = clipboard.snapshot().images_enabled;
                let _ = save_clipboard_images_setting(!enabled);
            }
        }
        TAB_CLIPBOARD if CLIP_CLEAR_BUTTON.contains(x, y) => {
            if let Some(clipboard) = CLIPBOARD.get() {
                clipboard.clear();
            }
        }
        TAB_CLIPBOARD if (120..=196).contains(&y) => {
            if let Some(clipboard) = CLIPBOARD.get() {
                let snap = clipboard.snapshot();
                let image_rows = snap.images.len().min(1);
                if image_rows > 0 && y >= 162 {
                    if x >= 326 {
                        clipboard.delete_image(0);
                    }
                } else {
                    let index = ((y - 120) / 18) as usize;
                    if x >= 326 {
                        clipboard.delete(index);
                    } else {
                        clipboard.copy_item(index);
                    }
                }
            }
        }
        TAB_SHELF if SHELF_CLEAR_BUTTON.contains(x, y) => {
            with_file_shelf(FileShelf::clear);
            SHELF_OPEN_ERROR.store(false, Ordering::SeqCst);
        }
        TAB_SHELF if SHELF_NOTES_BUTTON.contains(x, y) => {
            notes::open(hwnd);
        }
        TAB_SHELF if (120..=191).contains(&y) => {
            open_shelf_item(hwnd, ((y - 120) / 18) as usize);
        }
        TAB_TIMER if (86..=114).contains(&y) => {
            let mode = match x {
                22..=125 => Some(TIMER_MODE_COUNTDOWN),
                138..=241 => Some(TIMER_MODE_STOPWATCH),
                254..=357 => Some(TIMER_MODE_POMODORO),
                _ => None,
            };
            if let Some(mode) = mode {
                TIMER_MODE.store(mode, Ordering::SeqCst);
                unsafe {
                    update_countdown_timer(hwnd);
                }
            }
        }
        TAB_SYSTEM if WATER_TOGGLE_BUTTON.contains(x, y) => {
            with_water_reminder(|reminder| reminder.toggle(Instant::now()));
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_SYSTEM if WATER_RESET_BUTTON.contains(x, y) => {
            with_water_reminder(WaterReminder::reset);
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_TIMER
            if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN
                && (142..=170).contains(&y) =>
        {
            let minutes = match x {
                22..=109 => Some(5),
                140..=227 => Some(10),
                258..=355 => Some(25),
                _ => None,
            };
            if let Some(minutes) = minutes {
                with_countdown(|timer| timer.select_minutes(minutes));
                unsafe {
                    update_countdown_timer(hwnd);
                }
            }
        }
        TAB_TIMER
            if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN
                && (176..=210).contains(&y) =>
        {
            match x {
                22..=109 => with_countdown(|timer| timer.adjust_minutes(-1, Instant::now())),
                140..=239 => with_countdown(|timer| {
                    if timer.is_finished() {
                        timer.reset();
                    }
                    timer.toggle(Instant::now());
                }),
                258..=355 => with_countdown(|timer| timer.adjust_minutes(1, Instant::now())),
                _ => {}
            }
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_TIMER
            if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH
                && (164..=200).contains(&y) =>
        {
            match x {
                60..=159 => with_stopwatch(Stopwatch::reset),
                220..=319 => with_stopwatch(|stopwatch| stopwatch.toggle(Instant::now())),
                _ => {}
            }
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_TIMER
            if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO
                && (164..=200).contains(&y) =>
        {
            match x {
                60..=159 => with_pomodoro(PomodoroTimer::reset),
                220..=319 => with_pomodoro(|pomodoro| pomodoro.toggle(Instant::now())),
                _ => {}
            }
            unsafe {
                update_countdown_timer(hwnd);
            }
        }
        TAB_SETTINGS if STYLE_COLORS_BUTTON.contains(x, y) => {
            STYLE_PAGE.store(STYLE_PAGE_COLORS, Ordering::SeqCst);
        }
        TAB_SETTINGS if STYLE_OPTIONS_BUTTON.contains(x, y) => {
            STYLE_PAGE.store(STYLE_PAGE_OPTIONS, Ordering::SeqCst);
        }
        TAB_SETTINGS if STYLE_PREFS_BUTTON.contains(x, y) => {
            STYLE_PAGE.store(STYLE_PAGE_PREFS, Ordering::SeqCst);
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS
                && settings_palette_index(x, y).is_some() =>
        {
            let index = settings_palette_index(x, y).unwrap();
            if let Some(name) = theme::Theme::PRESET_NAMES.get(index)
                && let Some(next_theme) = theme::Theme::named(name)
            {
                let _ = update_saved_settings(|settings| settings.theme = next_theme);
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS
                && STYLE_CUSTOM_ACCENT_BUTTON.contains(x, y) =>
        {
            let current = settings_snapshot()
                .map(|settings| settings.theme.accent)
                .unwrap_or_default();
            if let Some(accent) = unsafe { choose_custom_accent(hwnd, current) } {
                update_saved_settings(|settings| settings.theme.accent = accent);
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                && STYLE_FULLSCREEN_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_none_or(|s| !s.fullscreen_hidden);
            if update_saved_settings(|settings| settings.fullscreen_hidden = enabled) {
                unsafe {
                    update_fullscreen_state(hwnd);
                }
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                && STYLE_STARTUP_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_some_and(|s| s.start_with_windows);
            save_startup_setting(enabled);
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                && STYLE_SOUND_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_some_and(|s| s.timer_alerts_enabled);
            update_saved_settings(|settings| settings.timer_alerts_enabled = enabled);
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                && STYLE_SHAPE_BUTTON.contains(x, y) =>
        {
            let shape = settings_snapshot()
                .map(|settings| settings.shape.next())
                .unwrap_or_default();
            if update_saved_settings(|settings| settings.shape = shape) {
                unsafe {
                    set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
                    position_overlay(hwnd);
                }
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && PREFS_MOTION_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_some_and(|s| s.reduced_motion);
            update_saved_settings(|s| s.reduced_motion = enabled);
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && PREFS_CLICK_THROUGH_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_some_and(|s| s.click_through_collapsed);
            if update_saved_settings(|s| s.click_through_collapsed = enabled) {
                unsafe {
                    update_click_through_style(hwnd);
                }
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && PREFS_FOLLOW_BUTTON.contains(x, y) =>
        {
            let next = settings_snapshot()
                .map(|s| s.follow_mode.toggle())
                .unwrap_or_default();
            if update_saved_settings(|s| s.follow_mode = next) {
                unsafe {
                    position_overlay(hwnd);
                }
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && PREFS_LANG_BUTTON.contains(x, y) =>
        {
            let next = settings_snapshot()
                .map(|s| s.language.next())
                .unwrap_or_default();
            update_saved_settings(|s| s.language = next);
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && PREFS_NOTIF_BUTTON.contains(x, y) =>
        {
            let enabled = !settings_snapshot().is_some_and(|s| s.notifications_enabled);
            if update_saved_settings(|s| s.notifications_enabled = enabled)
                && let Some(notifs) = NOTIFICATIONS.get()
            {
                notifs.set_enabled(enabled);
            }
        }
        TAB_SETTINGS
            if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_PREFS
                && (PREFS_OFFSET_LEFT_BUTTON.contains(x, y)
                    || PREFS_OFFSET_RIGHT_BUTTON.contains(x, y)) =>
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
                unsafe {
                    position_overlay(hwnd);
                }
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

fn paint_overlay_surface(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expanded: bool,
    settings: &Settings,
) {
    let theme = settings.theme;
    let strings = i18n::strings(settings.language);
    surface.fill_rect(0, 0, width_dip, height_dip, theme.surface);

    if expanded {
        surface.fill_rounded_rect(20, 17, 12, 12, 3.0, theme.accent);
    } else {
        surface.fill_rounded_rect(15, 19, 10, 10, 3.0, theme.accent);
    }

    let media = MEDIA
        .get()
        .map(MediaClient::snapshot)
        .unwrap_or_else(MediaSnapshot::no_session);
    let audio = AUDIO
        .get()
        .map(AudioClient::snapshot)
        .unwrap_or_else(AudioSnapshot::unavailable);
    let brightness = BRIGHTNESS
        .get()
        .map(BrightnessClient::snapshot)
        .unwrap_or_default();
    let clipboard = CLIPBOARD
        .get()
        .map(ClipboardClient::snapshot)
        .unwrap_or_default();
    let system = SYSTEM.get().map(SystemClient::snapshot).unwrap_or_default();
    let privacy = PRIVACY
        .get()
        .map(PrivacyClient::snapshot)
        .unwrap_or_default();
    let notifs = NOTIFICATIONS
        .get()
        .map(NotificationClient::snapshot)
        .unwrap_or_default();
    let lock_keys = read_lock_keys();
    let shelf_items = with_file_shelf(|shelf| shelf.items().to_vec());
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

    if !expanded || height_dip < 140 {
        let alert_text = AUDIO_ALERT_ACTIVE.load(Ordering::SeqCst).then(|| {
            AUDIO_ALERT_TEXT
                .get()
                .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
                .unwrap_or_default()
        });
        let (title, subtitle, warn_sub) = if let Some(alert) = alert_text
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
        } else if media.availability == Availability::Ready {
            (
                media_title(&media, strings),
                truncate_text(
                    if media.artist.is_empty() {
                        strings.tap_to_open
                    } else {
                        &media.artist
                    },
                    22,
                ),
                false,
            )
        } else if privacy.camera_active || privacy.microphone_active {
            let active = match (privacy.camera_active, privacy.microphone_active) {
                (true, true) => "CAM + MIC ACTIVE",
                (true, false) => "CAMERA ACTIVE",
                (false, true) => "MICROPHONE ACTIVE",
                (false, false) => unreachable!(),
            };
            ("SUPERIOR ISLAND".to_owned(), active.to_owned(), true)
        } else {
            (
                "SUPERIOR ISLAND".to_owned(),
                match media.availability {
                    Availability::NoSession => strings.tap_to_open.to_owned(),
                    Availability::Unavailable => strings.media_unavailable.to_owned(),
                    Availability::Ready => strings.tap_to_open.to_owned(),
                },
                false,
            )
        };
        surface.draw_text(&truncate_text(&title, 18), 32, 6, 126, theme.text, true);
        surface.draw_text(
            &truncate_text(&subtitle, 20),
            32,
            25,
            136,
            if warn_sub { theme.warning } else { theme.muted },
            false,
        );
        if privacy.camera_active || privacy.microphone_active {
            surface.fill_rounded_rect(162, 20, 8, 8, 4.0, theme.warning);
        }
        return;
    }

    surface.draw_text("SUPERIOR ISLAND", 42, 11, 240, theme.text, true);
    draw_button(surface, strings.hide, HIDE_BUTTON, theme, false);
    for (label, x, tab) in [
        ("MED", 12, TAB_MEDIA),
        ("VOL", 64, TAB_VOLUME),
        ("CLIP", 116, TAB_CLIPBOARD),
        ("TMR", 168, TAB_TIMER),
        ("SYS", 220, TAB_SYSTEM),
        ("FILE", 272, TAB_SHELF),
        ("STYLE", 324, TAB_SETTINGS),
    ] {
        draw_button(
            surface,
            label,
            ButtonRect::new(x, 42, 44, 28),
            theme,
            ACTIVE_TAB.load(Ordering::SeqCst) == tab,
        );
    }
    surface.fill_rect(18, 78, EXPANDED_WIDTH - 36, 1, theme.background);

    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => {
            let playback = match media.playback {
                PlaybackState::Playing => "Playing",
                PlaybackState::Paused => "Paused",
                PlaybackState::Stopped => "Stopped",
                PlaybackState::Unknown => "Status unavailable",
            };
            let artist = if media.artist.is_empty() {
                "Artist unavailable"
            } else {
                &media.artist
            };
            let toggle_label = match media.playback {
                PlaybackState::Playing => "PAUSE",
                PlaybackState::Paused | PlaybackState::Stopped => "PLAY",
                PlaybackState::Unknown => "PLAY / PAUSE",
            };
            surface.draw_text(strings.now_playing, 22, 89, 320, theme.accent, true);
            surface.draw_text(
                &media_title(&media, strings),
                22,
                111,
                336,
                theme.text,
                false,
            );
            surface.draw_text(
                &truncate_text(&format!("{playback} - {artist}"), 42),
                22,
                132,
                336,
                theme.muted,
                false,
            );
            draw_button(
                surface,
                "PREVIOUS",
                ButtonRect::new(22, 153, 100, 38),
                theme,
                false,
            );
            draw_button(
                surface,
                toggle_label,
                ButtonRect::new(140, 153, 100, 38),
                theme,
                media.playback == PlaybackState::Playing,
            );
            draw_button(
                surface,
                "NEXT",
                ButtonRect::new(258, 153, 100, 38),
                theme,
                false,
            );
            if !settings.onboarding_completed {
                surface.draw_text(strings.onboarding_msg, 22, 200, 266, theme.muted, false);
                draw_button(
                    surface,
                    strings.got_it,
                    ONBOARDING_GOT_IT_BUTTON,
                    theme,
                    true,
                );
            }
        }
        TAB_VOLUME => {
            let volume_text = match audio.availability {
                AudioAvailability::Ready => {
                    let volume = audio
                        .volume_percent
                        .map(|value| format!("{value}%"))
                        .unwrap_or_else(|| "Unavailable".to_owned());
                    let mute = match audio.muted {
                        Some(true) => "Muted",
                        Some(false) => "Unmuted",
                        None => "Mute state unavailable",
                    };
                    format!("{volume} - {mute}")
                }
                AudioAvailability::Unavailable => strings.output_unavailable.to_owned(),
            };
            surface.draw_text(strings.master_output, 22, 89, 320, theme.accent, true);
            surface.draw_text(
                &truncate_text(&volume_text, 42),
                22,
                117,
                336,
                theme.text,
                false,
            );
            draw_button(
                surface,
                "- 5%",
                ButtonRect::new(22, 153, 100, 38),
                theme,
                false,
            );
            draw_button(
                surface,
                if audio.muted == Some(true) {
                    "UNMUTE"
                } else {
                    "MUTE"
                },
                ButtonRect::new(140, 153, 100, 38),
                theme,
                audio.muted == Some(true),
            );
            draw_button(
                surface,
                "+ 5%",
                ButtonRect::new(258, 153, 100, 38),
                theme,
                false,
            );
            draw_button(
                surface,
                "DIM",
                ButtonRect::new(22, 198, 100, 24),
                theme,
                false,
            );
            surface.draw_text(
                &brightness
                    .percent
                    .map(|value| format!("BRIGHT {value}%"))
                    .unwrap_or_else(|| "BRIGHT N/A".to_owned()),
                140,
                203,
                112,
                theme.muted,
                false,
            );
            draw_button(
                surface,
                "BRIGHTEN",
                ButtonRect::new(258, 198, 100, 24),
                theme,
                false,
            );
        }
        TAB_CLIPBOARD => {
            draw_button(
                surface,
                if clipboard.enabled {
                    strings.capture_on
                } else {
                    strings.capture_off
                },
                CLIP_CAPTURE_BUTTON,
                theme,
                clipboard.enabled,
            );
            draw_button(
                surface,
                if clipboard.images_enabled {
                    "IMAGES ON"
                } else {
                    "IMAGES OFF"
                },
                CLIP_IMAGES_BUTTON,
                theme,
                clipboard.images_enabled,
            );
            draw_button(surface, strings.clear, CLIP_CLEAR_BUTTON, theme, false);
            if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
                surface.draw_text(
                    "Could not save setting.",
                    22,
                    128,
                    336,
                    theme.warning,
                    false,
                );
            } else if !clipboard.enabled {
                surface.draw_text(strings.clipboard_off_msg, 22, 133, 336, theme.muted, false);
            } else if clipboard.items.is_empty() && clipboard.images.is_empty() {
                surface.draw_text(strings.clipboard_empty, 22, 133, 336, theme.muted, false);
            } else {
                let text_limit = if clipboard.images.is_empty() { 4 } else { 2 };
                for (index, item) in clipboard.items.iter().take(text_limit).enumerate() {
                    let row_y = 122 + index as i32 * 18;
                    surface.draw_text(&truncate_text(item, 38), 22, row_y, 300, theme.text, false);
                    draw_button(
                        surface,
                        "X",
                        ButtonRect::new(334, row_y, 26, 16),
                        theme,
                        false,
                    );
                }
                if let Some(image) = clipboard.images.first() {
                    surface.draw_bgra_thumbnail(ThumbnailSpec {
                        x: 22,
                        y: 162,
                        width: 42,
                        height: 28,
                        img_w: image.thumb_w,
                        img_h: image.thumb_h,
                        bgra_top_down: &image.thumb_bgra,
                    });
                    surface.draw_text(
                        &format!("Image {}x{} (memory only)", image.width, image.height),
                        72,
                        168,
                        250,
                        theme.text,
                        false,
                    );
                    draw_button(
                        surface,
                        "X",
                        ButtonRect::new(334, 168, 26, 16),
                        theme,
                        false,
                    );
                }
            }
            surface.draw_text(
                "Click item to re-copy - X deletes - memory only",
                22,
                204,
                336,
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
                ButtonRect::new(22, 86, 104, 28),
                theme,
                countdown_selected,
            );
            draw_button(
                surface,
                "STOPWATCH",
                ButtonRect::new(138, 86, 104, 28),
                theme,
                stopwatch_selected,
            );
            draw_button(
                surface,
                "FOCUS",
                ButtonRect::new(254, 86, 104, 28),
                theme,
                TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO,
            );
            if countdown_selected {
                let timer_label = if timer_finished {
                    "00:00 - COMPLETE".to_owned()
                } else {
                    format_timer(remaining_seconds)
                };
                surface.draw_text(&timer_label, 22, 118, 336, theme.text, true);
                draw_button(
                    surface,
                    "5 MIN",
                    ButtonRect::new(22, 142, 88, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "10 MIN",
                    ButtonRect::new(140, 142, 88, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "25 MIN",
                    ButtonRect::new(258, 142, 98, 28),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "- 1 MIN",
                    ButtonRect::new(22, 176, 88, 34),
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
                    ButtonRect::new(140, 176, 100, 34),
                    theme,
                    timer_running,
                );
                draw_button(
                    surface,
                    "+ 1 MIN",
                    ButtonRect::new(258, 176, 98, 34),
                    theme,
                    false,
                );
            } else if stopwatch_selected {
                surface.draw_text(
                    &format_stopwatch(elapsed_seconds),
                    22,
                    128,
                    336,
                    theme.text,
                    true,
                );
                draw_button(
                    surface,
                    "RESET",
                    ButtonRect::new(60, 164, 100, 36),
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
                    ButtonRect::new(220, 164, 100, 36),
                    theme,
                    stopwatch_running,
                );
            } else {
                let title = match focus_phase {
                    FocusPhase::Focus => format!("FOCUS {}/4", completed_focus_sessions % 4 + 1),
                    FocusPhase::Break if completed_focus_sessions.is_multiple_of(4) => {
                        "LONG BREAK".to_owned()
                    }
                    FocusPhase::Break => "SHORT BREAK".to_owned(),
                };
                surface.draw_text(&title, 22, 122, 336, theme.accent, true);
                surface.draw_text(
                    &format_timer(focus_remaining),
                    22,
                    143,
                    336,
                    theme.text,
                    false,
                );
                draw_button(
                    surface,
                    "RESET",
                    ButtonRect::new(60, 164, 100, 36),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    if focus_running { "PAUSE" } else { "START" },
                    ButtonRect::new(220, 164, 100, 36),
                    theme,
                    focus_running,
                );
            }
        }
        TAB_SYSTEM => {
            let cpu = system
                .cpu_percent
                .map(|value| format!("CPU load: {value}%"))
                .unwrap_or_else(|| "CPU load: unavailable".to_owned());
            let memory = system
                .memory_percent
                .map(|value| format!("Memory: {value}%"))
                .unwrap_or_else(|| "Memory: unavailable".to_owned());
            let battery = match system.battery {
                BatteryStatus::Percent(value) => format!("Battery: {value}%"),
                BatteryStatus::NoBattery => "Battery: none".to_owned(),
                BatteryStatus::Unavailable => "Battery: N/A".to_owned(),
            };
            let network = match (
                system.download_bytes_per_second,
                system.upload_bytes_per_second,
            ) {
                (Some(download), Some(upload)) => format!(
                    "Net RX {} TX {}",
                    format_network_rate(download),
                    format_network_rate(upload)
                ),
                _ => "Net: unavailable".to_owned(),
            };
            let isolated_count = with_watchdog(|w| {
                w.snapshot()
                    .into_iter()
                    .filter(|p| p.state == ProviderHealthState::Isolated)
                    .count()
            });
            let lock_status = format!(
                "CAPS:{} NUM:{}",
                if lock_keys.caps_lock { "ON" } else { "off" },
                if lock_keys.num_lock { "ON" } else { "off" }
            );
            let privacy_text = format!(
                "Cam:{} Mic:{} | {}",
                if privacy.camera_active { "ON" } else { "off" },
                if privacy.microphone_active {
                    "ON"
                } else {
                    "off"
                },
                if notifs.enabled {
                    match notifs.access {
                        NotificationAccess::Allowed => notifs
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
            surface.draw_text(strings.system_status, 22, 86, 200, theme.accent, true);
            surface.draw_text(
                &lock_status,
                238,
                86,
                122,
                if lock_keys.caps_lock {
                    theme.warning
                } else {
                    theme.muted
                },
                false,
            );
            surface.draw_text(&cpu, 22, 105, 160, theme.text, false);
            surface.draw_text(&memory, 194, 105, 160, theme.text, false);
            surface.draw_text(&battery, 22, 127, 160, theme.text, false);
            surface.draw_text(
                &truncate_text(&network, 28),
                194,
                127,
                166,
                theme.text,
                false,
            );
            surface.draw_text(
                &truncate_text(&privacy_text, 44),
                22,
                152,
                336,
                if privacy.camera_active || privacy.microphone_active || isolated_count > 0 {
                    theme.warning
                } else {
                    theme.muted
                },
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
        TAB_SHELF => {
            surface.draw_text(strings.file_shelf, 22, 89, 160, theme.accent, true);
            draw_button(surface, strings.notes, SHELF_NOTES_BUTTON, theme, false);
            draw_button(surface, strings.clear, SHELF_CLEAR_BUTTON, theme, false);
            if shelf_items.is_empty() {
                surface.draw_text(strings.shelf_drop_hint, 22, 132, 336, theme.text, false);
                surface.draw_text(strings.shelf_click_hint, 22, 156, 336, theme.muted, false);
            } else {
                for (index, path) in shelf_items.iter().enumerate() {
                    let name = path
                        .file_name()
                        .unwrap_or(path.as_os_str())
                        .to_string_lossy();
                    draw_button(
                        surface,
                        &truncate_text(&name, 40),
                        ButtonRect::new(22, 120 + index as i32 * 18, 336, 18),
                        theme,
                        false,
                    );
                }
            }
            if SHELF_OPEN_ERROR.load(Ordering::SeqCst) {
                surface.draw_text(
                    "Could not open that item.",
                    22,
                    204,
                    336,
                    theme.warning,
                    false,
                );
            } else {
                surface.draw_text(
                    "Paths stay in memory; no files are copied.",
                    22,
                    204,
                    336,
                    theme.muted,
                    false,
                );
            }
        }
        TAB_SETTINGS => {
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
            let status_hint = if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
                "Could not save settings."
            } else if page == STYLE_PAGE_OPTIONS && STARTUP_SETTING_ERROR.load(Ordering::SeqCst) {
                "Could not update startup setting."
            } else if page == STYLE_PAGE_COLORS {
                "Choose a color palette"
            } else if page == STYLE_PAGE_OPTIONS {
                "App behavior and shape"
            } else {
                "Motion, monitor memory & language"
            };
            surface.draw_text(status_hint, 20, 117, 340, theme.muted, false);
            if page == STYLE_PAGE_COLORS {
                for (index, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
                    let column = (index % 4) as i32;
                    let row = (index / 4) as i32;
                    let x = 18 + column * 86;
                    let y = 136 + row * 32;
                    let selected = theme.preset_name() == Some(*name);
                    draw_button(
                        surface,
                        &name.to_uppercase(),
                        ButtonRect::new(x, y, 82, 26),
                        theme,
                        selected,
                    );
                }
                draw_button(
                    surface,
                    "CUSTOM ACCENT",
                    STYLE_CUSTOM_ACCENT_BUTTON,
                    theme,
                    theme.preset_name().is_none(),
                );
            } else if page == STYLE_PAGE_OPTIONS {
                draw_button(
                    surface,
                    if settings.fullscreen_hidden {
                        "HIDE IN FULLSCREEN: ON"
                    } else {
                        "HIDE IN FULLSCREEN: OFF"
                    },
                    STYLE_FULLSCREEN_BUTTON,
                    theme,
                    settings.fullscreen_hidden,
                );
                draw_button(
                    surface,
                    if settings.start_with_windows {
                        "START WITH WINDOWS: ON"
                    } else {
                        "START WITH WINDOWS: OFF"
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
                    &format!("OVERLAY SHAPE: {}", settings.shape.label()),
                    STYLE_SHAPE_BUTTON,
                    theme,
                    true,
                );
            } else {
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
                draw_button(surface, "SHIFT <", PREFS_OFFSET_LEFT_BUTTON, theme, false);
                draw_button(surface, "SHIFT >", PREFS_OFFSET_RIGHT_BUTTON, theme, false);
            }
        }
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
    let (brightness, brightness_worker) = BrightnessClient::start_with_notify(0, 0);
    let (system, system_worker) = SystemClient::start_with_notify(0, 0);
    let (privacy, privacy_worker) = PrivacyClient::start_with_notify(0, 0);
    let (notifs, notifs_worker) = NotificationClient::start_with_notify(true, 0, 0);

    media.refresh();
    audio.refresh();
    brightness.refresh(primary_monitor.0 as isize);
    system.refresh();
    std::thread::sleep(std::time::Duration::from_millis(300));
    system.refresh();
    std::thread::sleep(std::time::Duration::from_millis(250));

    println!("Media: {:?}", media.snapshot());
    println!("Audio: {:?}", audio.snapshot());
    println!("Brightness: {:?}", brightness.snapshot());
    println!("System: {:?}", system.snapshot());
    println!("Privacy: {:?}", privacy.snapshot());
    println!("Notifications: {:?}", notifs.snapshot());
    println!("Lock keys: {:?}", read_lock_keys());
    println!(
        "Watchdog: {:?}",
        with_watchdog(|watchdog| watchdog.snapshot())
    );

    media.shutdown();
    audio.shutdown();
    brightness.shutdown();
    system.shutdown();
    privacy.shutdown();
    notifs.shutdown();
    let _ = media_worker.join();
    let _ = audio_worker.join();
    let _ = brightness_worker.join();
    let _ = system_worker.join();
    let _ = privacy_worker.join();
    let _ = notifs_worker.join();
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
        let (media_client, _media_worker) =
            MediaClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = MEDIA.set(media_client);
        let (audio_client, _audio_worker) =
            AudioClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = AUDIO.set(audio_client);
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
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        update_fullscreen_state(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        update_active_provider_timer(hwnd, false);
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
        if let Some(audio) = AUDIO.get() {
            audio.shutdown();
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
        drop(mutex);
    }

    let _ = feature_modules;
}

#[cfg(test)]
mod tests {
    use super::{
        ACTIVE_TAB, COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH, TAB_MEDIA,
        TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM, colorref, compute_overlay_origin,
        countdown_tick_interval_ms, cycle_tab, format_network_rate, format_stopwatch,
        is_shell_desktop_class, paint_overlay_surface, rect_covers_monitor, render_to_bmp,
        rgb_from_colorref, scale_for_dpi, settings_palette_index, should_suppress_for_fullscreen,
        tab_at, window_height, window_width,
    };
    use crate::settings::Settings;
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
    fn per_monitor_origin_clamps_within_work_area() {
        let work = RECT {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1040,
        };
        assert_eq!(compute_overlay_origin(work, 380, 0, 0), (2690, 0));
        assert_eq!(compute_overlay_origin(work, 380, 14, -5000), (1920, 14));
        assert_eq!(compute_overlay_origin(work, 380, 8, 5000), (3460, 8));
    }

    #[test]
    fn style_palette_hit_targets_match_the_four_by_two_grid() {
        assert_eq!(settings_palette_index(18, 136), Some(0));
        assert_eq!(settings_palette_index(358, 194), Some(7));
        assert_eq!(settings_palette_index(101, 149), None);
        assert_eq!(settings_palette_index(200, 165), None);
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
        assert_eq!(tab_at(220, 70), Some(TAB_SYSTEM));
        assert_eq!(tab_at(272, 50), Some(TAB_SHELF));
        assert_eq!(tab_at(324, 50), Some(TAB_SETTINGS));
        assert_eq!(tab_at(58, 50), None);
        assert_eq!(tab_at(200, 71), None);
    }

    #[test]
    fn keyboard_tab_cycling_wraps_across_all_seven_tabs() {
        ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        assert_eq!(cycle_tab(-1), TAB_SETTINGS);
        assert_eq!(cycle_tab(1), TAB_MEDIA);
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
        let backend = render_to_bmp(&out, EXPANDED_WIDTH, EXPANDED_HEIGHT, 144, |surface| {
            paint_overlay_surface(surface, EXPANDED_WIDTH, EXPANDED_HEIGHT, true, &settings);
        })
        .unwrap();
        assert!(!backend.is_empty());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[0..2], b"BM");
        assert_eq!(bytes.len(), 54 + 570 * 336 * 4);
        let _ = std::fs::remove_file(&out);
    }
}
