use crate::audio::AudioAction;
use crate::backdrop::BackdropSyncSpec;
use crate::brightness::BrightnessAction;
use crate::capture::{CaptureMode, CaptureOutcome, start_capture_session, take_latest_outcome};
use crate::controls::ControlsAction;
use crate::gpu::{
    CompositorRebuildBudget, GpuCompositor, MAX_COMPOSITOR_REBUILDS, PresentErrorClass,
    RebuildDecision, ShaderFrameParams,
};
use crate::launcher::{execute_target, search_targets};
use crate::lookup::LookupStatus;
use crate::media::{MediaSnapshot, PlaybackState, TransportAction, ensure_contrast_against_bg};
use crate::notifications::{AppNotification, NotificationAccess, has_package_identity};
use crate::render::{
    Renderer, adaptive_frame_interval_ms, colorref, rgb_from_colorref, scale_for_dpi,
};
use crate::settings::{
    AccentMode, AnimatedBackground, AnimationStyle, BackdropMaterial, CollapsedPillMode,
    EdgePosition, MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings, SpectrumStyle,
    TOP_GAP_PRESETS, next_scale_percent, next_top_gap_dip,
};
use crate::shelf::{FileShelf, MAX_SHELF_ITEMS, ShelfItem, start_file_drag};
use crate::state::*;
use crate::timer::{PomodoroTimer, Stopwatch};
use crate::ui::{effective_theme, paint_layered_overlay_with_snaps, paint_morph_overlay};
use crate::{
    add_tray_icon, close_quick_lookup, open_quick_lookup, remove_tray_icon, reveal_overlay,
    show_tray_menu, submit_quick_lookup, theme, toggle_game_hud, toggle_overlay,
};
use std::ffi::OsString;
use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::Dialogs::{
    CC_RGBINIT, CHOOSECOLORW, ChooseColorW, GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER,
    OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS, OPENFILENAMEW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub(crate) fn should_display_alert_with_focus(hwnd: HWND, label: &str, urgent: bool) -> bool {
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

pub(crate) fn toggle_focus_mode(hwnd: HWND) {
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

pub(crate) fn open_shelf_file_picker(hwnd: HWND) {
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

pub(crate) fn parse_ofn_multiselect_paths(buf: &[u16]) -> Vec<PathBuf> {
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

pub(crate) unsafe fn choose_custom_accent(hwnd: HWND, initial: u32) -> Option<u32> {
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

pub(crate) fn window_height(expanded: bool) -> i32 {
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

pub(crate) fn window_width(expanded: bool) -> i32 {
    if expanded {
        EXPANDED_WIDTH
    } else {
        active_collapsed_dims().0
    }
}

pub(crate) fn current_dimensions_dip_f() -> (f32, f32) {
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

pub(crate) fn current_dimensions_dip() -> (i32, i32) {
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

pub(crate) fn rect_covers_monitor(window: RECT, monitor: RECT) -> bool {
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

pub(crate) fn is_shell_desktop_class(class_name: &str) -> bool {
    [
        "Progman",
        "WorkerW",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
    ]
    .iter()
    .any(|shell_class| class_name.eq_ignore_ascii_case(shell_class))
}

pub(crate) fn should_suppress_for_fullscreen(
    suppression_enabled: bool,
    shell_desktop_foreground: bool,
    foreground_covers_monitor: bool,
) -> bool {
    suppression_enabled && !shell_desktop_foreground && foreground_covers_monitor
}

pub(crate) fn compute_overlay_origin_for_edge(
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
pub(crate) fn compute_overlay_origin(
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

pub(crate) fn invalidate_monitor_cache() {
    if let Some(slot) = MONITOR_CACHE.get()
        && let Ok(mut guard) = slot.lock()
    {
        *guard = None;
    }
}

pub(crate) unsafe fn target_monitor_info(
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

pub(crate) fn set_high_res_timer(enable: bool) {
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

pub(crate) fn shader_time_seconds() -> f32 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_secs_f32()
}

pub(crate) fn elapsed_ms_since_start() -> u64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

pub(crate) fn should_poll_media_on_heartbeat(
    last_poll_ms: u64,
    now_ms: u64,
    expanded: bool,
    pill_shows_media: bool,
) -> bool {
    !expanded
        && pill_shows_media
        && now_ms.saturating_sub(last_poll_ms) >= MEDIA_COLLAPSED_POLL_MS as u64
}

pub(crate) fn effective_shader_time_seconds(settings: &Settings) -> f32 {
    if HEARTBEAT_ACTIVE.load(Ordering::Acquire) && HAS_FROZEN_SHADER_TIME.load(Ordering::Acquire) {
        return f32::from_bits(FROZEN_SHADER_TIME_BITS.load(Ordering::Acquire));
    }
    if settings.animated_background == AnimatedBackground::Off
        && !ANIM_ACTIVE.load(Ordering::SeqCst)
    {
        return 0.75;
    }
    shader_time_seconds()
}

pub(crate) fn parse_frame_stats_env(val: Option<&std::ffi::OsStr>) -> bool {
    val.is_some_and(|v| v == "1")
}

pub(crate) fn frame_stats_enabled() -> bool {
    *FRAME_STATS_ENABLED.get_or_init(|| {
        parse_frame_stats_env(std::env::var_os("SUPERIORISLAND_FRAME_STATS").as_deref())
    })
}

pub(crate) fn flush_frame_stats() {
    if !frame_stats_enabled() {
        return;
    }
    let presented = FRAMES_PRESENTED_COUNT.load(Ordering::Relaxed);
    let heartbeat = HEARTBEAT_TICKS_COUNT.load(Ordering::Relaxed);
    let prev_p = LAST_FLUSHED_FRAMES.swap(presented, Ordering::AcqRel);
    let prev_h = LAST_FLUSHED_HEARTBEAT.swap(heartbeat, Ordering::AcqRel);
    let dp = presented.saturating_sub(prev_p);
    let dh = heartbeat.saturating_sub(prev_h);
    let elapsed_s = shader_time_seconds();
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let line = format!(
        "[{ts}] presented={presented} (+{dp}) heartbeat_ticks={heartbeat} (+{dh}) elapsed_s={elapsed_s:.1}\n"
    );
    crate::modules::append_bounded_log(
        &Settings::dir().join("frame-stats.txt"),
        &line,
        FRAME_STATS_MAX_BYTES,
    );
}

pub(crate) unsafe fn stop_heartbeat_timer(hwnd: HWND) {
    if HEARTBEAT_ACTIVE.swap(false, Ordering::AcqRel) {
        HAS_FROZEN_SHADER_TIME.store(false, Ordering::Release);
    }
    unsafe {
        let _ = KillTimer(hwnd, HEARTBEAT_TIMER_ID);
    }
}

pub(crate) unsafe fn enter_heartbeat_mode(hwnd: HWND, render_final_frame: bool) {
    let frozen = shader_time_seconds();
    FROZEN_SHADER_TIME_BITS.store(frozen.to_bits(), Ordering::Release);
    HAS_FROZEN_SHADER_TIME.store(true, Ordering::Release);
    HEARTBEAT_ACTIVE.store(true, Ordering::Release);
    if render_final_frame {
        NEEDS_PRESENT.store(false, Ordering::Release);
        unsafe { step_expand_animation(hwnd) };
    }
    LAST_MEDIA_POLL_MS.store(elapsed_ms_since_start(), Ordering::Release);
    set_high_res_timer(false);
    unsafe {
        if SetTimer(hwnd, HEARTBEAT_TIMER_ID, HEARTBEAT_MS, None) == 0 {
            eprintln!("Could not start the idle heartbeat timer.");
        }
    }
}

pub(crate) unsafe fn wake_from_heartbeat(hwnd: HWND) {
    let was_heartbeat = HEARTBEAT_ACTIVE.swap(false, Ordering::AcqRel);
    HAS_FROZEN_SHADER_TIME.store(false, Ordering::Release);
    if was_heartbeat {
        unsafe {
            let _ = KillTimer(hwnd, HEARTBEAT_TIMER_ID);
        }
        if !settings_snapshot().is_some_and(|s| s.reduced_motion) {
            set_high_res_timer(true);
        }
        NEEDS_PRESENT.store(true, Ordering::Release);
    }
}

pub(crate) fn clock_display_active(
    settings: &Settings,
    expanded: bool,
    active_tab: u32,
    lookup_open: bool,
    maximized_slim: bool,
) -> bool {
    if lookup_open {
        return false;
    }
    if expanded {
        active_tab == TAB_PLAN
    } else {
        (settings.slim_on_maximized && maximized_slim)
            || effective_pill_mode(settings).shows_clock()
    }
}

pub(crate) fn should_arm_clock_rollover(
    visible: bool,
    fullscreen_suppressed: bool,
    session_locked: bool,
    suspended: bool,
    drive_mode: FrameDriveMode,
    clock_visible: bool,
) -> bool {
    visible
        && !fullscreen_suppressed
        && !session_locked
        && !suspended
        && drive_mode == FrameDriveMode::Stopped
        && clock_visible
}

pub(crate) fn should_arm_clock_rollover_now(hwnd: HWND, settings: &Settings) -> bool {
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() };
    let clock_visible = clock_display_active(
        settings,
        EXPANDED.load(Ordering::SeqCst),
        ACTIVE_TAB.load(Ordering::SeqCst),
        LOOKUP_UI_OPEN.load(Ordering::SeqCst),
        MAXIMIZED_SLIM.load(Ordering::SeqCst),
    );
    should_arm_clock_rollover(
        visible,
        FULLSCREEN_SUPPRESSED.load(Ordering::SeqCst),
        SESSION_LOCKED.load(Ordering::SeqCst),
        SYSTEM_SUSPENDED.load(Ordering::SeqCst),
        current_frame_drive_mode(settings),
        clock_visible,
    )
}

pub(crate) unsafe fn stop_clock_rollover_timer(hwnd: HWND) {
    if CLOCK_ROLLOVER_ARMED.swap(false, Ordering::AcqRel) {
        unsafe {
            let _ = KillTimer(hwnd, CLOCK_ROLLOVER_TIMER_ID);
        }
    }
}

pub(crate) unsafe fn arm_clock_rollover_timer(hwnd: HWND) {
    // Target ~15 ms past the next minute boundary so Win32 timer jitter rarely wakes at :59.99x.
    let delay_ms = crate::calendar::ms_until_next_minute_now()
        .saturating_add(15)
        .clamp(15, 60_050);
    unsafe {
        if SetTimer(hwnd, CLOCK_ROLLOVER_TIMER_ID, delay_ms, None) != 0 {
            CLOCK_ROLLOVER_ARMED.store(true, Ordering::Release);
        } else {
            CLOCK_ROLLOVER_ARMED.store(false, Ordering::Release);
        }
    }
}

pub(crate) unsafe fn sync_clock_rollover_timer(hwnd: HWND) {
    let settings = settings_snapshot().unwrap_or_default();
    if should_arm_clock_rollover_now(hwnd, &settings) {
        if !CLOCK_ROLLOVER_ARMED.load(Ordering::Acquire) {
            unsafe { arm_clock_rollover_timer(hwnd) };
        }
    } else {
        unsafe { stop_clock_rollover_timer(hwnd) };
    }
}

#[cfg(test)]
pub(crate) use superior_core::layout::visualizer_visible;
pub(crate) use superior_core::layout::{
    FrameDriveInputs, FrameDriveMode, decide_frame_drive, effective_drive_target_fps,
};

pub(crate) fn effective_drive_target_fps_now(settings: &Settings) -> u32 {
    effective_drive_target_fps(current_frame_drive_inputs(settings), settings.target_fps)
}

pub(crate) fn current_frame_drive_inputs(settings: &Settings) -> FrameDriveInputs {
    let expanded = EXPANDED.load(Ordering::SeqCst);
    let anim_active = ANIM_ACTIVE.load(Ordering::SeqCst);
    let slim_active = settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst);
    let (hover_glow_settling, transition_running) = SPRING_RIG
        .get()
        .and_then(|m| {
            m.try_lock()
                .ok()
                .map(|r| (r.has_hover_glow_settling(), r.has_active_transition()))
        })
        .unwrap_or((false, anim_active));
    let pointer_over_island = HOVER_POS
        .get()
        .and_then(|m| m.try_lock().ok().and_then(|g| *g))
        .is_some();
    FrameDriveInputs {
        anim_active,
        reduced_motion: settings.reduced_motion,
        shader_animated: settings.theme.effect.is_animated(),
        expanded,
        spectrum_ready: SPECTRUM.get().is_some(),
        media_playing: MEDIA
            .get()
            .is_some_and(|m| m.snapshot().playback == PlaybackState::Playing),
        spectrum_enabled: settings.spectrum_style != SpectrumStyle::Off,
        on_media_tab: ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA,
        pill_shows_media: !slim_active && effective_pill_mode(settings).shows_media(),
        lookup_open: LOOKUP_UI_OPEN.load(Ordering::SeqCst),
        pointer_over_island,
        hover_glow_settling,
        transition_running,
        animated_background: settings.animated_background,
    }
}

pub(crate) fn current_frame_drive_mode(settings: &Settings) -> FrameDriveMode {
    decide_frame_drive(current_frame_drive_inputs(settings))
}

pub(crate) unsafe fn origin_from_monitor(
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

pub(crate) unsafe fn present_overlay(hwnd: HWND) {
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
    if !HAS_GPU_COMPOSITOR.load(Ordering::Acquire)
        && GPU_REBUILD_PENDING.swap(false, Ordering::AcqRel)
        && let Some(gpu_slot) = GPU_COMPOSITOR.get()
        && let Ok(mut guard) = gpu_slot.lock()
        && guard.is_none()
    {
        let decision = GPU_REBUILD_BUDGET
            .get_or_init(|| Mutex::new(CompositorRebuildBudget::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .try_consume(Instant::now());
        match decision {
            RebuildDecision::Allow => {
                unsafe { restore_non_layered_exstyle_if_added(hwnd) };
                let cap_w = (dip(EXPANDED_WIDTH + SHADOW_PAD * 2) as u32).max(600);
                let cap_h = (dip(EXPANDED_HEIGHT + SHADOW_PAD * 2) as u32).max(400);
                if let Some(new_gpu) = GpuCompositor::try_create(hwnd, cap_w, cap_h) {
                    GPU_WAITABLE_HANDLE
                        .store(new_gpu.waitable_handle().0 as isize, Ordering::Release);
                    HAS_GPU_COMPOSITOR.store(true, Ordering::Release);
                    *guard = Some(new_gpu);
                    *LAST_HWND_RECT
                        .get_or_init(|| Mutex::new((0, 0, 0, 0)))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = (0, 0, 0, 0);
                } else {
                    GPU_REBUILD_PENDING.store(true, Ordering::Release);
                }
            }
            RebuildDecision::ExhaustedJustNow => {
                let ts = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let line = format!(
                    "[{ts}] gpu: compositor rebuild limit ({MAX_COMPOSITOR_REBUILDS}/30s) exceeded; staying on GDI\n"
                );
                crate::modules::append_bounded_panic_log(&Settings::dir().join("panic.log"), &line);
            }
            RebuildDecision::ExhaustedAlready => {}
        }
    }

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
            effective_shader_time_seconds(&settings),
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
        let present_res = gpu.render_and_present(eff, &params, |surface| {
            surface.set_origin(origin_x_dip, origin_y_dip);
            paint_morph_overlay(
                surface, body_w_dip, body_h_dip, expand_mix, &settings, &snaps, theme,
            );
        });
        let ok = present_res.is_ok();
        if let Err(err) = &present_res
            && matches!(
                err.class,
                PresentErrorClass::RecreateTarget | PresentErrorClass::DeviceLost
            )
        {
            *guard = None;
            HAS_GPU_COMPOSITOR.store(false, Ordering::Release);
            GPU_WAITABLE_HANDLE.store(0, Ordering::Release);
            let exhausted = GPU_REBUILD_BUDGET
                .get()
                .and_then(|m| m.lock().ok().map(|b| b.is_exhausted()))
                .unwrap_or(false);
            if !exhausted {
                GPU_REBUILD_PENDING.store(true, Ordering::Release);
            }
            unsafe { wake_from_heartbeat(hwnd) };
        }
        // Shrink window bounds AFTER presenting so the old wide buffer is never cropped first.
        if ok && rect_changed && !growing {
            unsafe {
                let _ = SetWindowPos(hwnd, HWND_TOPMOST, win_x, win_y, win_w, win_h, swp_flags);
            }
        }
        gpu_rendered = ok;
    }

    let mut presented_ok = gpu_rendered;
    if !gpu_rendered {
        unsafe { ensure_layered_exstyle_for_gdi(hwnd) };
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
            let gdi_ok = UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&pt_dst),
                Some(&sz),
                mem_dc,
                Some(&pt_src),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .is_ok();
            presented_ok = gdi_ok;
        }
        drop(cache);
    }
    if presented_ok && frame_stats_enabled() {
        FRAMES_PRESENTED_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    let body_w_px = body_w_px.round() as i32;
    let body_h_px = body_h_px.round() as i32;
    unsafe {
        sync_backdrop(hwnd, body_x, body_y, body_w_px, body_h_px);
    }
}

pub(crate) unsafe fn ensure_layered_exstyle_for_gdi(hwnd: HWND) {
    unsafe {
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (current & WS_EX_LAYERED.0) == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (current | WS_EX_LAYERED.0) as isize);
            FALLBACK_ADDED_LAYERED_STYLE.store(true, Ordering::Release);
        }
    }
}

pub(crate) unsafe fn restore_non_layered_exstyle_if_added(hwnd: HWND) {
    if FALLBACK_ADDED_LAYERED_STYLE.load(Ordering::Relaxed)
        && FALLBACK_ADDED_LAYERED_STYLE.swap(false, Ordering::AcqRel)
    {
        unsafe {
            let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (current & !WS_EX_LAYERED.0) as isize);
        }
    }
}

pub(crate) unsafe fn repaint_overlay(hwnd: HWND) {
    if unsafe { IsWindowVisible(hwnd).as_bool() } {
        if HAS_GPU_COMPOSITOR.load(Ordering::Acquire) {
            NEEDS_PRESENT.store(true, Ordering::Release);
        } else {
            unsafe { present_overlay(hwnd) };
        }
    }
}

pub(crate) unsafe fn sync_backdrop(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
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

pub(crate) unsafe fn position_overlay(hwnd: HWND) {
    unsafe { present_overlay(hwnd) };
}

pub(crate) unsafe fn set_window_shape(_hwnd: HWND, _expanded: bool) {}

pub(crate) unsafe fn update_click_through_style(hwnd: HWND) {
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

pub(crate) fn set_collapsed_hover_glow(hwnd: HWND, target: f32) {
    let needs_kick = {
        let mut rig = SPRING_RIG
            .get_or_init(|| Mutex::new(SpringRig::default()))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let moving = (rig.hover_glow.target - target).abs() > 0.01
            || (rig.hover_glow.value - target).abs() >= 0.02
            || rig.hover_glow.velocity.abs() >= 0.15;
        rig.hover_glow.set_target(target);
        moving
    };
    if needs_kick {
        unsafe { kick_animation(hwnd) };
    }
}

pub(crate) unsafe fn kick_animation(hwnd: HWND) {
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
            let glow_target = rig.hover_glow.target;
            rig.hover_glow.snap(glow_target);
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

pub(crate) unsafe fn trigger_tab_transition(hwnd: HWND, prev_tab: u32, next_tab: u32) {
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

pub(crate) unsafe fn trigger_subpage_slide(hwnd: HWND, dir: i32) {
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

pub(crate) unsafe fn cursor_inside_overlay_body(hwnd: HWND, margin_dip: i32) -> bool {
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

pub(crate) unsafe fn begin_expand_transition(hwnd: HWND, target_expanded: bool) {
    unsafe { wake_from_heartbeat(hwnd) };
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

pub(crate) unsafe fn step_expand_animation(hwnd: HWND) {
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
    if current_frame_drive_mode(&settings) != FrameDriveMode::Drive {
        set_high_res_timer(false);
    }
    unsafe { present_overlay(hwnd) };
}

pub(crate) unsafe fn foreground_is_fullscreen(overlay: HWND) -> bool {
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

pub(crate) unsafe fn foreground_is_maximized(overlay: HWND) -> bool {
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

pub(crate) unsafe fn update_fullscreen_state(hwnd: HWND) {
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
                set_hover_pos(None);
                update_active_provider_timer(hwnd, false);
                sync_spectrum_gate(hwnd, false);
                stop_heartbeat_timer(hwnd);
                stop_clock_rollover_timer(hwnd);
                set_high_res_timer(false);
                let _ = ShowWindow(hwnd, SW_HIDE);
                sync_backdrop(hwnd, 0, 0, 1, 1);
            }
            return;
        }

        wake_from_heartbeat(hwnd);
        position_overlay(hwnd);
        if FULLSCREEN_SUPPRESSED.swap(false, Ordering::SeqCst)
            && WAS_VISIBLE_BEFORE_FULLSCREEN.swap(false, Ordering::SeqCst)
        {
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        }
        sync_clock_rollover_timer(hwnd);
    }
}

pub(crate) unsafe fn update_session_lock_state(hwnd: HWND, locked: bool) {
    unsafe {
        if locked {
            if !SESSION_LOCKED.swap(true, Ordering::SeqCst) {
                WAS_VISIBLE_BEFORE_LOCK.store(IsWindowVisible(hwnd).as_bool(), Ordering::SeqCst);
            }
            if IsWindowVisible(hwnd).as_bool() {
                set_hover_pos(None);
                update_active_provider_timer(hwnd, false);
                sync_spectrum_gate(hwnd, false);
                stop_heartbeat_timer(hwnd);
                stop_clock_rollover_timer(hwnd);
                set_high_res_timer(false);
                let _ = ShowWindow(hwnd, SW_HIDE);
                sync_backdrop(hwnd, 0, 0, 1, 1);
            }
        } else if SESSION_LOCKED.swap(false, Ordering::SeqCst)
            && WAS_VISIBLE_BEFORE_LOCK.swap(false, Ordering::SeqCst)
        {
            wake_from_heartbeat(hwnd);
            position_overlay(hwnd);
            set_window_shape(hwnd, EXPANDED.load(Ordering::SeqCst));
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            update_fullscreen_state(hwnd);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        }
    }
}

pub(crate) unsafe extern "system" fn foreground_event_proc(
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

pub(crate) unsafe fn update_active_provider_timer(hwnd: HWND, enabled: bool) {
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

pub(crate) unsafe fn sync_spectrum_gate(hwnd: HWND, expanded: bool) {
    let settings = settings_snapshot().unwrap_or_default();
    let visible = unsafe { IsWindowVisible(hwnd).as_bool() }
        && !FULLSCREEN_SUPPRESSED.load(Ordering::SeqCst)
        && !SESSION_LOCKED.load(Ordering::SeqCst);
    let playing = MEDIA
        .get()
        .is_some_and(|m| m.snapshot().playback == PlaybackState::Playing);
    let slim_active = settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst);
    let surface_wants = if expanded {
        ACTIVE_TAB.load(Ordering::SeqCst) == TAB_MEDIA
    } else {
        !slim_active && effective_pill_mode(&settings).shows_media()
    };
    let active = visible
        && playing
        && surface_wants
        && !LOOKUP_UI_OPEN.load(Ordering::SeqCst)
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
    if active {
        unsafe { wake_from_heartbeat(hwnd) };
    }
    if current_frame_drive_mode(&settings) == FrameDriveMode::Drive {
        set_high_res_timer(true);
    } else if !ANIM_ACTIVE.load(Ordering::SeqCst) {
        set_high_res_timer(false);
    }
}

pub(crate) fn window_monitor_id(hwnd: HWND) -> isize {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize }
}

pub(crate) fn refresh_active_provider(hwnd: HWND) {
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

pub(crate) unsafe fn dropped_paths(drop: HDROP) -> Vec<PathBuf> {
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

pub(crate) fn copy_unicode_text_to_clipboard(hwnd: HWND, text: &str) -> bool {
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

pub(crate) fn paste_into_shelf(hwnd: HWND) {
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

pub(crate) fn open_shelf_item(hwnd: HWND, index: usize) {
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

pub(crate) fn countdown_tick_interval_ms(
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

pub(crate) unsafe fn update_countdown_timer(hwnd: HWND) {
    unsafe {
        let now = Instant::now();
        let countdown_seconds =
            with_countdown(|timer| timer.is_running().then(|| timer.remaining_seconds(now)));
        let stopwatch_running = with_stopwatch(|stopwatch| stopwatch.is_running());
        let pomodoro_seconds =
            with_pomodoro(|timer| timer.is_running().then(|| timer.remaining_seconds(now)));
        let water_seconds =
            with_water_reminder(|water| water.is_running().then(|| water.remaining_seconds(now)));
        let task_seconds = if TASKS_LOAD_ERROR.load(Ordering::SeqCst) {
            None
        } else {
            TASKS_QUEUE
                .get()
                .and_then(|q| q.lock().ok())
                .and_then(|q| q.next_check_seconds(crate::tasks::now_unix_epoch_seconds()))
        };
        let combined_bg = [water_seconds, task_seconds].into_iter().flatten().min();
        let visible = IsWindowVisible(hwnd).as_bool();
        let timer_display_visible = visible
            && (!EXPANDED.load(Ordering::SeqCst) || ACTIVE_TAB.load(Ordering::SeqCst) == TAB_TIMER);
        let water_display_visible = visible
            && EXPANDED.load(Ordering::SeqCst)
            && ACTIVE_TAB.load(Ordering::SeqCst) == TAB_TIMER
            && TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_WATER;
        match countdown_tick_interval_ms(
            countdown_seconds,
            stopwatch_running,
            pomodoro_seconds,
            combined_bg,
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

pub(crate) fn poll_due_tasks_and_notify(hwnd: HWND) {
    if TASKS_LOAD_ERROR.load(Ordering::SeqCst) {
        return;
    }
    let due = TASKS_QUEUE
        .get()
        .map(|q| {
            q.lock()
                .unwrap_or_else(|p| p.into_inner())
                .poll_due(crate::tasks::now_unix_epoch_seconds())
        })
        .unwrap_or_default();
    if let Some(first) = due.first()
        && should_display_alert_with_focus(hwnd, &first.title, false)
    {
        if settings_snapshot().is_some_and(|s| s.timer_alerts_enabled) {
            let _ = unsafe { MessageBeep(MB_ICONASTERISK) };
        }
        let body = if due.len() > 1 {
            format!("{} (+{} more due)", first.title, due.len() - 1)
        } else {
            first.title.clone()
        };
        show_pill_notification_banner(hwnd, 0, "Task", "Reminder Due", &body, NOTIF_ALERT_MS);
    }
}

pub(crate) fn trigger_primary_tab_action(hwnd: HWND) {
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

pub(crate) fn read_windows_accent_rgb() -> Option<u32> {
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

pub(crate) fn check_audio_alert(hwnd: HWND) {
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

pub(crate) fn check_bt_alert(hwnd: HWND) {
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

pub(crate) fn show_pill_notification_banner(
    hwnd: HWND,
    id: u32,
    app: &str,
    title: &str,
    body: &str,
    duration_ms: u32,
) {
    let banner = AppNotification {
        id,
        app: app.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
    };
    *NOTIF_ALERT_DATA
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner()) = Some(banner);
    NOTIF_ALERT_ACTIVE.store(true, Ordering::SeqCst);
    unsafe {
        let _ = SetTimer(hwnd, NOTIF_ALERT_TIMER_ID, duration_ms.max(1000), None);
        if !EXPANDED.load(Ordering::SeqCst) {
            begin_expand_transition(hwnd, false);
        } else {
            repaint_overlay(hwnd);
        }
    }
}

pub(crate) fn check_notification_alert(hwnd: HWND) {
    let Some(notifs) = NOTIFICATIONS.get() else {
        return;
    };
    let snap = notifs.snapshot();
    if !snap.enabled || snap.access != NotificationAccess::Allowed {
        if !snap.enabled {
            NOTIF_BASELINE_SEEDED.store(false, Ordering::SeqCst);
            SEEN_NOTIF_KEYS
                .get_or_init(|| Mutex::new(Vec::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
        }
        return;
    }

    let seen_slot = SEEN_NOTIF_KEYS.get_or_init(|| Mutex::new(Vec::new()));
    let mut seen = seen_slot.lock().unwrap_or_else(|p| p.into_inner());
    if !NOTIF_BASELINE_SEEDED.swap(true, Ordering::SeqCst) {
        *seen = snap.items;
        seen.truncate(32);
        return;
    }
    let newest_unseen = snap.items.iter().find(|n| !seen.contains(n)).cloned();
    if let Some(item) = newest_unseen {
        for entry in snap.items {
            if !seen.contains(&entry) {
                seen.insert(0, entry);
            }
        }
        seen.truncate(32);
        drop(seen);

        let focus_label = item.banner_title();
        if should_display_alert_with_focus(hwnd, &focus_label, false) {
            show_pill_notification_banner(
                hwnd,
                item.id,
                &item.app,
                &item.title,
                &item.body,
                NOTIF_ALERT_MS,
            );
        }
    }
}

pub(crate) unsafe fn sync_provider_driven_ui(hwnd: HWND) {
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

pub(crate) fn client_to_body_dip(lparam: LPARAM) -> (i32, i32) {
    let (dx, dy) = LAST_BODY_ORIGIN_OFFSET
        .get()
        .and_then(|m| m.lock().ok().map(|g| *g))
        .unwrap_or((0, 0));
    let x = unscale(((lparam.0 as u16) as i16) as i32) - SHADOW_PAD - dx;
    let y = unscale(((lparam.0 >> 16) as i16) as i32) - SHADOW_PAD - dy;
    (x, y)
}

pub(crate) unsafe extern "system" fn wnd_proc(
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

pub(crate) unsafe fn wnd_proc_inner(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let taskbar_created = TASKBAR_CREATED_MESSAGE.load(Ordering::SeqCst);
        if taskbar_created != 0 && message == taskbar_created {
            add_tray_icon(hwnd);
            invalidate_monitor_cache();
            wake_from_heartbeat(hwnd);
            update_fullscreen_state(hwnd);
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
            repaint_overlay(hwnd);
            return LRESULT(0);
        }
        match message {
            WM_ERASEBKGND => LRESULT(1),
            message if message == WM_PROVIDER_UPDATED => {
                wake_from_heartbeat(hwnd);
                check_audio_alert(hwnd);
                check_bt_alert(hwnd);
                check_notification_alert(hwnd);
                sync_provider_driven_ui(hwnd);
                sync_windows_lyrics_if_needed(false);
                refresh_cached_snapshots();
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            message if message == crate::notes::WM_TASKS_CHANGED => {
                reload_tasks_and_notes_from_disk();
                update_countdown_timer(hwnd);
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
                stop_heartbeat_timer(hwnd);
                stop_clock_rollover_timer(hwnd);
                let _ = KillTimer(hwnd, COUNTDOWN_TIMER_ID);
                let _ = KillTimer(hwnd, ANIMATION_TIMER_ID);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, NOTIF_ALERT_TIMER_ID);
                let _ = KillTimer(hwnd, SPECTRUM_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_CLOSE_TIMER_ID);
                let _ = KillTimer(hwnd, TRIM_RAM_TIMER_ID);
                let _ = KillTimer(hwnd, FOCUS_RECAP_TIMER_ID);
                let _ = KillTimer(hwnd, HOVER_WATCH_TIMER_ID);
                let _ = KillTimer(hwnd, FRAME_STATS_TIMER_ID);
                flush_frame_stats();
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
                wake_from_heartbeat(hwnd);
                AUDIO_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, AUDIO_ALERT_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == BT_ALERT_TIMER_ID => {
                wake_from_heartbeat(hwnd);
                BT_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, BT_ALERT_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == NOTIF_ALERT_TIMER_ID => {
                wake_from_heartbeat(hwnd);
                NOTIF_ALERT_ACTIVE.store(false, Ordering::SeqCst);
                *NOTIF_ALERT_DATA
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                let _ = KillTimer(hwnd, NOTIF_ALERT_TIMER_ID);
                if !EXPANDED.load(Ordering::SeqCst) {
                    begin_expand_transition(hwnd, false);
                } else {
                    repaint_overlay(hwnd);
                }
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
                wake_from_heartbeat(hwnd);
                FOCUS_RECAP_ACTIVE.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, FOCUS_RECAP_TIMER_ID);
                repaint_overlay(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HEARTBEAT_TIMER_ID => {
                let settings = settings_snapshot().unwrap_or_default();
                if !IsWindowVisible(hwnd).as_bool() || !HEARTBEAT_ACTIVE.load(Ordering::Acquire) {
                    stop_heartbeat_timer(hwnd);
                    return LRESULT(0);
                }
                match current_frame_drive_mode(&settings) {
                    FrameDriveMode::Heartbeat => {
                        if frame_stats_enabled() {
                            HEARTBEAT_TICKS_COUNT.fetch_add(1, Ordering::Relaxed);
                        }
                        let now_ms = elapsed_ms_since_start();
                        let last_ms = LAST_MEDIA_POLL_MS.load(Ordering::Acquire);
                        if should_poll_media_on_heartbeat(
                            last_ms,
                            now_ms,
                            EXPANDED.load(Ordering::SeqCst),
                            effective_pill_mode(&settings).shows_media(),
                        ) {
                            LAST_MEDIA_POLL_MS.store(now_ms, Ordering::Release);
                            if let Some(media) = MEDIA.get() {
                                media.refresh();
                            }
                        }
                        present_overlay(hwnd);
                    }
                    FrameDriveMode::Drive => {
                        wake_from_heartbeat(hwnd);
                    }
                    FrameDriveMode::Stopped => {
                        stop_heartbeat_timer(hwnd);
                        set_high_res_timer(false);
                        repaint_overlay(hwnd);
                    }
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == FRAME_STATS_TIMER_ID => {
                flush_frame_stats();
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == CLOCK_ROLLOVER_TIMER_ID => {
                stop_clock_rollover_timer(hwnd);
                poll_due_tasks_and_notify(hwnd);
                let settings = settings_snapshot().unwrap_or_default();
                if should_arm_clock_rollover_now(hwnd, &settings) {
                    present_overlay(hwnd);
                    arm_clock_rollover_timer(hwnd);
                }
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
                wake_from_heartbeat(hwnd);
                let now = Instant::now();
                let countdown_finished = with_countdown(|timer| timer.tick(now));
                let focus_phase_changed = with_pomodoro(|pomodoro| pomodoro.tick(now));
                let water_due_now = with_water_reminder(|water| water.poll_due_once(now));
                poll_due_tasks_and_notify(hwnd);
                let alerts_sound = settings_snapshot().is_some_and(|s| s.timer_alerts_enabled);
                if (countdown_finished || focus_phase_changed) && alerts_sound {
                    if let Err(error) = MessageBeep(MB_ICONASTERISK) {
                        eprintln!("Could not play the timer completion sound: {error}");
                    }
                    if countdown_finished {
                        show_pill_notification_banner(
                            hwnd,
                            0,
                            "Timer",
                            "Countdown Complete",
                            "Your SuperiorIsland timer finished.",
                            NOTIF_ALERT_MS,
                        );
                    } else if focus_phase_changed {
                        let phase_title = match with_pomodoro(|p| p.phase()) {
                            crate::timer::FocusPhase::Focus => "Focus Session",
                            crate::timer::FocusPhase::Break => "Break Time",
                        };
                        show_pill_notification_banner(
                            hwnd,
                            0,
                            "Pomodoro",
                            phase_title,
                            "Cycle phase updated.",
                            NOTIF_ALERT_MS,
                        );
                    }
                }
                if water_due_now && should_display_alert_with_focus(hwnd, "Water Reminder", false) {
                    if alerts_sound {
                        let _ = MessageBeep(MB_ICONASTERISK);
                    }
                    show_pill_notification_banner(
                        hwnd,
                        0,
                        "Hydration",
                        "Water Reminder",
                        "Time to drink water (tap Timer > Water)",
                        NOTIF_ALERT_MS,
                    );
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
                        set_hover_pos(None);
                        update_active_provider_timer(hwnd, false);
                        sync_spectrum_gate(hwnd, false);
                        stop_heartbeat_timer(hwnd);
                        stop_clock_rollover_timer(hwnd);
                        set_high_res_timer(false);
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
                        wake_from_heartbeat(hwnd);
                        let next = !settings_snapshot().is_some_and(|s| s.hover_open);
                        let _ = update_saved_settings(|s| s.hover_open = next);
                        repaint_overlay(hwnd);
                    }
                    TRAY_CLICK_THROUGH_COMMAND => {
                        wake_from_heartbeat(hwnd);
                        let next = !settings_snapshot().is_some_and(|s| s.click_through_collapsed);
                        if update_saved_settings(|s| s.click_through_collapsed = next) {
                            update_click_through_style(hwnd);
                        }
                        repaint_overlay(hwnd);
                    }
                    TRAY_NOTES_COMMAND => {
                        crate::notes::open(hwnd);
                    }
                    TRAY_WATER_COMMAND => {
                        wake_from_heartbeat(hwnd);
                        let next = !settings_snapshot().is_some_and(|s| s.water_reminder_enabled);
                        if update_saved_settings(|s| s.water_reminder_enabled = next) {
                            with_water_reminder(|w| w.ensure_enabled(next, Instant::now()));
                            update_countdown_timer(hwnd);
                            repaint_overlay(hwnd);
                        }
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
                        wake_from_heartbeat(hwnd);
                        let pct = SCALE_PRESETS[c - MENU_SCALE_BASE];
                        if update_saved_settings(|s| s.scale_percent = pct) {
                            present_overlay(hwnd);
                        }
                    }
                    c if (MENU_THEME_BASE..MENU_THEME_BASE + theme::Theme::PRESET_NAMES.len())
                        .contains(&c) =>
                    {
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                        wake_from_heartbeat(hwnd);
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
                wake_from_heartbeat(hwnd);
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
                sync_clock_rollover_timer(hwnd);
                LRESULT(0)
            }
            WM_FOREGROUND_CHANGED | WM_DISPLAYCHANGE => {
                invalidate_monitor_cache();
                wake_from_heartbeat(hwnd);
                update_fullscreen_state(hwnd);
                LRESULT(0)
            }
            WM_DEVICECHANGE => {
                wake_from_heartbeat(hwnd);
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
                    SYSTEM_SUSPENDED.store(true, Ordering::SeqCst);
                    update_active_provider_timer(hwnd, false);
                    sync_spectrum_gate(hwnd, false);
                    stop_heartbeat_timer(hwnd);
                    stop_clock_rollover_timer(hwnd);
                    set_high_res_timer(false);
                } else if event == PBT_APMRESUMEAUTOMATIC || event == PBT_APMRESUMESUSPEND {
                    SYSTEM_SUSPENDED.store(false, Ordering::SeqCst);
                    FULLSCREEN_SUPPRESSED.store(false, Ordering::SeqCst);
                    wake_from_heartbeat(hwnd);
                    position_overlay(hwnd);
                    update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
                    update_countdown_timer(hwnd);
                    sync_clock_rollover_timer(hwnd);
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
                wake_from_heartbeat(hwnd);
                present_overlay(hwnd);
                update_fullscreen_state(hwnd);
                LRESULT(0)
            }
            WM_CHAR if LOOKUP_UI_OPEN.load(Ordering::SeqCst) || windows_text_input_focused() => {
                let code = wparam.0 as u32;
                if let Some(ch) = char::from_u32(code) {
                    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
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
                    } else if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_CLIPBOARD
                        && CLIP_SEARCH_FOCUSED.load(Ordering::SeqCst)
                    {
                        match code {
                            0x08 => {
                                CLIP_SEARCH_QUERY
                                    .get_or_init(|| Mutex::new(String::new()))
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .pop();
                            }
                            0x1B => {
                                CLIP_SEARCH_FOCUSED.store(false, Ordering::SeqCst);
                            }
                            _ if !ch.is_control() => {
                                let mut q = CLIP_SEARCH_QUERY
                                    .get_or_init(|| Mutex::new(String::new()))
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner());
                                if q.chars().count() < 40 {
                                    q.push(ch);
                                }
                            }
                            _ => {}
                        }
                    } else if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_PLAN
                        && PLAN_PAGE.load(Ordering::SeqCst) == PLAN_PAGE_TASKS
                        && TASK_INPUT_FOCUSED.load(Ordering::SeqCst)
                    {
                        match code {
                            0x08 => {
                                TASK_INPUT
                                    .get_or_init(|| Mutex::new(String::new()))
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner())
                                    .pop();
                            }
                            0x0D => {
                                commit_windows_task_input();
                                update_countdown_timer(hwnd);
                            }
                            0x1B => {
                                TASK_INPUT_FOCUSED.store(false, Ordering::SeqCst);
                            }
                            _ if !ch.is_control() => {
                                let mut inp = TASK_INPUT
                                    .get_or_init(|| Mutex::new(String::new()))
                                    .lock()
                                    .unwrap_or_else(|p| p.into_inner());
                                if inp.chars().count() < 100 {
                                    inp.push(ch);
                                }
                            }
                            _ => {}
                        }
                    } else if ACTIVE_TAB.load(Ordering::SeqCst) == TAB_PLAN
                        && PLAN_PAGE.load(Ordering::SeqCst) == PLAN_PAGE_NOTES
                        && NOTE_EDITOR_FOCUSED.load(Ordering::SeqCst)
                    {
                        let sel_idx = SELECTED_NOTE_IDX.load(Ordering::SeqCst);
                        let mut store = NOTES_STORE
                            .get_or_init(|| {
                                Mutex::new(superior_core::notes_store::NotesStore::default())
                            })
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        if let Some(note) = store.notes.get(sel_idx) {
                            let mut next_body = note.body.clone();
                            let modified = match code {
                                0x08 => next_body.pop().is_some(),
                                0x0D => {
                                    next_body.push('\n');
                                    true
                                }
                                0x1B => {
                                    NOTE_EDITOR_FOCUSED.store(false, Ordering::SeqCst);
                                    false
                                }
                                _ if !ch.is_control() => {
                                    next_body.push(ch);
                                    true
                                }
                                _ => false,
                            };
                            if modified && store.update_note(sel_idx, &next_body).is_ok() {
                                drop(store);
                                persist_windows_notes();
                            }
                        }
                    }
                    repaint_overlay(hwnd);
                }
                LRESULT(0)
            }
            WM_KEYDOWN if LOOKUP_UI_OPEN.load(Ordering::SeqCst) || windows_text_input_focused() => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                match vk {
                    VK_ESCAPE => {
                        if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
                            close_quick_lookup(hwnd);
                        } else {
                            clear_windows_text_focus();
                        }
                        repaint_overlay(hwnd);
                    }
                    VK_RETURN if LOOKUP_UI_OPEN.load(Ordering::SeqCst) => {
                        submit_quick_lookup(hwnd);
                        repaint_overlay(hwnd);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                wake_from_heartbeat(hwnd);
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
                    } else if tab == TAB_MEDIA && MEDIA_LYRICS_VIEW.load(Ordering::SeqCst) {
                        let total = LYRICS.get().map(|l| l.snapshot().lines.len()).unwrap_or(0);
                        let max_off = total.saturating_sub(4);
                        let cur = LYRICS_PLAIN_SCROLL.load(Ordering::SeqCst) as i32;
                        let next = (cur + step_notches).clamp(0, max_off as i32) as usize;
                        LYRICS_PLAIN_SCROLL.store(next, Ordering::SeqCst);
                        repaint_overlay(hwnd);
                    } else if tab == TAB_PLAN && PLAN_PAGE.load(Ordering::SeqCst) == PLAN_PAGE_TASKS
                    {
                        let total = TASKS_ROWS
                            .get()
                            .and_then(|m| m.lock().ok())
                            .map(|r| r.len())
                            .unwrap_or(0);
                        let max_off = total.saturating_sub(4);
                        let cur = TASKS_SCROLL.load(Ordering::SeqCst) as i32;
                        let next = (cur + step_notches).clamp(0, max_off as i32) as usize;
                        TASKS_SCROLL.store(next, Ordering::SeqCst);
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

                        if !EXPANDED.load(Ordering::SeqCst) {
                            if !settings_snapshot().is_some_and(|s| s.click_through_collapsed) {
                                wake_from_heartbeat(hwnd);
                                set_collapsed_hover_glow(hwnd, 100.0);
                            }
                            if settings_snapshot()
                                .is_some_and(|s| s.hover_open && !s.click_through_collapsed)
                                && !HOVER_OPEN_ARMED.swap(true, Ordering::SeqCst)
                            {
                                let _ = SetTimer(hwnd, HOVER_OPEN_TIMER_ID, 20, None);
                            }
                        }
                    } else {
                        HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                        let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                        if !EXPANDED.load(Ordering::SeqCst) {
                            set_collapsed_hover_glow(hwnd, 0.0);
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
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                HOVER_OPEN_ARMED.store(false, Ordering::SeqCst);
                let _ = KillTimer(hwnd, HOVER_OPEN_TIMER_ID);
                let changed = set_hover_pos(None);
                if EXPANDED.load(Ordering::SeqCst) {
                    {
                        let mut rig = SPRING_RIG
                            .get_or_init(|| Mutex::new(SpringRig::default()))
                            .lock()
                            .unwrap_or_else(|p| p.into_inner());
                        rig.hover_glow.set_target(0.0);
                    }
                    if changed {
                        repaint_overlay(hwnd);
                    }
                } else {
                    wake_from_heartbeat(hwnd);
                    set_collapsed_hover_glow(hwnd, 0.0);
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
                wake_from_heartbeat(hwnd);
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

pub(crate) fn seek_media_at_x(x: i32) {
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

pub(crate) fn cycle_weather_city(current: &str) -> String {
    let trimmed = current.trim();
    if let Some(pos) = WEATHER_PRESET_CITIES
        .iter()
        .position(|c| c.eq_ignore_ascii_case(trimmed))
    {
        return WEATHER_PRESET_CITIES[(pos + 1) % WEATHER_PRESET_CITIES.len()].to_owned();
    }
    WEATHER_PRESET_CITIES[0].to_owned()
}

pub(crate) unsafe fn handle_click(hwnd: HWND, x: i32, y: i32) {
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
        if NOTIF_ALERT_ACTIVE.swap(false, Ordering::SeqCst) {
            *NOTIF_ALERT_DATA
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = None;
            unsafe {
                let _ = KillTimer(hwnd, NOTIF_ALERT_TIMER_ID);
                begin_expand_transition(hwnd, false);
            }
            return;
        }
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
        clear_windows_text_focus();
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

pub(crate) fn handle_media_click(_hwnd: HWND, x: i32, y: i32) {
    if MEDIA_LYRICS_VIEW.load(Ordering::SeqCst) {
        if MEDIA_LYR_BACK_BUTTON.contains(x, y) {
            MEDIA_LYRICS_VIEW.store(false, Ordering::SeqCst);
            return;
        }
        if MEDIA_LYR_ENABLE_BUTTON.contains(x, y) {
            let next = !settings_snapshot().is_some_and(|s| s.lyrics_enabled);
            if update_saved_settings(|s| s.lyrics_enabled = next) {
                sync_windows_lyrics_if_needed(true);
            }
            return;
        }
        if MEDIA_LYR_OFFSET_DOWN_BUTTON.contains(x, y) {
            let _ = update_saved_settings(|s| {
                s.lyrics_offset_ms = (s.lyrics_offset_ms - 250).clamp(-3000, 3000);
            });
            return;
        }
        if MEDIA_LYR_OFFSET_UP_BUTTON.contains(x, y) {
            let _ = update_saved_settings(|s| {
                s.lyrics_offset_ms = (s.lyrics_offset_ms + 250).clamp(-3000, 3000);
            });
            return;
        }
        if MEDIA_LYR_REFRESH_BUTTON.contains(x, y) {
            sync_windows_lyrics_if_needed(true);
            return;
        }
        if MEDIA_LYR_SCROLL_UP_BUTTON.contains(x, y) {
            let cur = LYRICS_PLAIN_SCROLL.load(Ordering::SeqCst);
            LYRICS_PLAIN_SCROLL.store(cur.saturating_sub(1), Ordering::SeqCst);
            return;
        }
        if MEDIA_LYR_SCROLL_DOWN_BUTTON.contains(x, y) {
            let max_s = LYRICS
                .get()
                .map(|l| l.snapshot().lines.len())
                .unwrap_or(0)
                .saturating_sub(4);
            let cur = LYRICS_PLAIN_SCROLL.load(Ordering::SeqCst);
            LYRICS_PLAIN_SCROLL.store((cur + 1).min(max_s), Ordering::SeqCst);
            return;
        }
        if (258..=288).contains(&y)
            && let Some(media) = MEDIA.get()
        {
            let action = if (20..=164).contains(&x) {
                Some(TransportAction::Previous)
            } else if (176..=320).contains(&x) {
                Some(TransportAction::TogglePlayback)
            } else if (332..=476).contains(&x) {
                Some(TransportAction::Next)
            } else {
                None
            };
            if let Some(a) = action {
                media.transport(a);
            }
        }
        return;
    }

    if MEDIA_LYRICS_BUTTON.contains(x, y) {
        MEDIA_LYRICS_VIEW.store(true, Ordering::SeqCst);
        sync_windows_lyrics_if_needed(false);
        return;
    }

    if (92..=118).contains(&y) {
        if let Some(media) = MEDIA.get() {
            if MEDIA_AUTO_BUTTON.contains(x, y) {
                media.select_source(None);
            } else if (158..=244).contains(&x) {
                if let Some(src) = media.snapshot().sources.first() {
                    media.select_source(Some(src.aumid.clone()));
                }
            } else if (250..=336).contains(&x)
                && let Some(src) = media.snapshot().sources.get(1)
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

pub(crate) fn handle_volume_click(hwnd: HWND, x: i32, y: i32) {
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

pub(crate) fn handle_clipboard_click(x: i32, y: i32) {
    if CLIP_CAPTURE_BUTTON.contains(x, y) {
        CLIP_SEARCH_FOCUSED.store(false, Ordering::SeqCst);
        if let Some(clipboard) = CLIPBOARD.get() {
            let enabled = clipboard.snapshot().enabled;
            let _ = save_clipboard_setting(!enabled);
        }
        return;
    }
    if CLIP_IMAGES_BUTTON.contains(x, y) {
        CLIP_SEARCH_FOCUSED.store(false, Ordering::SeqCst);
        if let Some(clipboard) = CLIPBOARD.get() {
            let enabled = clipboard.snapshot().images_enabled;
            let _ = save_clipboard_images_setting(!enabled);
        }
        return;
    }
    let query_non_empty = !CLIP_SEARCH_QUERY
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .is_empty();
    if query_non_empty && CLIP_SEARCH_CLEAR_BUTTON.contains(x, y) {
        CLIP_SEARCH_QUERY
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        CLIP_SEARCH_FOCUSED.store(true, Ordering::SeqCst);
        return;
    }
    if CLIP_SEARCH_BOX.contains(x, y) {
        CLIP_SEARCH_FOCUSED.store(true, Ordering::SeqCst);
        PINNED_EXPANDED.store(true, Ordering::SeqCst);
        return;
    }
    CLIP_SEARCH_FOCUSED.store(false, Ordering::SeqCst);
    if CLIP_CLEAR_BUTTON.contains(x, y) {
        if let Some(clipboard) = CLIPBOARD.get() {
            clipboard.clear();
        }
        return;
    }
    if CLIP_FILTER_ALL_BUTTON.contains(x, y) {
        CLIP_FILTER.store(0, Ordering::SeqCst);
        return;
    }
    if CLIP_FILTER_TEXT_BUTTON.contains(x, y) {
        CLIP_FILTER.store(1, Ordering::SeqCst);
        return;
    }
    if CLIP_FILTER_IMAGES_BUTTON.contains(x, y) {
        CLIP_FILTER.store(2, Ordering::SeqCst);
        return;
    }
    if CLIP_FILTER_PINNED_BUTTON.contains(x, y) {
        CLIP_FILTER.store(3, Ordering::SeqCst);
        return;
    }
    let Some(clipboard) = CLIPBOARD.get() else {
        return;
    };
    let snap = clipboard.snapshot();
    let query = CLIP_SEARCH_QUERY
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let filter_kind = clipboard_filter_kind();
    let filtered_pinned = crate::clipboard::filter_clips(&snap.pinned, &query);
    let filtered_items = crate::clipboard::filter_clips(&snap.items, &query);
    let show_pin = matches!(
        filter_kind,
        crate::clipboard::ClipboardFilterKind::All | crate::clipboard::ClipboardFilterKind::Pinned
    ) && !filtered_pinned.is_empty();
    let show_text = matches!(
        filter_kind,
        crate::clipboard::ClipboardFilterKind::All | crate::clipboard::ClipboardFilterKind::Text
    );
    let show_img = matches!(
        filter_kind,
        crate::clipboard::ClipboardFilterKind::All | crate::clipboard::ClipboardFilterKind::Images
    );
    if show_pin && (146..=168).contains(&y) {
        let orig_pin = filtered_pinned[0].0;
        if x >= 440 {
            clipboard.unpin_item(orig_pin);
        } else {
            clipboard.copy_pinned(orig_pin);
        }
        return;
    }
    let list_top = if show_pin { 174 } else { 146 };
    if (list_top..=268).contains(&y) {
        if show_img && !snap.images.is_empty() && (y >= 220 || !show_text) {
            if x >= 440 {
                clipboard.delete_image(0);
            } else {
                clipboard.copy_image(0);
            }
            return;
        }
        if show_text {
            let vis_row = ((y - list_top) / 24) as usize;
            if let Some((orig_idx, _)) = filtered_items.get(vis_row) {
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
}

pub(crate) fn handle_timer_click(hwnd: HWND, x: i32, y: i32) {
    if (92..=120).contains(&y) {
        let mode = match x {
            20..=128 => Some(TIMER_MODE_COUNTDOWN),
            136..=244 => Some(TIMER_MODE_STOPWATCH),
            252..=360 => Some(TIMER_MODE_POMODORO),
            368..=476 => Some(TIMER_MODE_WATER),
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
    } else if mode == TIMER_MODE_WATER {
        let now = Instant::now();
        if WATER_TOGGLE_BUTTON.contains(x, y) {
            let next = !settings_snapshot().is_some_and(|s| s.water_reminder_enabled);
            if update_saved_settings(|s| s.water_reminder_enabled = next) {
                with_water_reminder(|w| w.ensure_enabled(next, now));
            }
        } else if WATER_INTERVAL_BUTTON.contains(x, y) {
            let next_min = crate::settings::next_water_interval_minutes(
                settings_snapshot()
                    .map(|s| s.water_interval_minutes)
                    .unwrap_or(60),
            );
            if update_saved_settings(|s| s.water_interval_minutes = next_min) {
                with_water_reminder(|w| w.set_interval_minutes(next_min, now));
            }
        } else if WATER_RESET_BUTTON.contains(x, y) {
            let enabled = settings_snapshot().is_some_and(|s| s.water_reminder_enabled);
            with_water_reminder(|w| {
                w.reset();
                if enabled {
                    w.ensure_enabled(true, now);
                }
            });
        } else if WATER_PRIMARY_BUTTON.contains(x, y) {
            let keep = settings_snapshot().is_some_and(|s| s.water_reminder_enabled);
            with_water_reminder(|w| {
                if w.is_due() {
                    w.dismiss(now, keep);
                } else {
                    w.toggle(now);
                }
            });
        } else if WATER_SNOOZE_BUTTON.contains(x, y) {
            let _ = update_saved_settings(|s| s.water_reminder_enabled = true);
            with_water_reminder(|w| w.snooze(10, now));
        }
        unsafe { update_countdown_timer(hwnd) };
    }
}

pub(crate) fn handle_plan_click(hwnd: HWND, x: i32, y: i32) {
    if PLAN_CALENDAR_BUTTON.contains(x, y) {
        PLAN_PAGE.store(PLAN_PAGE_CALENDAR, Ordering::SeqCst);
        clear_windows_text_focus();
        return;
    }
    if PLAN_TASKS_BUTTON.contains(x, y) {
        PLAN_PAGE.store(PLAN_PAGE_TASKS, Ordering::SeqCst);
        NOTE_EDITOR_FOCUSED.store(false, Ordering::SeqCst);
        return;
    }
    if PLAN_NOTES_BUTTON.contains(x, y) {
        PLAN_PAGE.store(PLAN_PAGE_NOTES, Ordering::SeqCst);
        TASK_INPUT_FOCUSED.store(false, Ordering::SeqCst);
        return;
    }
    let page = PLAN_PAGE.load(Ordering::SeqCst);
    if page == PLAN_PAGE_CALENDAR {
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
        } else if PLAN_SUMMARY_TASKS_BUTTON.contains(x, y) {
            PLAN_PAGE.store(PLAN_PAGE_TASKS, Ordering::SeqCst);
        }
        return;
    }

    if (page == PLAN_PAGE_TASKS || page == PLAN_PAGE_NOTES)
        && PLAN_POPOUT_EDITOR_BUTTON.contains(x, y)
    {
        crate::notes::open(hwnd);
        return;
    }

    if page == PLAN_PAGE_TASKS {
        if TASK_INPUT_BOX.contains(x, y) {
            TASK_INPUT_FOCUSED.store(true, Ordering::SeqCst);
            PINNED_EXPANDED.store(true, Ordering::SeqCst);
            return;
        }
        TASK_INPUT_FOCUSED.store(false, Ordering::SeqCst);
        if TASK_DUE_PRESET_BUTTON.contains(x, y) {
            let next = (TASK_DUE_PRESET.load(Ordering::SeqCst) + 1) % 4;
            TASK_DUE_PRESET.store(next, Ordering::SeqCst);
            return;
        }
        if TASK_ADD_SAVE_BUTTON.contains(x, y) {
            commit_windows_task_input();
            unsafe { update_countdown_timer(hwnd) };
            return;
        }
        if TASK_CLEAR_DONE_BUTTON.contains(x, y) {
            if !TASKS_LOAD_ERROR.load(Ordering::SeqCst) {
                let mut next = TASKS_TEXT
                    .get_or_init(|| Mutex::new(String::new()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                let done_lines: Vec<usize> = TASKS_ROWS
                    .get_or_init(|| Mutex::new(Vec::new()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .iter()
                    .filter(|r| r.completed)
                    .map(|r| r.line_index)
                    .rev()
                    .collect();
                for idx in done_lines {
                    if let Some(updated) = crate::tasks::delete_task_line(&next, idx) {
                        next = updated;
                    }
                }
                *TASK_EDITING_LINE
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner()) = None;
                apply_windows_tasks_text(next);
                unsafe { update_countdown_timer(hwnd) };
            }
            return;
        }
        if (150..=260).contains(&y) && (20..=476).contains(&x) {
            let rows = TASKS_ROWS
                .get_or_init(|| Mutex::new(Vec::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let ordered = crate::tasks::sorted_open_then_done_rows(&rows);
            let scroll = TASKS_SCROLL.load(Ordering::SeqCst);
            let vis = ((y - 150) / 28) as usize;
            if let Some(row) = ordered.get(scroll + vis) {
                let line_idx = row.line_index;
                let text = TASKS_TEXT
                    .get_or_init(|| Mutex::new(String::new()))
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone();
                if x < 48 {
                    if let Some(updated) = crate::tasks::toggle_checklist_line(&text, line_idx) {
                        apply_windows_tasks_text(updated);
                        unsafe { update_countdown_timer(hwnd) };
                    }
                } else if (342..=386).contains(&x) {
                    let now_u64 = crate::tasks::now_unix_epoch_seconds().max(0) as u64;
                    if let Ok(updated) =
                        crate::tasks::postpone_task_line(&text, line_idx, now_u64, 15 * 60)
                    {
                        apply_windows_tasks_text(updated);
                        unsafe { update_countdown_timer(hwnd) };
                    }
                } else if (390..=432).contains(&x) || x < 340 {
                    *TASK_INPUT
                        .get_or_init(|| Mutex::new(String::new()))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = row.title.clone();
                    *TASK_EDITING_LINE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some(line_idx);
                    TASK_INPUT_FOCUSED.store(true, Ordering::SeqCst);
                    PINNED_EXPANDED.store(true, Ordering::SeqCst);
                } else if x >= 436
                    && let Some(updated) = crate::tasks::delete_task_line(&text, line_idx)
                {
                    *TASK_EDITING_LINE
                        .get_or_init(|| Mutex::new(None))
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = None;
                    apply_windows_tasks_text(updated);
                    unsafe { update_countdown_timer(hwnd) };
                }
            }
        }
        return;
    }

    if page == PLAN_PAGE_NOTES {
        if NOTE_NEW_BUTTON.contains(x, y) {
            let mut store = NOTES_STORE
                .get_or_init(|| Mutex::new(superior_core::notes_store::NotesStore::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let next_num = store.notes.len() + 1;
            if let Ok(idx) = store.create_note(&format!("Note {next_num}"), "New note") {
                SELECTED_NOTE_IDX.store(idx, Ordering::SeqCst);
                NOTE_EDITOR_FOCUSED.store(true, Ordering::SeqCst);
                PINNED_EXPANDED.store(true, Ordering::SeqCst);
                drop(store);
                persist_windows_notes();
            }
            return;
        }
        if NOTE_DEL_BUTTON.contains(x, y) {
            let mut store = NOTES_STORE
                .get_or_init(|| Mutex::new(superior_core::notes_store::NotesStore::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let sel = SELECTED_NOTE_IDX.load(Ordering::SeqCst);
            if store.delete_note(sel) {
                if sel >= store.notes.len() && sel > 0 {
                    SELECTED_NOTE_IDX.store(sel - 1, Ordering::SeqCst);
                }
                NOTE_EDITOR_FOCUSED.store(false, Ordering::SeqCst);
                drop(store);
                persist_windows_notes();
            }
            return;
        }
        if (118..=258).contains(&y) && (20..=160).contains(&x) {
            let row = ((y - 118) / 28) as usize;
            let len = NOTES_STORE
                .get_or_init(|| Mutex::new(superior_core::notes_store::NotesStore::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .notes
                .len();
            if row < len {
                SELECTED_NOTE_IDX.store(row, Ordering::SeqCst);
                NOTE_EDITOR_FOCUSED.store(false, Ordering::SeqCst);
            }
            return;
        }
        if NOTE_EDITOR_BOX.contains(x, y) {
            let mut store = NOTES_STORE
                .get_or_init(|| Mutex::new(superior_core::notes_store::NotesStore::default()))
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            if store.notes.is_empty()
                && let Ok(idx) = store.create_note("Quick Note", " ")
            {
                SELECTED_NOTE_IDX.store(idx, Ordering::SeqCst);
                let _ = store.update_note(0, "");
            }
            NOTE_EDITOR_FOCUSED.store(true, Ordering::SeqCst);
            PINNED_EXPANDED.store(true, Ordering::SeqCst);
            return;
        }
        NOTE_EDITOR_FOCUSED.store(false, Ordering::SeqCst);
    }
}

pub(crate) fn handle_tools_click(hwnd: HWND, x: i32, y: i32) {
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

pub(crate) fn handle_shelf_click(hwnd: HWND, x: i32, y: i32) {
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

pub(crate) fn handle_settings_click(hwnd: HWND, x: i32, y: i32) {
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
            } else if STYLE_LYRICS_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.lyrics_enabled);
                if update_saved_settings(|s| s.lyrics_enabled = next) {
                    sync_windows_lyrics_if_needed(true);
                }
            } else if STYLE_WATER_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.water_reminder_enabled);
                if update_saved_settings(|s| s.water_reminder_enabled = next) {
                    with_water_reminder(|w| w.ensure_enabled(next, Instant::now()));
                    unsafe { update_countdown_timer(hwnd) };
                }
            } else if STYLE_AGENTS_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.agents_enabled);
                let _ = update_saved_settings(|s| s.agents_enabled = next);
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
            } else if PREFS_SHELF_PERSIST_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.shelf_persist);
                if update_saved_settings(|s| s.shelf_persist = next) {
                    save_shelf_state();
                }
            } else if PREFS_ANIMATED_BG_BUTTON.contains(x, y) {
                let next = settings_snapshot()
                    .map(|s| s.animated_background.next())
                    .unwrap_or_default();
                let _ = update_saved_settings(|s| s.animated_background = next);
                unsafe { wake_from_heartbeat(hwnd) };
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
                if update_saved_settings(|s| {
                    s.pill_mode = next_mode;
                    s.game_overlay_enabled = next_mode == CollapsedPillMode::Telemetry;
                }) {
                    unsafe { update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst)) };
                }
            } else if SHELL_FOCUS_BUTTON.contains(x, y) {
                toggle_focus_mode(hwnd);
            } else if SHELL_NOTIF_BUTTON.contains(x, y) {
                let next = !settings_snapshot().is_some_and(|s| s.notifications_enabled);
                if update_saved_settings(|s| s.notifications_enabled = next) {
                    if let Some(notifs) = NOTIFICATIONS.get() {
                        if !next {
                            NOTIF_BASELINE_SEEDED.store(false, Ordering::SeqCst);
                            SEEN_NOTIF_KEYS
                                .get_or_init(|| Mutex::new(Vec::new()))
                                .lock()
                                .unwrap_or_else(|p| p.into_inner())
                                .clear();
                        }
                        notifs.set_enabled(next);
                        notifs.refresh();
                    }
                    if next && !has_package_identity() {
                        show_pill_notification_banner(
                            hwnd,
                            0,
                            "Notifications",
                            "MSIX Identity Needed",
                            "Build sparse MSIX for Windows toast access",
                            NOTIF_ALERT_MS,
                        );
                    }
                }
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

#[cfg(test)]
mod tests {
    use super::{
        AnimatedBackground, FrameDriveInputs, FrameDriveMode, clock_display_active,
        decide_frame_drive, parse_frame_stats_env, should_arm_clock_rollover,
        should_poll_media_on_heartbeat, visualizer_visible,
    };
    use crate::settings::{CollapsedPillMode, Settings};
    use crate::state::{TAB_MEDIA, TAB_PLAN};

    fn base_idle_inputs() -> FrameDriveInputs {
        FrameDriveInputs {
            anim_active: false,
            reduced_motion: false,
            shader_animated: true,
            expanded: false,
            spectrum_ready: true,
            media_playing: false,
            spectrum_enabled: true,
            on_media_tab: false,
            pill_shows_media: true,
            lookup_open: false,
            pointer_over_island: false,
            hover_glow_settling: false,
            transition_running: false,
            animated_background: AnimatedBackground::ActiveOnly,
        }
    }

    #[test]
    fn frame_drive_policy_table_matches_all_scenarios() {
        let cases = [
            (
                "collapsed idle",
                base_idle_inputs(),
                FrameDriveMode::Heartbeat,
            ),
            (
                "hovered",
                FrameDriveInputs {
                    pointer_over_island: true,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Drive,
            ),
            (
                "mid-transition",
                FrameDriveInputs {
                    transition_running: true,
                    animated_background: AnimatedBackground::Off,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Drive,
            ),
            (
                "hover glow settling",
                FrameDriveInputs {
                    hover_glow_settling: true,
                    shader_animated: false,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Drive,
            ),
            (
                "visualizer on",
                FrameDriveInputs {
                    media_playing: true,
                    spectrum_ready: true,
                    spectrum_enabled: true,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Drive,
            ),
            (
                "media playing with spectrum off (collapsed idle)",
                FrameDriveInputs {
                    media_playing: true,
                    spectrum_enabled: false,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Heartbeat,
            ),
            (
                "timer running while collapsed idle (ActiveOnly animated)",
                base_idle_inputs(),
                FrameDriveMode::Heartbeat,
            ),
            (
                "timer running while collapsed idle (Off/static)",
                FrameDriveInputs {
                    animated_background: AnimatedBackground::Off,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Stopped,
            ),
            (
                "Always",
                FrameDriveInputs {
                    animated_background: AnimatedBackground::Always,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Drive,
            ),
            (
                "Off (even hovered without transition)",
                FrameDriveInputs {
                    pointer_over_island: true,
                    animated_background: AnimatedBackground::Off,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Stopped,
            ),
            (
                "reduced_motion",
                FrameDriveInputs {
                    pointer_over_island: true,
                    reduced_motion: true,
                    animated_background: AnimatedBackground::Always,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Stopped,
            ),
            (
                "collapsed Weather pill with media playing (ActiveOnly)",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: false,
                    ..base_idle_inputs()
                },
                FrameDriveMode::Heartbeat,
            ),
        ];

        for (label, inputs, expected) in cases {
            assert_eq!(
                decide_frame_drive(inputs),
                expected,
                "case `{label}` mismatch"
            );
        }
    }

    #[test]
    fn visualizer_visibility_table_matches_all_scenarios() {
        let cases = [
            (
                "collapsed ClockMedia with Bars",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: true,
                    spectrum_enabled: true,
                    ..base_idle_inputs()
                },
                true,
                FrameDriveMode::Drive,
            ),
            (
                "collapsed Weather mode with media playing",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: false,
                    spectrum_enabled: true,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Heartbeat,
            ),
            (
                "collapsed ClockMedia with spectrum Off",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: true,
                    spectrum_enabled: false,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Heartbeat,
            ),
            (
                "collapsed ClockMedia while lookup open",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: true,
                    spectrum_enabled: true,
                    lookup_open: true,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Heartbeat,
            ),
            (
                "expanded on TAB_MEDIA (even when pill is Weather)",
                FrameDriveInputs {
                    expanded: true,
                    on_media_tab: true,
                    media_playing: true,
                    pill_shows_media: false,
                    spectrum_enabled: true,
                    ..base_idle_inputs()
                },
                true,
                FrameDriveMode::Drive,
            ),
            (
                "expanded on another tab (static/Off background)",
                FrameDriveInputs {
                    expanded: true,
                    on_media_tab: false,
                    media_playing: true,
                    pill_shows_media: true,
                    spectrum_enabled: true,
                    animated_background: AnimatedBackground::Off,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Stopped,
            ),
            (
                "Always animated background on Weather pill with media playing",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: false,
                    spectrum_enabled: true,
                    animated_background: AnimatedBackground::Always,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Drive,
            ),
            (
                "Off animated background on Weather pill with media playing",
                FrameDriveInputs {
                    media_playing: true,
                    pill_shows_media: false,
                    spectrum_enabled: true,
                    animated_background: AnimatedBackground::Off,
                    ..base_idle_inputs()
                },
                false,
                FrameDriveMode::Stopped,
            ),
        ];

        for (label, inputs, exp_vis, exp_mode) in cases {
            assert_eq!(
                visualizer_visible(inputs),
                exp_vis,
                "visualizer_visible mismatch for `{label}`"
            );
            assert_eq!(
                decide_frame_drive(inputs),
                exp_mode,
                "decide_frame_drive mismatch for `{label}`"
            );
        }
    }

    #[test]
    fn heartbeat_media_poll_runs_only_when_collapsed_and_media_mode() {
        assert!(!should_poll_media_on_heartbeat(0, 1999, false, true));
        assert!(should_poll_media_on_heartbeat(0, 2000, false, true));
        assert!(!should_poll_media_on_heartbeat(0, 5000, true, true));
        assert!(!should_poll_media_on_heartbeat(0, 5000, false, false));
    }

    #[test]
    fn frame_stats_env_is_opt_in_only_for_one() {
        use std::ffi::OsStr;
        assert!(!parse_frame_stats_env(None));
        assert!(!parse_frame_stats_env(Some(OsStr::new(""))));
        assert!(!parse_frame_stats_env(Some(OsStr::new("0"))));
        assert!(!parse_frame_stats_env(Some(OsStr::new("true"))));
        assert!(parse_frame_stats_env(Some(OsStr::new("1"))));
    }

    #[test]
    fn clock_rollover_arms_only_in_stopped_visible_clock_states() {
        let mut s = Settings {
            pill_mode: CollapsedPillMode::ClockMedia,
            ..Default::default()
        };
        assert!(clock_display_active(&s, false, TAB_MEDIA, false, false));

        s.pill_mode = CollapsedPillMode::Weather;
        assert!(clock_display_active(&s, false, TAB_MEDIA, false, false));

        s.pill_mode = CollapsedPillMode::Telemetry;
        assert!(!clock_display_active(&s, false, TAB_MEDIA, false, false));
        s.slim_on_maximized = true;
        assert!(clock_display_active(&s, false, TAB_MEDIA, false, true));

        assert!(!clock_display_active(&s, true, TAB_MEDIA, false, false));
        assert!(clock_display_active(&s, true, TAB_PLAN, false, false));
        assert!(!clock_display_active(&s, false, TAB_PLAN, true, false));

        assert!(should_arm_clock_rollover(
            true,
            false,
            false,
            false,
            FrameDriveMode::Stopped,
            true
        ));
        assert!(!should_arm_clock_rollover(
            false,
            false,
            false,
            false,
            FrameDriveMode::Stopped,
            true
        ));
        assert!(!should_arm_clock_rollover(
            true,
            true,
            false,
            false,
            FrameDriveMode::Stopped,
            true
        ));
        assert!(!should_arm_clock_rollover(
            true,
            false,
            true,
            false,
            FrameDriveMode::Stopped,
            true
        ));
        assert!(!should_arm_clock_rollover(
            true,
            false,
            false,
            true,
            FrameDriveMode::Stopped,
            true
        ));
        assert!(!should_arm_clock_rollover(
            true,
            false,
            false,
            false,
            FrameDriveMode::Heartbeat,
            true
        ));
        assert!(!should_arm_clock_rollover(
            true,
            false,
            false,
            false,
            FrameDriveMode::Stopped,
            false
        ));
    }

    #[test]
    fn passive_collapsed_visualizer_caps_drive_fps_at_30() {
        let base = FrameDriveInputs {
            anim_active: false,
            reduced_motion: false,
            shader_animated: true,
            expanded: false,
            spectrum_ready: true,
            media_playing: true,
            spectrum_enabled: true,
            on_media_tab: true,
            pill_shows_media: true,
            lookup_open: false,
            pointer_over_island: false,
            hover_glow_settling: false,
            transition_running: false,
            animated_background: AnimatedBackground::ActiveOnly,
        };
        assert_eq!(
            superior_core::layout::effective_drive_target_fps(base, 60),
            30
        );

        let mut hovered = base;
        hovered.pointer_over_island = true;
        assert_eq!(
            superior_core::layout::effective_drive_target_fps(hovered, 60),
            60
        );

        let mut expanded_media = base;
        expanded_media.expanded = true;
        assert_eq!(
            superior_core::layout::effective_drive_target_fps(expanded_media, 60),
            60
        );
    }

    #[test]
    fn clipboard_filter_preserves_original_indices_for_actions() {
        let items = vec![
            "alpha token".to_owned(),
            "beta secret".to_owned(),
            "alpha note".to_owned(),
        ];
        let filtered = crate::clipboard::filter_clips(&items, "alpha");
        assert_eq!(
            filtered,
            vec![(0, "alpha token".to_owned()), (2, "alpha note".to_owned())]
        );
        assert_eq!(crate::clipboard::ClipboardFilterKind::Images.label(), "IMG");
    }
}
