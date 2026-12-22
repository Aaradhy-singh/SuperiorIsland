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
mod state;
mod system;
#[cfg(test)]
mod tasks;
mod theme;
mod timer;
mod tools;
mod ui;
mod weather;
mod window;

use agents::sample_local_agents;
use audio::{AudioClient, AudioSnapshot};
use backdrop::BackdropManager;
use bluetooth::BluetoothClient;
use brightness::BrightnessClient;
use clipboard::ClipboardClient;
use controls::ControlsClient;
use gpu::{GpuCompositor, ShaderBmpSpec, render_shader_bmp};
use icons::IconCache;
use launcher::{execute_target, search_targets};
use lookup::LookupClient;
use media::{Availability, MediaClient, MediaSnapshot, PlaybackState};
use modules::with_watchdog;
use notifications::NotificationClient;
use privacy::{PrivacyClient, read_lock_keys};
use render::{adaptive_frame_interval_ms, render_to_bmp};
#[cfg(test)]
use render::{colorref, rgb_from_colorref, scale_for_dpi};
use settings::{
    AccentMode, AnimationStyle, BackdropMaterial, CollapsedPillMode, EdgePosition,
    MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings, TOP_GAP_PRESETS,
};
use shelf::{MAX_SHELF_ITEMS, ShelfItem};
use spectrum::SpectrumClient;
pub(crate) use state::*;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use system::{BatteryStatus, SystemClient};
use timer::FocusPhase;
use tools::{convert_text_query, evaluate_expression, format_calc_result};
#[cfg(test)]
use ui::paint_layered_overlay;
use ui::{
    ExpandedSnapshots, effective_theme, paint_layered_overlay_with_snaps,
    paint_overlay_surface_with_snaps,
};
use weather::{WeatherClient, WeatherSnapshot, WeatherStatus};
pub(crate) use window::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::RemoteDesktop::*;
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, WaitForSingleObjectEx};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub(crate) fn load_app_icon(small: bool) -> std::result::Result<HICON, windows::core::Error> {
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

pub(crate) fn add_tray_icon(hwnd: HWND) -> bool {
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

pub(crate) fn remove_tray_icon(hwnd: HWND) {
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

pub(crate) unsafe fn toggle_overlay(hwnd: HWND) {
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

pub(crate) unsafe fn open_quick_lookup(hwnd: HWND) {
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

pub(crate) unsafe fn close_quick_lookup(hwnd: HWND) {
    LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
    unsafe {
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, false);
        update_active_provider_timer(hwnd, false);
        update_countdown_timer(hwnd);
        repaint_overlay(hwnd);
    }
}

pub(crate) unsafe fn submit_quick_lookup(hwnd: HWND) {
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

pub(crate) unsafe fn toggle_game_hud(hwnd: HWND) {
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

pub(crate) unsafe fn reveal_overlay(hwnd: HWND) {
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

pub(crate) unsafe fn show_tray_menu(hwnd: HWND) {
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
