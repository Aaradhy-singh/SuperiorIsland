#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

#[cfg(target_os = "windows")]
mod agents;
#[cfg(target_os = "windows")]
mod audio;
#[cfg(target_os = "windows")]
mod backdrop;
#[cfg(target_os = "windows")]
mod bluetooth;
#[cfg(target_os = "windows")]
mod brightness;
#[cfg(target_os = "windows")]
mod calendar;
#[cfg(target_os = "windows")]
mod capture;
#[cfg(target_os = "windows")]
mod clipboard;
#[cfg(target_os = "windows")]
mod controls;
#[cfg(target_os = "windows")]
mod dnd;
#[cfg(target_os = "windows")]
mod gpu;
#[cfg(target_os = "windows")]
mod hotkey;
#[cfg(target_os = "windows")]
mod i18n;
#[cfg(target_os = "windows")]
mod icons;
#[cfg(target_os = "windows")]
mod launcher;
#[cfg(target_os = "windows")]
mod lookup;
#[cfg(target_os = "windows")]
mod lyrics;
#[cfg(target_os = "windows")]
mod media;
#[cfg(target_os = "windows")]
mod modules;
#[cfg(target_os = "windows")]
mod net;
#[cfg(target_os = "windows")]
mod notes;
#[cfg(target_os = "windows")]
mod notifications;
#[cfg(target_os = "windows")]
mod privacy;
#[cfg(target_os = "windows")]
mod qr;
#[cfg(target_os = "windows")]
mod render;
#[cfg(target_os = "windows")]
mod settings;
#[cfg(target_os = "windows")]
mod shelf;
#[cfg(target_os = "windows")]
mod spectrum;
#[cfg(target_os = "windows")]
mod startup;
#[cfg(target_os = "windows")]
mod state;
#[cfg(target_os = "windows")]
mod system;
#[cfg(target_os = "windows")]
mod tasks;
#[cfg(target_os = "windows")]
mod theme;
#[cfg(target_os = "windows")]
mod timer;
#[cfg(target_os = "windows")]
mod tools;
#[cfg(target_os = "windows")]
mod tray;
#[cfg(target_os = "windows")]
mod ui;
#[cfg(target_os = "windows")]
mod weather;
#[cfg(target_os = "windows")]
mod window;

#[cfg(target_os = "windows")]
use agents::sample_local_agents;
#[cfg(target_os = "windows")]
use audio::{AudioClient, AudioSnapshot};
#[cfg(target_os = "windows")]
use backdrop::BackdropManager;
#[cfg(target_os = "windows")]
use bluetooth::BluetoothClient;
#[cfg(target_os = "windows")]
use brightness::BrightnessClient;
#[cfg(target_os = "windows")]
use clipboard::ClipboardClient;
#[cfg(target_os = "windows")]
use controls::ControlsClient;
#[cfg(target_os = "windows")]
use gpu::{GpuCompositor, ShaderBmpSpec, render_shader_bmp};
#[cfg(target_os = "windows")]
pub(crate) use hotkey::*;
#[cfg(target_os = "windows")]
use icons::IconCache;
#[cfg(target_os = "windows")]
use launcher::search_targets;
#[cfg(target_os = "windows")]
use lookup::LookupClient;
#[cfg(target_os = "windows")]
use lyrics::LyricsClient;
#[cfg(target_os = "windows")]
use media::{Availability, MediaClient, MediaSnapshot, PlaybackState};
#[cfg(target_os = "windows")]
use modules::with_watchdog;
#[cfg(target_os = "windows")]
use notifications::NotificationClient;
#[cfg(target_os = "windows")]
use privacy::{PrivacyClient, read_lock_keys};
#[cfg(target_os = "windows")]
use render::{adaptive_frame_interval_ms, render_to_bmp};
#[cfg(all(test, target_os = "windows"))]
use render::{colorref, rgb_from_colorref, scale_for_dpi};
#[cfg(target_os = "windows")]
use settings::{
    AccentMode, CollapsedPillMode, MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings,
};
#[cfg(target_os = "windows")]
use shelf::{MAX_SHELF_ITEMS, ShelfItem};
#[cfg(target_os = "windows")]
use spectrum::SpectrumClient;
#[cfg(target_os = "windows")]
pub(crate) use state::*;
#[cfg(target_os = "windows")]
use std::mem::size_of;
#[cfg(target_os = "windows")]
use std::path::PathBuf;
#[cfg(target_os = "windows")]
use std::sync::Mutex;
#[cfg(target_os = "windows")]
use std::sync::atomic::Ordering;
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};
#[cfg(target_os = "windows")]
use system::{BatteryStatus, SystemClient};
#[cfg(target_os = "windows")]
use timer::FocusPhase;
#[cfg(target_os = "windows")]
pub(crate) use tray::*;
#[cfg(all(test, target_os = "windows"))]
use ui::paint_layered_overlay;
#[cfg(target_os = "windows")]
use ui::{
    ExpandedSnapshots, effective_theme, paint_layered_overlay_with_snaps,
    paint_overlay_surface_with_snaps,
};
#[cfg(target_os = "windows")]
use weather::{WeatherClient, WeatherSnapshot, WeatherStatus};
#[cfg(target_os = "windows")]
pub(crate) use window::*;
#[cfg(target_os = "windows")]
use windows::Win32::Foundation::*;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::*;
#[cfg(target_os = "windows")]
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
#[cfg(target_os = "windows")]
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
#[cfg(target_os = "windows")]
use windows::Win32::System::RemoteDesktop::*;
#[cfg(target_os = "windows")]
use windows::Win32::System::Threading::{CreateMutexW, INFINITE, WaitForSingleObjectEx};
#[cfg(target_os = "windows")]
use windows::Win32::UI::Accessibility::*;
#[cfg(target_os = "windows")]
use windows::Win32::UI::HiDpi::*;
#[cfg(target_os = "windows")]
use windows::Win32::UI::Shell::DragAcceptFiles;
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::*;
#[cfg(target_os = "windows")]
use windows::core::*;

