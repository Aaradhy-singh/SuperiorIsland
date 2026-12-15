#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio;
mod clipboard;
mod media;
mod modules;
mod settings;
mod theme;

use audio::{AudioAction, AudioAvailability, AudioClient, AudioSnapshot};
use clipboard::{ClipboardClient, ClipboardSnapshot};
use media::{Availability, MediaClient, MediaSnapshot, PlaybackState, TransportAction};
use settings::Settings;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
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
const PROVIDER_TIMER_ID: usize = 2;
const PROVIDER_REFRESH_MS: u32 = 750;
const WM_FOREGROUND_CHANGED: u32 = WM_APP + 1;
static EXPANDED: AtomicBool = AtomicBool::new(false);
static ACTIVE_TAB: AtomicU32 = AtomicU32::new(TAB_MEDIA);
static DPI: AtomicU32 = AtomicU32::new(96);
static FOREGROUND_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static FULLSCREEN_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_FULLSCREEN: AtomicBool = AtomicBool::new(false);
static SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
static WAS_VISIBLE_BEFORE_LOCK: AtomicBool = AtomicBool::new(false);
static SETTINGS: OnceLock<Settings> = OnceLock::new();
static MEDIA: OnceLock<MediaClient> = OnceLock::new();
static AUDIO: OnceLock<AudioClient> = OnceLock::new();
static CLIPBOARD: OnceLock<ClipboardClient> = OnceLock::new();
static CLIPBOARD_SETTING_ERROR: AtomicBool = AtomicBool::new(false);

fn wstr(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn colorref(rgb: u32) -> COLORREF {
    let red = (rgb >> 16) & 0xFF;
    let green = (rgb >> 8) & 0xFF;
    let blue = rgb & 0xFF;
    COLORREF(red | (green << 8) | (blue << 16))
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
        let (x, y) = foreground_monitor_work_area(hwnd)
            .map(|work| {
                (
                    work.left + (work.right - work.left - width).max(0) / 2,
                    work.top + dip(8),
                )
            })
            .unwrap_or_else(|| ((GetSystemMetrics(SM_CXSCREEN) - width) / 2, dip(8)));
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
        let suppress = SETTINGS
            .get()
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
        let height = window_height(expanded);
        let region = CreateRoundRectRgn(
            0,
            0,
            dip(window_width(expanded)),
            dip(height),
            dip(48),
            dip(48),
        );
        if SetWindowRgn(hwnd, region, true) == 0 {
            let _ = DeleteObject(region);
        }
    }
}

unsafe fn draw_text(dc: HDC, text: &str, x: i32, y: i32, color: u32) {
    unsafe {
        let text = text.encode_utf16().collect::<Vec<_>>();
        let _ = SetTextColor(dc, colorref(color));
        let _ = TextOutW(dc, dip(x), dip(y), &text);
    }
}

unsafe fn draw_button(
    dc: HDC,
    text: &str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    theme: theme::Theme,
    selected: bool,
) {
    unsafe {
        let region = CreateRoundRectRgn(
            dip(x),
            dip(y),
            dip(x + width),
            dip(y + height),
            dip(height),
            dip(height),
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
            dip(x) + (dip(width) - size.cx) / 2
        } else {
            dip(x + 8)
        };
        let text_y = if measured {
            dip(y) + (dip(height) - size.cy) / 2
        } else {
            dip(y + 5)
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
        let provider_active = ACTIVE_TAB.load(Ordering::SeqCst) != TAB_CLIPBOARD;
        if enabled && provider_active && IsWindowVisible(hwnd).as_bool() {
            if SetTimer(hwnd, PROVIDER_TIMER_ID, PROVIDER_REFRESH_MS, None) == 0 {
                eprintln!("Could not start the provider refresh timer.");
            }
            refresh_active_provider();
        } else {
            let _ = KillTimer(hwnd, PROVIDER_TIMER_ID);
        }
    }
}

fn refresh_active_provider() {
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
        }
        TAB_CLIPBOARD => {}
        _ => ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst),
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

