#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod brightness;
mod clipboard;
mod media;
mod modules;
mod notes;
mod privacy;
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
use privacy::PrivacyClient;
use privacy::read_lock_keys;
use settings::{OverlayShape, Settings};
use shelf::{FileShelf, MAX_SHELF_ITEMS};
use std::ffi::OsString;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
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
const PROVIDER_REFRESH_MS: u32 = 750;
const SYSTEM_REFRESH_MS: u32 = 1000;
const WM_FOREGROUND_CHANGED: u32 = WM_APP + 1;
const WM_SHELF_OPEN_RESULT: u32 = WM_APP + 2;
const WM_TRAY_CALLBACK: u32 = WM_APP + 3;
const WM_ACTIVATE_EXISTING: u32 = WM_APP + 5;
const WM_PROVIDER_UPDATED: u32 = WM_APP + 6;
const TRAY_ICON_ID: u32 = 1;
const TRAY_SHOW_COMMAND: usize = 1001;
const TRAY_EXIT_COMMAND: usize = 1002;
const TIMER_MODE_COUNTDOWN: u32 = 0;
const TIMER_MODE_STOPWATCH: u32 = 1;
const TIMER_MODE_POMODORO: u32 = 2;
const STYLE_PAGE_COLORS: u32 = 0;
const STYLE_PAGE_OPTIONS: u32 = 1;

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
const CLIP_CAPTURE_BUTTON: ButtonRect = ButtonRect::new(20, 86, 210, 30);
const CLIP_CLEAR_BUTTON: ButtonRect = ButtonRect::new(240, 86, 122, 30);
const SHELF_NOTES_BUTTON: ButtonRect = ButtonRect::new(190, 86, 80, 28);
const SHELF_CLEAR_BUTTON: ButtonRect = ButtonRect::new(278, 86, 84, 28);
const WATER_TOGGLE_BUTTON: ButtonRect = ButtonRect::new(22, 200, 224, 22);
const WATER_RESET_BUTTON: ButtonRect = ButtonRect::new(254, 200, 104, 22);
const STYLE_COLORS_BUTTON: ButtonRect = ButtonRect::new(22, 86, 152, 26);
const STYLE_OPTIONS_BUTTON: ButtonRect = ButtonRect::new(206, 86, 152, 26);
const STYLE_CUSTOM_ACCENT_BUTTON: ButtonRect = ButtonRect::new(18, 200, 344, 22);
const STYLE_FULLSCREEN_BUTTON: ButtonRect = ButtonRect::new(18, 134, 344, 24);
const STYLE_STARTUP_BUTTON: ButtonRect = ButtonRect::new(18, 166, 168, 24);
const STYLE_SOUND_BUTTON: ButtonRect = ButtonRect::new(194, 166, 168, 24);
const STYLE_SHAPE_BUTTON: ButtonRect = ButtonRect::new(18, 198, 344, 24);

static EXPANDED: AtomicBool = AtomicBool::new(false);
static ACTIVE_TAB: AtomicU32 = AtomicU32::new(TAB_MEDIA);
static DPI: AtomicU32 = AtomicU32::new(96);
static FOREGROUND_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static FULLSCREEN_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_LOCK: AtomicBool = AtomicBool::new(false);
static SETTINGS: OnceLock<Mutex<Settings>> = OnceLock::new();
static MEDIA: OnceLock<MediaClient> = OnceLock::new();
static AUDIO: OnceLock<AudioClient> = OnceLock::new();
static BRIGHTNESS: OnceLock<BrightnessClient> = OnceLock::new();
static CLIPBOARD: OnceLock<ClipboardClient> = OnceLock::new();
static FILE_SHELF: OnceLock<Mutex<FileShelf>> = OnceLock::new();
static SYSTEM: OnceLock<SystemClient> = OnceLock::new();
static PRIVACY: OnceLock<PrivacyClient> = OnceLock::new();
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

fn colorref(rgb: u32) -> COLORREF {
    let red = (rgb >> 16) & 0xFF;
    let green = (rgb >> 8) & 0xFF;
    let blue = rgb & 0xFF;
    COLORREF(red | (green << 8) | (blue << 16))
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

fn rgb_from_colorref(value: COLORREF) -> u32 {
    ((value.0 & 0xFF) << 16) | (value.0 & 0xFF00) | ((value.0 >> 16) & 0xFF)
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

fn scale_for_dpi(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi as i64 + 48) / 96) as i32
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

unsafe fn foreground_monitor_work_area(overlay: HWND) -> Option<RECT> {
    unsafe {
        let foreground = GetForegroundWindow();
        let monitor = if foreground.0.is_null() || foreground == overlay {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY)
        } else {
            MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
        };
        if monitor.0.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info)
            .as_bool()
            .then_some(info.rcWork)
    }
}