#[cfg(target_os = "windows")]
fn selftest() {
    println!("SuperiorIsland self-test");
    println!("Settings: {:?}", Settings::load());
    println!("Modules:");
    for module in modules::defaults() {
        println!("  {} ({})", module.title(), module.id());
    }
    println!("RESULT: self-test completed");
}

#[cfg(target_os = "windows")]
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
    let (notifs, notifs_worker) = NotificationClient::start_with_notify(false, 0, 0);
    notifs.set_enabled(true);
    let (bluetooth, bluetooth_worker) = BluetoothClient::start_with_notify(0, 0);
    bluetooth.set_enabled(true);

    media.refresh();
    audio.refresh();
    controls.refresh();
    brightness.refresh(primary_monitor.0 as isize);
    system.refresh();
    bluetooth.refresh();
    notifs.refresh();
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

#[cfg(target_os = "windows")]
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

#[cfg(target_os = "windows")]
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

#[cfg(target_os = "windows")]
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

#[cfg(target_os = "windows")]
fn platform_main() {
    modules::install_panic_hook();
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
                GPU_WAITABLE_HANDLE.store(gpu.waitable_handle().0 as isize, Ordering::Release);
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
        let (lyrics_client, _lyrics_worker) =
            LyricsClient::start_with_notify(notify_hwnd, WM_PROVIDER_UPDATED);
        let _ = LYRICS.set(lyrics_client);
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

        let missed_tasks_banner = init_tasks_and_notes_state();
        with_water_reminder(|_| {});
        refresh_cached_snapshots();
        update_click_through_style(hwnd);
        present_overlay(hwnd);
        update_countdown_timer(hwnd);
        if let Some((count, sample)) = missed_tasks_banner {
            let body = if count > 1 {
                format!("{sample} (+{} more overdue)", count - 1)
            } else {
                sample
            };
            show_pill_notification_banner(
                hwnd,
                0,
                "Overdue Task",
                &format!("{count} Overdue on Startup"),
                &body,
                NOTIF_ALERT_MS,
            );
        }
        if frame_stats_enabled() {
            let _ = SetTimer(hwnd, FRAME_STATS_TIMER_ID, FRAME_STATS_FLUSH_MS, None);
        }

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

        register_hotkeys(hwnd);
        present_overlay(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        present_overlay(hwnd);
        update_fullscreen_state(hwnd);
        sync_clock_rollover_timer(hwnd);

        let init_hz = target_monitor_info(hwnd, MonitorFollowMode::ForegroundWindow)
            .map(|(_, _, hz)| hz)
            .unwrap_or(60);
        CACHED_MONITOR_HZ.store(init_hz, Ordering::SeqCst);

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
            let mode_now = current_frame_drive_mode(&settings_now);
            let dirty_now = NEEDS_PRESENT.load(Ordering::Acquire);
            let visible_now = IsWindowVisible(hwnd).as_bool();
            if !visible_now {
                was_anim_active = false;
                stop_heartbeat_timer(hwnd);
                stop_clock_rollover_timer(hwnd);
                set_high_res_timer(false);
                let _ =
                    MsgWaitForMultipleObjectsEx(None, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                continue;
            }

            match mode_now {
                FrameDriveMode::Drive => {
                    stop_heartbeat_timer(hwnd);
                    stop_clock_rollover_timer(hwnd);
                    set_high_res_timer(true);
                    let anim_now = ANIM_ACTIVE.load(Ordering::SeqCst);
                    let hz = CACHED_MONITOR_HZ.load(Ordering::SeqCst);
                    let eff_fps = effective_drive_target_fps_now(&settings_now);
                    let min_interval =
                        Duration::from_millis(adaptive_frame_interval_ms(hz, eff_fps) as u64);

                    // At most one D3D11/DXGI Present per frame interval; input never blocks on VSync.
                    if dirty_now
                        || (anim_now && !was_anim_active)
                        || last_frame_step.elapsed() >= min_interval
                    {
                        NEEDS_PRESENT.store(false, Ordering::Release);
                        let waitable_raw = GPU_WAITABLE_HANDLE.load(Ordering::Acquire);
                        if waitable_raw != 0 && HAS_GPU_COMPOSITOR.load(Ordering::Acquire) {
                            let _ = WaitForSingleObjectEx(
                                HANDLE(waitable_raw as *mut std::ffi::c_void),
                                16,
                                false,
                            );
                        }
                        step_expand_animation(hwnd);
                        last_frame_step = Instant::now();
                    }
                    was_anim_active = ANIM_ACTIVE.load(Ordering::SeqCst);

                    let post_mode =
                        current_frame_drive_mode(&settings_snapshot().unwrap_or_default());
                    if post_mode == FrameDriveMode::Heartbeat {
                        enter_heartbeat_mode(hwnd, false);
                        let _ = MsgWaitForMultipleObjectsEx(
                            None,
                            INFINITE,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                        continue;
                    }
                    if post_mode == FrameDriveMode::Stopped {
                        set_high_res_timer(false);
                        sync_clock_rollover_timer(hwnd);
                        let _ = MsgWaitForMultipleObjectsEx(
                            None,
                            INFINITE,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                        continue;
                    }

                    let remain_ms = if NEEDS_PRESENT.load(Ordering::Acquire) {
                        0
                    } else {
                        min_interval
                            .saturating_sub(last_frame_step.elapsed())
                            .as_millis()
                            .clamp(1, 16) as u32
                    };
                    if remain_ms > 0 {
                        let _ = MsgWaitForMultipleObjectsEx(
                            None,
                            remain_ms,
                            QS_ALLINPUT,
                            MWMO_INPUTAVAILABLE,
                        );
                    }
                }
                FrameDriveMode::Heartbeat => {
                    was_anim_active = false;
                    stop_clock_rollover_timer(hwnd);
                    if !HEARTBEAT_ACTIVE.load(Ordering::Acquire) {
                        enter_heartbeat_mode(hwnd, true);
                    } else if dirty_now {
                        NEEDS_PRESENT.store(false, Ordering::Release);
                        step_expand_animation(hwnd);
                    }
                    set_high_res_timer(false);
                    let _ = MsgWaitForMultipleObjectsEx(
                        None,
                        INFINITE,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                }
                FrameDriveMode::Stopped => {
                    was_anim_active = false;
                    stop_heartbeat_timer(hwnd);
                    sync_clock_rollover_timer(hwnd);
                    if dirty_now {
                        NEEDS_PRESENT.store(false, Ordering::Release);
                        let waitable_raw = GPU_WAITABLE_HANDLE.load(Ordering::Acquire);
                        if waitable_raw != 0 && HAS_GPU_COMPOSITOR.load(Ordering::Acquire) {
                            let _ = WaitForSingleObjectEx(
                                HANDLE(waitable_raw as *mut std::ffi::c_void),
                                16,
                                false,
                            );
                        }
                        step_expand_animation(hwnd);
                    }
                    set_high_res_timer(false);
                    let _ = MsgWaitForMultipleObjectsEx(
                        None,
                        INFINITE,
                        QS_ALLINPUT,
                        MWMO_INPUTAVAILABLE,
                    );
                }
            }
        }
        stop_heartbeat_timer(hwnd);
        stop_clock_rollover_timer(hwnd);
        set_high_res_timer(false);

        unregister_hotkeys(hwnd);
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
        if let Some(lyrics) = LYRICS.get() {
            lyrics.shutdown();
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

#[cfg(target_os = "linux")]
fn platform_main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if !superior_linux::handle_cli_args(&args) {
        superior_linux::shell::run();
    }
}

#[cfg(target_os = "macos")]
fn platform_main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if !superior_macos::handle_cli_args(&args) {
        superior_macos::shell::run();
    }
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn platform_main() {
    superior_core::panic_log::install_panic_hook();
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--selftest") {
        println!("SuperiorIsland self-test");
        println!(
            "Settings dir: {}",
            superior_core::settings::Settings::dir().display()
        );
        println!("RESULT: self-test completed");
        return;
    }
    eprintln!("Unsupported operating system for SuperiorIsland.");
}

fn main() {
    platform_main();
}

#[cfg(all(test, target_os = "windows"))]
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

    #[test]
    fn collapsed_hover_glow_animates_and_settles() {
        let mut rig = SpringRig::default();
        rig.hover_glow.set_target(100.0);
        let mut steps = 0;
        let mut moving = true;
        while moving && steps < 300 {
            moving = rig.step(1.0 / 60.0, AnimationStyle::Fluid);
            steps += 1;
        }
        assert!(!moving);
        assert_eq!(rig.hover_glow.value, 100.0);

        rig.hover_glow.set_target(0.0);
        steps = 0;
        moving = true;
        while moving && steps < 300 {
            moving = rig.step(1.0 / 60.0, AnimationStyle::Fluid);
            steps += 1;
        }
        assert!(!moving);
        assert_eq!(rig.hover_glow.value, 0.0);
    }
}