fn save_clipboard_setting(enabled: bool) -> bool {
    let Some(mut settings) = SETTINGS.get().cloned() else {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    };
    let Some(clipboard) = CLIPBOARD.get() else {
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    };
    let previous_enabled = clipboard.snapshot().enabled;
    clipboard.set_enabled(enabled);
    settings.clipboard_enabled = enabled;
    if let Err(error) = settings.save() {
        eprintln!("Could not save clipboard setting: {error}");
        clipboard.set_enabled(previous_enabled);
        CLIPBOARD_SETTING_ERROR.store(true, Ordering::SeqCst);
        return false;
    }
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
        match message {
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_HOTKEY if wparam.0 == HOTKEY_ID as usize => {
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
                LRESULT(0)
            }
            WM_FOREGROUND_CHANGED | WM_DISPLAYCHANGE => {
                update_fullscreen_state(hwnd);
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
            WM_DPICHANGED => {
                let new_dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
                if new_dpi > 0 {
                    DPI.store(new_dpi, Ordering::SeqCst);
                }
                set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
                position_overlay(hwnd);
                update_fullscreen_state(hwnd);
                let _ = InvalidateRect(hwnd, None, true);
                LRESULT(0)
            }
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            WM_LBUTTONUP => {
                let x = unscale((lparam.0 as u16) as i32);
                let y = unscale(((lparam.0 >> 16) as i16) as i32);
                if EXPANDED.load(Ordering::SeqCst) && (8..=34).contains(&y) && x >= 296 {
                    EXPANDED.store(false, Ordering::SeqCst);
                    set_window_shape(hwnd, false);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, false);
                } else if EXPANDED.load(Ordering::SeqCst) && (42..=70).contains(&y) {
                    let tab = if (18..=126).contains(&x) {
                        Some(TAB_MEDIA)
                    } else if (136..=244).contains(&x) {
                        Some(TAB_VOLUME)
                    } else if (254..=362).contains(&x) {
                        Some(TAB_CLIPBOARD)
                    } else {
                        None
                    };
                    if let Some(tab) = tab {
                        ACTIVE_TAB.store(tab, Ordering::SeqCst);
                        update_active_provider_timer(hwnd, true);
                    }
                } else if EXPANDED.load(Ordering::SeqCst) {
                    match ACTIVE_TAB.load(Ordering::SeqCst) {
                        TAB_MEDIA if (150..=194).contains(&y) => {
                            if let Some(media) = MEDIA.get() {
                                let action = if x < 130 {
                                    TransportAction::Previous
                                } else if x < 250 {
                                    TransportAction::TogglePlayback
                                } else {
                                    TransportAction::Next
                                };
                                media.transport(action);
                            }
                        }
                        TAB_VOLUME if (150..=194).contains(&y) => {
                            if let Some(audio) = AUDIO.get() {
                                let action = if x < 130 {
                                    AudioAction::Down
                                } else if x < 250 {
                                    AudioAction::ToggleMute
                                } else {
                                    AudioAction::Up
                                };
                                audio.action(action);
                            }
                        }
                        TAB_CLIPBOARD if (84..=118).contains(&y) => {
                            if x < 235 {
                                if let Some(clipboard) = CLIPBOARD.get() {
                                    let enabled = clipboard.snapshot().enabled;
                                    let _ = save_clipboard_setting(!enabled);
                                }
                            } else if let Some(clipboard) = CLIPBOARD.get() {
                                clipboard.clear();
                            }
                        }
                        TAB_CLIPBOARD if (120..=191).contains(&y) => {
                            let index = ((y - 120) / 18) as usize;
                            if let Some(clipboard) = CLIPBOARD.get() {
                                clipboard.delete(index);
                            }
                        }
                        _ => {
                            let expanded = false;
                            EXPANDED.store(expanded, Ordering::SeqCst);
                            set_window_shape(hwnd, expanded);
                            position_overlay(hwnd);
                            update_active_provider_timer(hwnd, expanded);
                        }
                    }
                } else {
                    let expanded = true;
                    EXPANDED.store(expanded, Ordering::SeqCst);
                    set_window_shape(hwnd, expanded);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, expanded);
                }
                let _ = InvalidateRect(hwnd, None, true);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == PROVIDER_TIMER_ID => {
                if let Some(media) = MEDIA.get() {
                    if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA {
                        media.refresh();
                    }
                }
                if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_VOLUME {
                    if let Some(audio) = AUDIO.get() {
                        audio.refresh();
                    }
                }
                let _ = InvalidateRect(hwnd, None, true);
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                let theme = SETTINGS
                    .get()
                    .map(|settings| settings.theme)
                    .unwrap_or_default();
                let expanded = EXPANDED.load(Ordering::SeqCst);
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
                let media = MEDIA
                    .get()
                    .map(MediaClient::snapshot)
                    .unwrap_or_else(MediaSnapshot::no_session);
                let audio = AUDIO
                    .get()
                    .map(AudioClient::snapshot)
                    .unwrap_or_else(AudioSnapshot::unavailable);
                let clipboard = CLIPBOARD
                    .get()
                    .map(ClipboardClient::snapshot)
                    .unwrap_or_else(ClipboardSnapshot::default);
                if expanded {
                    draw_text(dc, "SUPERIOR ISLAND", 42, 10, theme.text);
                    draw_button(dc, "HIDE", 296, 9, 66, 26, theme, false);
                    draw_button(
                        dc,
                        "MEDIA",
                        18,
                        42,
                        108,
                        28,
                        theme,
                        ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA,
                    );
                    draw_button(
                        dc,
                        "VOLUME",
                        136,
                        42,
                        108,
                        28,
                        theme,
                        ACTIVE_TAB.load(Ordering::SeqCst) == TAB_VOLUME,
                    );
                    draw_button(
                        dc,
                        "CLIPBOARD",
                        254,
                        42,
                        108,
                        28,
                        theme,
                        ACTIVE_TAB.load(Ordering::SeqCst) == TAB_CLIPBOARD,
                    );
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
                            draw_button(dc, "PREVIOUS", 22, 153, 100, 38, theme, false);
                            draw_button(
                                dc,
                                toggle_label,
                                140,
                                153,
                                100,
                                38,
                                theme,
                                media.playback == PlaybackState::Playing,
                            );
                            draw_button(dc, "NEXT", 258, 153, 100, 38, theme, false);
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
                            draw_button(dc, "- 5%", 22, 153, 100, 38, theme, false);
                            draw_button(
                                dc,
                                if audio.muted == Some(true) {
                                    "UNMUTE"
                                } else {
                                    "MUTE"
                                },
                                140,
                                153,
                                100,
                                38,
                                theme,
                                audio.muted == Some(true),
                            );
                            draw_button(dc, "+ 5%", 258, 153, 100, 38, theme, false);
                        }
                        TAB_CLIPBOARD => {
                            draw_button(
                                dc,
                                if clipboard.enabled {
                                    "CAPTURE ON"
                                } else {
                                    "CAPTURE OFF"
                                },
                                20,
                                86,
                                210,
                                30,
                                theme,
                                clipboard.enabled,
                            );
                            draw_button(dc, "CLEAR", 240, 86, 122, 30, theme, false);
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
                                        127 + index as i32 * 18,
                                        theme.text,
                                    );
                                }
                            }
                            draw_text(
                                dc,
                                "Text only - memory only - click item to delete",
                                22,
                                205,
                                theme.muted,
                            );
                        }
                        _ => {
                            ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
                        }
                    }
                } else {
                    let (title, subtitle) = if media.availability == Availability::Ready {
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
                    draw_text(dc, &truncate_text(&title, 19), 32, 6, theme.text);
                    draw_text(dc, &truncate_text(&subtitle, 18), 32, 27, theme.muted);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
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

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--selftest") {
        selftest();
        return;
    }

    let mut settings = Settings::load();
    if let Some(index) = args.iter().position(|arg| arg == "--theme") {
        let Some(name) = args.get(index + 1) else {
            eprintln!("Usage: superior-island --theme <midnight|ocean|sunset>");
            return;
        };
        let Some(theme) = theme::Theme::named(name) else {
            eprintln!("Unknown theme '{name}'. Choose midnight, ocean, or sunset.");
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
    let _ = SETTINGS.set(settings.clone());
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

        let mutex_name = wstr("Local\\SuperiorIsland.SingleInstance");
        let mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = DestroyWindow(hwnd);
            return;
        }

        let (media_client, _media_worker) = MediaClient::start();
        let _ = MEDIA.set(media_client);
        let (audio_client, _audio_worker) = AudioClient::start();
        let _ = AUDIO.set(audio_client);
        let (clipboard_client, _clipboard_worker) =
            ClipboardClient::start(settings.clipboard_enabled);
        let _ = CLIPBOARD.set(clipboard_client);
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
        if let Some(clipboard) = CLIPBOARD.get() {
            clipboard.shutdown();
        }
        drop(mutex);
    }

    let _ = feature_modules;
}

#[cfg(test)]
mod tests {
    use super::{
        COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH, is_shell_desktop_class,
        rect_covers_monitor, scale_for_dpi, should_suppress_for_fullscreen, window_height,
        window_width,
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
}