unsafe fn position_overlay(hwnd: HWND) {
    unsafe {
        let expanded = EXPANDED.load(Ordering::SeqCst);
        let width = dip(window_width(expanded));
        let height = dip(window_height(expanded));
        let top_offset = dip(settings_snapshot()
            .map(|settings| settings.shape.top_offset_dip())
            .unwrap_or(8));
        let (x, y) = foreground_monitor_work_area(hwnd)
            .map(|work| {
                (
                    work.left + (work.right - work.left - width).max(0) / 2,
                    work.top + top_offset,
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
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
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

unsafe fn set_window_shape(hwnd: HWND, expanded: bool) {
    unsafe {
        let width = dip(window_width(expanded));
        let height = dip(window_height(expanded));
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

struct FontGuard(HFONT);

impl Drop for FontGuard {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                let _ = DeleteObject(self.0);
            }
        }
    }
}

unsafe fn create_ui_font(size_dip: i32, bold: bool) -> HFONT {
    let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
    unsafe {
        CreateFontW(
            -dip(size_dip),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (FF_SWISS.0 | DEFAULT_PITCH.0) as u32,
            w!("Segoe UI"),
        )
    }
}

unsafe fn draw_text(dc: HDC, text: &str, x: i32, y: i32, color: u32) {
    unsafe {
        let text = text.encode_utf16().collect::<Vec<_>>();
        let _ = SetTextColor(dc, colorref(color));
        let _ = TextOutW(dc, dip(x), dip(y), &text);
    }
}

unsafe fn draw_button(dc: HDC, text: &str, rect: ButtonRect, theme: theme::Theme, selected: bool) {
    unsafe {
        let region = CreateRoundRectRgn(
            dip(rect.x),
            dip(rect.y),
            dip(rect.x + rect.width),
            dip(rect.y + rect.height),
            dip(rect.height),
            dip(rect.height),
        );
        let fill = CreateSolidBrush(colorref(if selected {
            theme.accent
        } else {
            theme.background
        }));
        let _ = FillRgn(dc, region, fill);
        let _ = DeleteObject(fill);
        let _ = DeleteObject(region);

        let units = text.encode_utf16().collect::<Vec<_>>();
        let mut size = SIZE::default();
        let measured = GetTextExtentPoint32W(dc, &units, &mut size).as_bool();
        let text_x = if measured {
            dip(rect.x) + (dip(rect.width) - size.cx) / 2
        } else {
            dip(rect.x + 8)
        };
        let text_y = if measured {
            dip(rect.y) + (dip(rect.height) - size.cy) / 2
        } else {
            dip(rect.y + 5)
        };
        let _ = SetTextColor(
            dc,
            colorref(if selected { theme.surface } else { theme.text }),
        );
        let _ = TextOutW(dc, text_x, text_y, &units);
    }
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
        TAB_CLIPBOARD => {}
        TAB_TIMER => {}
        TAB_SHELF => {}
        TAB_SYSTEM => {
            if let Some(system) = SYSTEM.get() {
                system.refresh();
            }
        }
        TAB_SETTINGS => {}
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

fn media_title(snapshot: &MediaSnapshot) -> String {
    let title = match snapshot.availability {
        Availability::NoSession => "No active media session",
        Availability::Unavailable => "Media controls unavailable",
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
        let exit_label = wstr("Exit");
        if let Err(error) = AppendMenuW(
            menu,
            MF_STRING,
            TRAY_SHOW_COMMAND,
            PCWSTR(show_label.as_ptr()),
        ) {
            eprintln!("Could not add the show command to the notification-area menu: {error}");
            let _ = DestroyMenu(menu);
            return;
        }
        if let Err(error) = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) {
            eprintln!("Could not add the separator to the notification-area menu: {error}");
            let _ = DestroyMenu(menu);
            return;
        }
        if let Err(error) = AppendMenuW(
            menu,
            MF_STRING,
            TRAY_EXIT_COMMAND,
            PCWSTR(exit_label.as_ptr()),
        ) {
            eprintln!("Could not add the exit command to the notification-area menu: {error}");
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
                if IsWindowVisible(hwnd).as_bool() {
                    let _ = InvalidateRect(hwnd, None, false);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, COUNTDOWN_TIMER_ID);
                let _ = KillTimer(hwnd, TASK_REMINDER_TIMER_ID);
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
                update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
                LRESULT(0)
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
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONUP => {
                let x = unscale((lparam.0 as u16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                if EXPANDED.load(Ordering::SeqCst) && HIDE_BUTTON.contains(x, y) {
                    EXPANDED.store(false, Ordering::SeqCst);
                    set_window_shape(hwnd, false);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, false);
                    update_countdown_timer(hwnd);
                } else if EXPANDED.load(Ordering::SeqCst) {
                    if (42..=70).contains(&y) {
                        if let Some(tab) = tab_at(x, y) {
                            ACTIVE_TAB.store(tab, Ordering::SeqCst);
                            update_active_provider_timer(hwnd, true);
                            update_countdown_timer(hwnd);
                        }
                    } else {
                        match ACTIVE_TAB.load(Ordering::SeqCst) {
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
                                        brightness.action(
                                            window_monitor_id(hwnd),
                                            BrightnessAction::Down,
                                        );
                                    } else if (258..358).contains(&x) {
                                        brightness
                                            .action(window_monitor_id(hwnd), BrightnessAction::Up);
                                    }
                                }
                            }
                            TAB_CLIPBOARD if CLIP_CAPTURE_BUTTON.contains(x, y) => {
                                if let Some(clipboard) = CLIPBOARD.get() {
                                    let enabled = clipboard.snapshot().enabled;
                                    let _ = save_clipboard_setting(!enabled);
                                }
                            }
                            TAB_CLIPBOARD if CLIP_CLEAR_BUTTON.contains(x, y) => {
                                if let Some(clipboard) = CLIPBOARD.get() {
                                    clipboard.clear();
                                }
                            }
                            TAB_CLIPBOARD if (125..=196).contains(&y) => {
                                let index = ((y - 125) / 18) as usize;
                                if let Some(clipboard) = CLIPBOARD.get() {
                                    clipboard.delete(index);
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
                                    update_countdown_timer(hwnd);
                                }
                            }
                            TAB_SYSTEM if WATER_TOGGLE_BUTTON.contains(x, y) => {
                                with_water_reminder(|reminder| reminder.toggle(Instant::now()));
                                update_countdown_timer(hwnd);
                            }
                            TAB_SYSTEM if WATER_RESET_BUTTON.contains(x, y) => {
                                with_water_reminder(WaterReminder::reset);
                                update_countdown_timer(hwnd);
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
                                    update_countdown_timer(hwnd);
                                }
                            }
                            TAB_TIMER
                                if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN
                                    && (176..=210).contains(&y) =>
                            {
                                match x {
                                    22..=109 => {
                                        with_countdown(|timer| {
                                            timer.adjust_minutes(-1, Instant::now())
                                        });
                                    }
                                    140..=239 => {
                                        with_countdown(|timer| {
                                            if timer.is_finished() {
                                                timer.reset();
                                            }
                                            timer.toggle(Instant::now());
                                        });
                                    }
                                    258..=355 => {
                                        with_countdown(|timer| {
                                            timer.adjust_minutes(1, Instant::now())
                                        });
                                    }
                                    _ => {}
                                }
                                update_countdown_timer(hwnd);
                            }
                            TAB_TIMER
                                if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH
                                    && (164..=200).contains(&y) =>
                            {
                                match x {
                                    60..=159 => with_stopwatch(Stopwatch::reset),
                                    220..=319 => {
                                        with_stopwatch(|stopwatch| stopwatch.toggle(Instant::now()))
                                    }
                                    _ => {}
                                }
                                update_countdown_timer(hwnd);
                            }
                            TAB_TIMER
                                if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO
                                    && (164..=200).contains(&y) =>
                            {
                                match x {
                                    60..=159 => with_pomodoro(PomodoroTimer::reset),
                                    220..=319 => {
                                        with_pomodoro(|pomodoro| pomodoro.toggle(Instant::now()))
                                    }
                                    _ => {}
                                }
                                update_countdown_timer(hwnd);
                            }
                            TAB_SYSTEM | TAB_SHELF => {}
                            TAB_SETTINGS if STYLE_COLORS_BUTTON.contains(x, y) => {
                                STYLE_PAGE.store(STYLE_PAGE_COLORS, Ordering::SeqCst);
                            }
                            TAB_SETTINGS if STYLE_OPTIONS_BUTTON.contains(x, y) => {
                                STYLE_PAGE.store(STYLE_PAGE_OPTIONS, Ordering::SeqCst);
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS
                                    && settings_palette_index(x, y).is_some() =>
                            {
                                let index = settings_palette_index(x, y).unwrap();
                                if let Some(name) = theme::Theme::PRESET_NAMES.get(index)
                                    && let Some(next_theme) = theme::Theme::named(name)
                                {
                                    let _ = update_saved_settings(|settings| {
                                        settings.theme = next_theme;
                                    });
                                }
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS
                                    && STYLE_CUSTOM_ACCENT_BUTTON.contains(x, y) =>
                            {
                                let current = settings_snapshot()
                                    .map(|settings| settings.theme.accent)
                                    .unwrap_or_default();
                                if let Some(accent) = choose_custom_accent(hwnd, current) {
                                    update_saved_settings(|settings| {
                                        settings.theme.accent = accent
                                    });
                                }
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                                    && STYLE_FULLSCREEN_BUTTON.contains(x, y) =>
                            {
                                let enabled = !settings_snapshot()
                                    .map(|settings| settings.fullscreen_hidden)
                                    .unwrap_or(true);
                                if update_saved_settings(|settings| {
                                    settings.fullscreen_hidden = enabled;
                                }) {
                                    update_fullscreen_state(hwnd);
                                }
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                                    && STYLE_STARTUP_BUTTON.contains(x, y) =>
                            {
                                let enabled = !settings_snapshot()
                                    .map(|settings| settings.start_with_windows)
                                    .unwrap_or(false);
                                save_startup_setting(enabled);
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                                    && STYLE_SOUND_BUTTON.contains(x, y) =>
                            {
                                let enabled = !settings_snapshot()
                                    .map(|settings| settings.timer_alerts_enabled)
                                    .unwrap_or(false);
                                update_saved_settings(|settings| {
                                    settings.timer_alerts_enabled = enabled;
                                });
                            }
                            TAB_SETTINGS
                                if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_OPTIONS
                                    && STYLE_SHAPE_BUTTON.contains(x, y) =>
                            {
                                let shape = settings_snapshot()
                                    .map(|settings| settings.shape.next())
                                    .unwrap_or_default();
                                if update_saved_settings(|settings| settings.shape = shape) {
                                    set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
                                    position_overlay(hwnd);
                                }
                            }
                            TAB_SETTINGS => {}
                            _ => {
                                let expanded = false;
                                EXPANDED.store(expanded, Ordering::SeqCst);
                                set_window_shape(hwnd, expanded);
                                position_overlay(hwnd);
                                update_active_provider_timer(hwnd, expanded);
                                update_countdown_timer(hwnd);
                            }
                        }
                    }
                } else {
                    let expanded = true;
                    EXPANDED.store(expanded, Ordering::SeqCst);
                    set_window_shape(hwnd, expanded);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, expanded);
                    update_countdown_timer(hwnd);
                }
                let _ = InvalidateRect(hwnd, None, false);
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
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let expanded = EXPANDED.load(Ordering::SeqCst);
                let paint_w = dip(window_width(expanded));
                let paint_h = dip(window_height(expanded));
                let mem_dc = CreateCompatibleDC(dc);
                let mem_bmp = if !mem_dc.0.is_null() {
                    CreateCompatibleBitmap(dc, paint_w, paint_h)
                } else {
                    HBITMAP::default()
                };
                if !mem_dc.0.is_null() && !mem_bmp.0.is_null() {
                    let old_bmp = SelectObject(mem_dc, mem_bmp);
                    paint_overlay(mem_dc, expanded);
                    let _ = BitBlt(dc, 0, 0, paint_w, paint_h, mem_dc, 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, old_bmp);
                    let _ = DeleteObject(mem_bmp);
                    let _ = DeleteDC(mem_dc);
                } else {
                    if !mem_dc.0.is_null() {
                        let _ = DeleteDC(mem_dc);
                    }
                    paint_overlay(dc, expanded);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

unsafe fn paint_overlay(dc: HDC, expanded: bool) {
    unsafe {
        let settings = settings_snapshot().unwrap_or_default();
        let theme = settings.theme;
        let rect = RECT {
            left: 0,
            top: 0,
            right: dip(window_width(expanded)),
            bottom: dip(window_height(expanded)),
        };
        let brush = CreateSolidBrush(colorref(theme.surface));
        let _ = FillRect(dc, &rect, brush);
        let _ = DeleteObject(brush);
        let accent = if expanded {
            RECT {
                left: dip(20),
                top: dip(17),
                right: dip(32),
                bottom: dip(29),
            }
        } else {
            RECT {
                left: dip(15),
                top: dip(19),
                right: dip(25),
                bottom: dip(29),
            }
        };
        let accent_brush = CreateSolidBrush(colorref(theme.accent));
        let _ = FillRect(dc, &accent, accent_brush);
        let _ = DeleteObject(accent_brush);
        let _ = SetBkMode(dc, TRANSPARENT);
        let body_font = FontGuard(create_ui_font(12, false));
        let title_font = FontGuard(create_ui_font(13, true));
        let prev_font = if !body_font.0.0.is_null() {
            Some(SelectObject(dc, body_font.0))
        } else {
            None
        };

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

        if expanded {
            if !title_font.0.0.is_null() {
                let _ = SelectObject(dc, title_font.0);
            }
            draw_text(dc, "SUPERIOR ISLAND", 42, 11, theme.text);
            if !body_font.0.0.is_null() {
                let _ = SelectObject(dc, body_font.0);
            }
            draw_button(dc, "HIDE", HIDE_BUTTON, theme, false);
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
                    dc,
                    label,
                    ButtonRect::new(x, 42, 44, 28),
                    theme,
                    ACTIVE_TAB.load(Ordering::SeqCst) == tab,
                );
            }
            let divider = RECT {
                left: dip(18),
                top: dip(78),
                right: dip(EXPANDED_WIDTH - 18),
                bottom: dip(79),
            };
            let divider_brush = CreateSolidBrush(colorref(theme.background));
            let _ = FillRect(dc, &divider, divider_brush);
            let _ = DeleteObject(divider_brush);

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
                    draw_text(dc, "NOW PLAYING", 22, 89, theme.accent);
                    draw_text(dc, &media_title(&media), 22, 111, theme.text);
                    draw_text(
                        dc,
                        &truncate_text(&format!("{playback} - {artist}"), 42),
                        22,
                        132,
                        theme.muted,
                    );
                    draw_button(
                        dc,
                        "PREVIOUS",
                        ButtonRect::new(22, 153, 100, 38),
                        theme,
                        false,
                    );
                    draw_button(
                        dc,
                        toggle_label,
                        ButtonRect::new(140, 153, 100, 38),
                        theme,
                        media.playback == PlaybackState::Playing,
                    );
                    draw_button(dc, "NEXT", ButtonRect::new(258, 153, 100, 38), theme, false);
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
                        AudioAvailability::Unavailable => "Output unavailable".to_owned(),
                    };
                    draw_text(dc, "MASTER OUTPUT", 22, 89, theme.accent);
                    draw_text(dc, &truncate_text(&volume_text, 42), 22, 117, theme.text);
                    draw_button(dc, "- 5%", ButtonRect::new(22, 153, 100, 38), theme, false);
                    draw_button(
                        dc,
                        if audio.muted == Some(true) {
                            "UNMUTE"
                        } else {
                            "MUTE"
                        },
                        ButtonRect::new(140, 153, 100, 38),
                        theme,
                        audio.muted == Some(true),
                    );
                    draw_button(dc, "+ 5%", ButtonRect::new(258, 153, 100, 38), theme, false);
                    draw_button(dc, "DIM", ButtonRect::new(22, 198, 100, 24), theme, false);
                    draw_text(
                        dc,
                        &brightness
                            .percent
                            .map(|value| format!("BRIGHT {value}%"))
                            .unwrap_or_else(|| "BRIGHT N/A".to_owned()),
                        140,
                        204,
                        theme.muted,
                    );
                    draw_button(
                        dc,
                        "BRIGHTEN",
                        ButtonRect::new(258, 198, 100, 24),
                        theme,
                        false,
                    );
                }
                TAB_CLIPBOARD => {
                    draw_button(
                        dc,
                        if clipboard.enabled {
                            "CAPTURE ON"
                        } else {
                            "CAPTURE OFF"
                        },
                        CLIP_CAPTURE_BUTTON,
                        theme,
                        clipboard.enabled,
                    );
                    draw_button(dc, "CLEAR", CLIP_CLEAR_BUTTON, theme, false);
                    if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
                        draw_text(dc, "Could not save setting.", 22, 128, theme.warning);
                    } else if !clipboard.enabled {
                        draw_text(
                            dc,
                            "Capture is off; clipboard is not read.",
                            22,
                            133,
                            theme.muted,
                        );
                    } else if clipboard.items.is_empty() {
                        draw_text(dc, "No copied text yet.", 22, 133, theme.muted);
                    } else {
                        for (index, item) in clipboard.items.iter().enumerate() {
                            draw_text(
                                dc,
                                &truncate_text(item, 44),
                                22,
                                125 + index as i32 * 18,
                                theme.text,
                            );
                        }
                    }
                    draw_text(
                        dc,
                        "Text only - memory only - click item to delete",
                        22,
                        204,
                        theme.muted,
                    );
                }
                TAB_TIMER => {
                    let countdown_selected =
                        TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN;
                    let stopwatch_selected =
                        TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH;
                    draw_button(
                        dc,
                        "COUNTDOWN",
                        ButtonRect::new(22, 86, 104, 28),
                        theme,
                        countdown_selected,
                    );
                    draw_button(
                        dc,
                        "STOPWATCH",
                        ButtonRect::new(138, 86, 104, 28),
                        theme,
                        stopwatch_selected,
                    );
                    draw_button(
                        dc,
                        "FOCUS",
                        ButtonRect::new(254, 86, 104, 28),
                        theme,
                        TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO,
                    );
                    if countdown_selected {
                        draw_text(
                            dc,
                            if timer_finished {
                                "00:00 - COMPLETE".to_owned()
                            } else {
                                format_timer(remaining_seconds)
                            }
                            .as_str(),
                            22,
                            120,
                            theme.text,
                        );
                        draw_button(dc, "5 MIN", ButtonRect::new(22, 142, 88, 28), theme, false);
                        draw_button(
                            dc,
                            "10 MIN",
                            ButtonRect::new(140, 142, 88, 28),
                            theme,
                            false,
                        );
                        draw_button(
                            dc,
                            "25 MIN",
                            ButtonRect::new(258, 142, 98, 28),
                            theme,
                            false,
                        );
                        draw_button(
                            dc,
                            "- 1 MIN",
                            ButtonRect::new(22, 176, 88, 34),
                            theme,
                            false,
                        );
                        draw_button(
                            dc,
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
                            dc,
                            "+ 1 MIN",
                            ButtonRect::new(258, 176, 98, 34),
                            theme,
                            false,
                        );
                    } else if stopwatch_selected {
                        draw_text(dc, &format_stopwatch(elapsed_seconds), 22, 130, theme.text);
                        draw_button(dc, "RESET", ButtonRect::new(60, 164, 100, 36), theme, false);
                        draw_button(
                            dc,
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
                            FocusPhase::Focus => {
                                format!("FOCUS {}/4", completed_focus_sessions % 4 + 1)
                            }
                            FocusPhase::Break if completed_focus_sessions.is_multiple_of(4) => {
                                "LONG BREAK".to_owned()
                            }
                            FocusPhase::Break => "SHORT BREAK".to_owned(),
                        };
                        draw_text(dc, &title, 22, 124, theme.accent);
                        draw_text(dc, &format_timer(focus_remaining), 22, 145, theme.text);
                        draw_button(dc, "RESET", ButtonRect::new(60, 164, 100, 36), theme, false);
                        draw_button(
                            dc,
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
                        .map(|value| format!("Memory in use: {value}%"))
                        .unwrap_or_else(|| "Memory in use: unavailable".to_owned());
                    let battery = match system.battery {
                        BatteryStatus::Percent(value) => format!("Battery: {value}%"),
                        BatteryStatus::NoBattery => "Battery: not detected".to_owned(),
                        BatteryStatus::Unavailable => "Battery: unavailable".to_owned(),
                    };
                    let network = match (
                        system.download_bytes_per_second,
                        system.upload_bytes_per_second,
                    ) {
                        (Some(download), Some(upload)) => format!(
                            "Network RX {} TX {}",
                            format_network_rate(download),
                            format_network_rate(upload)
                        ),
                        _ => "Network throughput: unavailable".to_owned(),
                    };
                    let lock_status = format!(
                        "CAPS: {}  NUM: {}",
                        if lock_keys.caps_lock { "ON" } else { "off" },
                        if lock_keys.num_lock { "ON" } else { "off" }
                    );
                    let privacy_text = format!(
                        "Privacy: Cam {} | Mic {}",
                        if privacy.camera_active {
                            "ACTIVE"
                        } else {
                            "off"
                        },
                        if privacy.microphone_active {
                            "ACTIVE"
                        } else {
                            "off"
                        }
                    );
                    draw_text(dc, "SYSTEM STATUS", 22, 86, theme.accent);
                    draw_text(
                        dc,
                        &lock_status,
                        236,
                        86,
                        if lock_keys.caps_lock {
                            theme.warning
                        } else {
                            theme.muted
                        },
                    );
                    draw_text(dc, &cpu, 22, 105, theme.text);
                    draw_text(dc, &memory, 22, 124, theme.text);
                    draw_text(dc, &battery, 22, 143, theme.text);
                    draw_text(dc, &truncate_text(&network, 42), 22, 162, theme.text);
                    draw_text(
                        dc,
                        &privacy_text,
                        22,
                        181,
                        if privacy.camera_active || privacy.microphone_active {
                            theme.warning
                        } else {
                            theme.muted
                        },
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
                        dc,
                        &reminder_label,
                        WATER_TOGGLE_BUTTON,
                        theme,
                        reminder_running,
                    );
                    draw_button(dc, "RESET", WATER_RESET_BUTTON, theme, false);
                }
                TAB_SHELF => {
                    draw_text(dc, "FILE SHELF", 22, 89, theme.accent);
                    draw_button(dc, "NOTES", SHELF_NOTES_BUTTON, theme, false);
                    draw_button(dc, "CLEAR", SHELF_CLEAR_BUTTON, theme, false);
                    if shelf_items.is_empty() {
                        draw_text(
                            dc,
                            "Drop up to 4 files onto the island.",
                            22,
                            132,
                            theme.text,
                        );
                        draw_text(dc, "Click a file below to open it.", 22, 156, theme.muted);
                    } else {
                        for (index, path) in shelf_items.iter().enumerate() {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            draw_button(
                                dc,
                                &truncate_text(&name, 40),
                                ButtonRect::new(22, 120 + index as i32 * 18, 336, 18),
                                theme,
                                false,
                            );
                        }
                    }
                    if SHELF_OPEN_ERROR.load(Ordering::SeqCst) {
                        draw_text(dc, "Could not open that item.", 22, 205, theme.warning);
                    } else {
                        draw_text(
                            dc,
                            "Paths stay in memory; no files are copied.",
                            22,
                            205,
                            theme.muted,
                        );
                    }
                }
                TAB_SETTINGS => {
                    let colors_page = STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS;
                    draw_button(dc, "COLORS", STYLE_COLORS_BUTTON, theme, colors_page);
                    draw_button(dc, "OPTIONS", STYLE_OPTIONS_BUTTON, theme, !colors_page);
                    draw_text(
                        dc,
                        if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
                            "Could not save settings."
                        } else if !colors_page && STARTUP_SETTING_ERROR.load(Ordering::SeqCst) {
                            "Could not update startup setting."
                        } else if colors_page {
                            "Choose a color palette"
                        } else {
                            "App behavior and shape"
                        },
                        20,
                        118,
                        theme.muted,
                    );
                    if colors_page {
                        for (index, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
                            let column = (index % 4) as i32;
                            let row = (index / 4) as i32;
                            let x = 18 + column * 86;
                            let y = 136 + row * 32;
                            let selected = theme.preset_name() == Some(*name);
                            draw_button(
                                dc,
                                &name.to_uppercase(),
                                ButtonRect::new(x, y, 82, 26),
                                theme,
                                selected,
                            );
                        }
                        draw_button(
                            dc,
                            "CUSTOM ACCENT",
                            STYLE_CUSTOM_ACCENT_BUTTON,
                            theme,
                            theme.preset_name().is_none(),
                        );
                    } else {
                        draw_button(
                            dc,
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
                            dc,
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
                            dc,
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
                            dc,
                            &format!("OVERLAY SHAPE: {}", settings.shape.label()),
                            STYLE_SHAPE_BUTTON,
                            theme,
                            true,
                        );
                    }
                }
                _ => {
                    ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
                }
            }
        } else {
            let (title, subtitle) = if timer_finished {
                ("TIMER FINISHED".to_owned(), "Tap to restart".to_owned())
            } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH {
                (
                    "STOPWATCH".to_owned(),
                    format!("Elapsed {}", format_stopwatch(elapsed_seconds)),
                )
            } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO {
                (
                    match focus_phase {
                        FocusPhase::Focus => "FOCUS SESSION".to_owned(),
                        FocusPhase::Break => "BREAK".to_owned(),
                    },
                    format!("Remaining {}", format_timer(focus_remaining)),
                )
            } else if timer_running {
                (
                    "TIMER".to_owned(),
                    format!("Remaining {}", format_timer(remaining_seconds)),
                )
            } else if media.availability == Availability::Ready {
                (
                    media_title(&media),
                    truncate_text(
                        if media.artist.is_empty() {
                            "Tap to open controls"
                        } else {
                            &media.artist
                        },
                        22,
                    ),
                )
            } else if privacy.camera_active || privacy.microphone_active {
                let active = match (privacy.camera_active, privacy.microphone_active) {
                    (true, true) => "CAM + MIC ACTIVE",
                    (true, false) => "CAMERA ACTIVE",
                    (false, true) => "MICROPHONE ACTIVE",
                    (false, false) => unreachable!(),
                };
                ("SUPERIOR ISLAND".to_owned(), active.to_owned())
            } else {
                (
                    "SUPERIOR ISLAND".to_owned(),
                    match media.availability {
                        Availability::NoSession => "Tap to open controls".to_owned(),
                        Availability::Unavailable => "Media service unavailable".to_owned(),
                        Availability::Ready => "Tap to open controls".to_owned(),
                    },
                )
            };
            if !title_font.0.0.is_null() {
                let _ = SelectObject(dc, title_font.0);
            }
            draw_text(dc, &truncate_text(&title, 18), 32, 6, theme.text);
            if !body_font.0.0.is_null() {
                let _ = SelectObject(dc, body_font.0);
            }
            draw_text(
                dc,
                &truncate_text(&subtitle, 20),
                32,
                25,
                if privacy.camera_active || privacy.microphone_active {
                    theme.warning
                } else {
                    theme.muted
                },
            );
            if privacy.camera_active || privacy.microphone_active {
                let dot = RECT {
                    left: dip(162),
                    top: dip(20),
                    right: dip(170),
                    bottom: dip(28),
                };
                let dot_brush = CreateSolidBrush(colorref(theme.warning));
                let _ = FillRect(dc, &dot, dot_brush);
                let _ = DeleteObject(dot_brush);
            }
        }

        if let Some(prev) = prev_font {
            let _ = SelectObject(dc, prev);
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

    let (media, media_worker) = MediaClient::start_with_notify(0, 0);
    let (audio, audio_worker) = AudioClient::start_with_notify(0, 0);
    let (brightness, brightness_worker) = BrightnessClient::start_with_notify(0, 0);
    let (system, system_worker) = SystemClient::start_with_notify(0, 0);
    let (privacy, privacy_worker) = PrivacyClient::start_with_notify(0, 0);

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
    println!("Lock keys: {:?}", read_lock_keys());

    media.shutdown();
    audio.shutdown();
    brightness.shutdown();
    system.shutdown();
    privacy.shutdown();
    let _ = media_worker.join();
    let _ = audio_worker.join();
    let _ = brightness_worker.join();
    let _ = system_worker.join();
    let _ = privacy_worker.join();
    println!("RESULT: probe completed");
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
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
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
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            PCWSTR(class_name.as_ptr()),
            w!("SuperiorIsland"),
            WS_POPUP,
            (GetSystemMetrics(SM_CXSCREEN) - dip(COLLAPSED_WIDTH)) / 2,
            dip(8),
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
        drop(mutex);
    }

    let _ = feature_modules;
}

#[cfg(test)]
mod tests {
    use super::{
        COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH, TAB_MEDIA,
        TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM, colorref, countdown_tick_interval_ms,
        format_network_rate, format_stopwatch, is_shell_desktop_class, rect_covers_monitor,
        rgb_from_colorref, scale_for_dpi, settings_palette_index, should_suppress_for_fullscreen,
        tab_at, window_height, window_width,
    };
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
}
