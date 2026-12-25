use crate::audio;
use crate::autostart;
use crate::brightness;
use crate::clipboard::{self, ClipboardBuffer};
use crate::controls;
use crate::instance;
use crate::launcher;
use crate::lookup;
use crate::lyrics;
use crate::media;
use crate::notifications;
use crate::spectrum;
use crate::system::LinuxSystemSampler;
use crate::tools;
use crate::tray::{self, TrayCommand};
use crate::weather;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use superior_core::controller::{IslandController, UiAction};
use superior_core::layout::{
    FrameDriveMode, SHADOW_PAD, TAB_MEDIA, TAB_SYSTEM, TAB_VOLUME, TOOL_COLOR, TOOL_SHOT_OCR,
    effective_dpi, effective_pill_mode, scale_for_dpi,
};
use superior_core::models::{
    AppNotification, ControlsSnapshot, DndStatus, ExpandedSnapshots, LookupSnapshot,
    NotificationAccess, PlaybackState, PrivacySnapshot,
};
use superior_core::settings::{
    AccentMode, CollapsedPillMode, EdgePosition, MonitorFollowMode, Settings, SpectrumStyle,
};
use superior_core::tools::ColorPickResult;
use superior_core::weather::GeoCache;
use superior_wgpu::{
    SkiaFontAtlas, WgpuCompositor, build_frame_params_for_controller, render_ui_foreground_rgba,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::x11::{WindowAttributesExtX11, WindowType as XWindowType};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

#[derive(Clone, Copy, Debug)]
enum UserEvent {
    RevealWindow,
    IncomingNotification,
    TrayEvent,
    Wake,
}

#[derive(Default)]
struct AsyncUpdates {
    color_pick: Option<ColorPickResult>,
    ocr_text: Option<String>,
    shot_message: Option<String>,
    shot_shelf_path: Option<PathBuf>,
    picked_shelf_files: Option<Vec<PathBuf>>,
    switch_tool_page: Option<u32>,
    custom_accent: Option<u32>,
    lookup_result: Option<LookupSnapshot>,
    system_accent: Option<Option<u32>>,
    controls: Option<ControlsSnapshot>,
    dnd: Option<DndStatus>,
    privacy: Option<PrivacySnapshot>,
    lyrics: Option<(u64, superior_core::lyrics::LyricsSnapshot)>,
    agents: Option<superior_core::agents::AgentsSnapshot>,
}

struct AppState {
    window: Option<Arc<Window>>,
    compositor: Option<WgpuCompositor>,
    atlas: SkiaFontAtlas,
    controller: IslandController,
    proxy: EventLoopProxy<UserEvent>,
    start_instant: Instant,
    last_step: Instant,
    last_media_poll: Instant,
    last_av_poll: Instant,
    last_controls_poll: Instant,
    last_weather_poll: Instant,
    last_sys_poll: Instant,
    last_agents_poll: Instant,
    last_active_tab: u32,
    modifiers: ModifiersState,
    cursor_dip: Option<(i32, i32)>,
    last_global_cursor: Option<(i32, i32)>,
    dpi: u32,
    night_tint_on: bool,
    preferred_media_source: Option<String>,
    shared_snaps: Arc<Mutex<ExpandedSnapshots>>,
    async_updates: Arc<Mutex<AsyncUpdates>>,
    clipboard_buf: Arc<Mutex<ClipboardBuffer>>,
    geo_cache: Arc<Mutex<Option<GeoCache>>>,
    sys_sampler: Arc<Mutex<LinuxSystemSampler>>,
    modal_picker_active: Arc<AtomicBool>,
    lyrics_seq: Arc<AtomicU64>,
    last_applied_lyrics_seq: u64,
    notifs: notifications::LinuxNotificationClient,
    tray: tray::LinuxTrayClient,
    cached_ui: Option<(u32, u32, Vec<u8>)>,
    last_dims_px: (u32, u32),
    last_pos_px: (i32, i32),
    last_hittest: bool,
}

impl AppState {
    fn new(settings: Settings, proxy: EventLoopProxy<UserEvent>) -> Self {
        let targets = launcher::scan_desktop_applications();
        let auto = autostart::is_enabled();
        let mut clip_buf = ClipboardBuffer::default();
        clip_buf.set_enabled(settings.clipboard_enabled);
        clip_buf.set_images_enabled(settings.clipboard_images_enabled);
        let initial_notifs = settings.notifications_enabled;
        let mut controller = IslandController::new(settings, targets, auto);
        let notif_proxy = proxy.clone();
        let notifs = notifications::LinuxNotificationClient::start(initial_notifs, move || {
            let _ = notif_proxy.send_event(UserEvent::IncomingNotification);
        });
        let tray_proxy = proxy.clone();
        let tray = tray::LinuxTrayClient::start(move || {
            let _ = tray_proxy.send_event(UserEvent::TrayEvent);
        });
        controller.snapshots.notifications.enabled = initial_notifs;
        controller.set_notification_access(notifs.access());
        controller.snapshots.agents =
            superior_core::agents::sample_local_agents(controller.settings.agents_enabled);
        let sys_sampler = LinuxSystemSampler::new();
        let now = Instant::now();
        Self {
            window: None,
            compositor: None,
            atlas: SkiaFontAtlas::new(),
            controller,
            proxy,
            start_instant: now,
            last_step: now,
            last_media_poll: now - Duration::from_secs(5),
            last_av_poll: now - Duration::from_secs(5),
            last_controls_poll: now - Duration::from_secs(5),
            last_weather_poll: now - Duration::from_secs(1800),
            last_sys_poll: now - Duration::from_secs(5),
            last_agents_poll: now - Duration::from_secs(5),
            last_active_tab: TAB_MEDIA,
            modifiers: ModifiersState::empty(),
            cursor_dip: None,
            last_global_cursor: None,
            dpi: 96,
            night_tint_on: false,
            preferred_media_source: None,
            shared_snaps: Arc::new(Mutex::new(ExpandedSnapshots::default())),
            async_updates: Arc::new(Mutex::new(AsyncUpdates::default())),
            clipboard_buf: Arc::new(Mutex::new(clip_buf)),
            geo_cache: Arc::new(Mutex::new(None)),
            sys_sampler: Arc::new(Mutex::new(sys_sampler)),
            modal_picker_active: Arc::new(AtomicBool::new(false)),
            lyrics_seq: Arc::new(AtomicU64::new(0)),
            last_applied_lyrics_seq: 0,
            notifs,
            tray,
            cached_ui: None,
            last_dims_px: (0, 0),
            last_pos_px: (i32::MIN, i32::MIN),
            last_hittest: true,
        }
    }

    fn effective_dpi_now(&self) -> u32 {
        effective_dpi(self.dpi, self.controller.settings.scale_percent)
    }

    fn pick_target_monitor(&self, win: &Window) -> Option<winit::monitor::MonitorHandle> {
        if self.controller.settings.follow_mode == MonitorFollowMode::MouseCursor
            && let Some((cx, cy)) = self.last_global_cursor
        {
            for mon in win.available_monitors() {
                let p = mon.position();
                let s = mon.size();
                if cx >= p.x && cx < p.x + s.width as i32 && cy >= p.y && cy < p.y + s.height as i32
                {
                    return Some(mon);
                }
            }
        }
        win.current_monitor().or_else(|| win.primary_monitor())
    }

    fn sync_window_geometry(&mut self) {
        let Some(win) = &self.window else {
            return;
        };
        let target_mon = self.pick_target_monitor(win);
        if let Some(ref mon) = target_mon {
            self.dpi = (mon.scale_factor() * 96.0).round().max(96.0) as u32;
        }
        let eff_dpi = self.effective_dpi_now();
        let (body_w, body_h) = self.controller.current_dims();
        let total_w = body_w + SHADOW_PAD * 2;
        let total_h = body_h + SHADOW_PAD * 2;
        let win_w_px = scale_for_dpi(total_w, eff_dpi).max(1) as u32;
        let win_h_px = scale_for_dpi(total_h, eff_dpi).max(1) as u32;
        if self.last_dims_px != (win_w_px, win_h_px) {
            self.last_dims_px = (win_w_px, win_h_px);
            let scale = eff_dpi as f64 / 96.0;
            let logical_w = (total_w as f64 * (scale / win.scale_factor())).max(1.0);
            let logical_h = (total_h as f64 * (scale / win.scale_factor())).max(1.0);
            let _ = win.request_inner_size(LogicalSize::new(logical_w, logical_h));
            if let Some(comp) = &mut self.compositor {
                comp.resize(win_w_px, win_h_px);
            }
            self.controller.needs_repaint = true;
        }
        if let Some(mon) = target_mon {
            let mon_pos = mon.position();
            let mon_size = mon.size();
            let w_px = scale_for_dpi(total_w, eff_dpi);
            let h_px = scale_for_dpi(total_h, eff_dpi);
            let pad_px = scale_for_dpi(SHADOW_PAD, eff_dpi);
            let gap_px = scale_for_dpi(self.controller.settings.effective_top_gap_dip(), eff_dpi);
            let offset_px = scale_for_dpi(
                self.controller.settings.monitor_offset_dip("default"),
                eff_dpi,
            );
            let (x, y) = match self.controller.settings.edge {
                EdgePosition::Top => (
                    mon_pos.x + (mon_size.width as i32 - w_px) / 2 + offset_px,
                    mon_pos.y + gap_px - pad_px,
                ),
                EdgePosition::Bottom => (
                    mon_pos.x + (mon_size.width as i32 - w_px) / 2 + offset_px,
                    mon_pos.y + mon_size.height as i32 - h_px - gap_px + pad_px,
                ),
                EdgePosition::Left => (
                    mon_pos.x + gap_px - pad_px,
                    mon_pos.y + (mon_size.height as i32 - h_px) / 2 + offset_px,
                ),
                EdgePosition::Right => (
                    mon_pos.x + mon_size.width as i32 - w_px - gap_px + pad_px,
                    mon_pos.y + (mon_size.height as i32 - h_px) / 2 + offset_px,
                ),
            };
            if self.last_pos_px != (x, y) {
                self.last_pos_px = (x, y);
                win.set_outer_position(PhysicalPosition::new(x, y));
            }
        }
        let want_hittest =
            self.controller.expanded || !self.controller.settings.click_through_collapsed;
        if want_hittest != self.last_hittest {
            self.last_hittest = want_hittest;
            let _ = win.set_cursor_hittest(want_hittest);
        }
    }

    fn dispatch_actions(&mut self, actions: Vec<UiAction>, event_loop: &ActiveEventLoop) {
        for act in actions {
            match act {
                UiAction::MediaTransport(t) => {
                    let src = self.controller.snapshots.media.source_id.clone();
                    std::thread::spawn(move || media::send_mpris_transport(&src, t));
                }
                UiAction::MediaSeek(pos_ms) => {
                    let src = self.controller.snapshots.media.source_id.clone();
                    let cur_ms = self.controller.snapshots.media.position_ms;
                    std::thread::spawn(move || media::send_mpris_seek(&src, pos_ms, cur_ms));
                }
                UiAction::MediaSelectSource(src) => {
                    self.preferred_media_source = src.clone();
                    let snaps = Arc::clone(&self.shared_snaps);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let m = media::poll_mpris_snapshot(src.as_deref());
                        if let Ok(mut g) = snaps.lock() {
                            g.media = m;
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::Audio(a) => {
                    let snaps = Arc::clone(&self.shared_snaps);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        audio::apply_audio_action(a);
                        let updated = audio::poll_audio_snapshot();
                        if let Ok(mut g) = snaps.lock() {
                            g.audio = updated;
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::Brightness(b) => {
                    let snaps = Arc::clone(&self.shared_snaps);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        brightness::apply_brightness_action(b);
                        let updated = brightness::poll_brightness_snapshot();
                        if let Ok(mut g) = snaps.lock() {
                            g.brightness = updated;
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::Controls(c) => {
                    let prev_night = self.night_tint_on;
                    if matches!(c, superior_core::models::ControlsAction::ToggleNightTint) {
                        self.night_tint_on = !prev_night;
                        self.controller.snapshots.controls.night_tint_on = self.night_tint_on;
                        self.controller.needs_repaint = true;
                    }
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let mut n = prev_night;
                        controls::apply_controls_action(c, &mut n);
                        let snap = controls::poll_controls_snapshot(n);
                        if let Ok(mut u) = updates.lock() {
                            u.controls = Some(snap);
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::ToggleClipboardCapture(en) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.set_enabled(en);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ToggleClipboardImages(en) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.set_images_enabled(en);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardCopyText(i) => {
                    if let Some(txt) = self.controller.snapshots.clipboard.items.get(i).cloned() {
                        std::thread::spawn(move || {
                            let _ = clipboard::write_os_clipboard_text(&txt);
                        });
                    }
                }
                UiAction::ClipboardCopyPinned(i) => {
                    if let Some(txt) = self.controller.snapshots.clipboard.pinned.get(i).cloned() {
                        std::thread::spawn(move || {
                            let _ = clipboard::write_os_clipboard_text(&txt);
                        });
                    }
                }
                UiAction::ClipboardPinText(i) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.pin_item(i);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardUnpinText(i) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.unpin_item(i);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardDeleteText(i) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.delete_item(i);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardCopyImage(i) => {
                    if let Ok(cb) = self.clipboard_buf.lock()
                        && let Some(png) = cb.image_png(i).map(|s| s.to_vec())
                    {
                        std::thread::spawn(move || {
                            let _ = clipboard::write_os_clipboard_png(&png);
                        });
                    }
                }
                UiAction::ClipboardDeleteImage(i) => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.delete_image(i);
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardClear => {
                    if let Ok(mut cb) = self.clipboard_buf.lock() {
                        cb.clear_unpinned();
                        self.controller.snapshots.clipboard = cb.snapshot();
                    }
                }
                UiAction::ClipboardCopyString(s) => {
                    std::thread::spawn(move || {
                        let _ = clipboard::write_os_clipboard_text(&s);
                    });
                }
                UiAction::ConfigureWeather { enabled, city } => {
                    let snaps = Arc::clone(&self.shared_snaps);
                    let cache = Arc::clone(&self.geo_cache);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                        let w = weather::fetch_weather(&city, enabled, &mut c);
                        if let Ok(mut g) = snaps.lock() {
                            g.weather = w;
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::RefreshWeather => {
                    let enabled = self.controller.settings.weather_enabled;
                    let city = self.controller.settings.weather_city.clone();
                    let snaps = Arc::clone(&self.shared_snaps);
                    let cache = Arc::clone(&self.geo_cache);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                        let w = weather::fetch_weather(&city, enabled, &mut c);
                        if let Ok(mut g) = snaps.lock() {
                            g.weather = w;
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::PickShelfFile => {
                    if !self.modal_picker_active.swap(true, Ordering::SeqCst) {
                        let updates = Arc::clone(&self.async_updates);
                        let active = Arc::clone(&self.modal_picker_active);
                        let proxy = self.proxy.clone();
                        std::thread::spawn(move || {
                            let picked = launcher::pick_shelf_files();
                            if !picked.is_empty()
                                && let Ok(mut u) = updates.lock()
                            {
                                u.picked_shelf_files = Some(picked);
                            }
                            active.store(false, Ordering::SeqCst);
                            let _ = proxy.send_event(UserEvent::Wake);
                        });
                    }
                }
                UiAction::PasteIntoShelf => {
                    if let Some(txt) = clipboard::read_os_clipboard_text()
                        && self.controller.shelf.add_snippet(&txt)
                    {
                        self.controller
                            .shelf
                            .save_if_enabled(self.controller.settings.shelf_persist);
                        self.controller.snapshots.shelf_items =
                            self.controller.shelf.items().to_vec();
                        self.controller.needs_repaint = true;
                    }
                }
                UiAction::OpenShelfItem(idx) => {
                    if let Some(item) = self.controller.shelf.items().get(idx).cloned() {
                        std::thread::spawn(move || {
                            let _ = launcher::open_shelf_item(&item);
                        });
                    }
                }
                UiAction::SaveShelf(shelf) => {
                    shelf.save_if_enabled(self.controller.settings.shelf_persist);
                }
                UiAction::ColorPickerCapture => {
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        match tools::pick_screen_color() {
                            Ok(picked) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.color_pick = Some(picked);
                                    u.switch_tool_page = Some(TOOL_COLOR);
                                }
                            }
                            Err(err) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.shot_message = Some(err);
                                }
                            }
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::ScreenshotCapture => {
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        match tools::capture_region_screenshot() {
                            Ok((path, w, h)) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.shot_message = Some(format!(
                                        "Saved {w}x{h} to {}",
                                        path.file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("Pictures/SuperiorIsland")
                                    ));
                                    u.shot_shelf_path = Some(path);
                                    u.switch_tool_page = Some(TOOL_SHOT_OCR);
                                }
                            }
                            Err(err) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.shot_message = Some(err);
                                    u.switch_tool_page = Some(TOOL_SHOT_OCR);
                                }
                            }
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::OcrCapture => {
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        match tools::capture_region_ocr() {
                            Ok(text) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.ocr_text = Some(text);
                                    u.switch_tool_page = Some(TOOL_SHOT_OCR);
                                }
                            }
                            Err(err) => {
                                if let Ok(mut u) = updates.lock() {
                                    u.shot_message = Some(err);
                                    u.switch_tool_page = Some(TOOL_SHOT_OCR);
                                }
                            }
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::LockWorkstation => {
                    std::thread::spawn(controls::lock_workstation);
                }
                UiAction::PickCustomAccent => {
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        if let Some(rgb) = controls::pick_custom_color_dialog()
                            && let Ok(mut u) = updates.lock()
                        {
                            u.custom_accent = Some(rgb);
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::QuickLookupQuery(query) => {
                    let updates = Arc::clone(&self.async_updates);
                    let proxy = self.proxy.clone();
                    std::thread::spawn(move || {
                        let res = lookup::run_online_lookup(&query);
                        if let Ok(mut u) = updates.lock() {
                            u.lookup_result = Some(res);
                        }
                        let _ = proxy.send_event(UserEvent::Wake);
                    });
                }
                UiAction::LaunchTarget(cmd) => {
                    std::thread::spawn(move || {
                        let _ = launcher::launch_target_command(&cmd);
                    });
                }
                UiAction::FetchLyrics {
                    title,
                    artist,
                    album,
                    duration_ms,
                    ..
                } => {
                    self.spawn_lyrics_fetch(title, artist, album, duration_ms);
                }
                UiAction::RefreshAgents => {
                    self.spawn_agents_refresh();
                }
                UiAction::NotifyTimerAlert { title, body } => {
                    if !self.controller.settings.focus_mode
                        && !(self.controller.settings.respect_dnd
                            && self.controller.snapshots.dnd.active)
                    {
                        self.controller.push_incoming_notification(
                            AppNotification {
                                id: 0,
                                app: "Timer".to_owned(),
                                title: title.clone(),
                                body: body.clone(),
                            },
                            6,
                        );
                    }
                    std::thread::spawn(move || controls::send_timer_notification(&title, &body));
                }
                UiAction::SetNotificationsEnabled(en) => {
                    self.notifs.set_enabled(en);
                    let access = self.notifs.access();
                    self.controller.set_notification_access(access);
                    if en
                        && matches!(
                            access,
                            NotificationAccess::PermissionDenied | NotificationAccess::Unavailable
                        )
                    {
                        self.controller.push_incoming_notification(
                            AppNotification {
                                id: 0,
                                app: "Notifications".to_owned(),
                                title: "D-Bus Monitor Restricted".to_owned(),
                                body: "Session bus denied BecomeMonitor".to_owned(),
                            },
                            6,
                        );
                    }
                }
                UiAction::UpdateAutostart(en) => {
                    let _ = autostart::set_enabled(en);
                }
                UiAction::SaveSettings(s) => {
                    let _ = s.save();
                }
                UiAction::RequestHide => {
                    self.controller.visible = false;
                    if let Some(win) = &self.window {
                        win.set_visible(false);
                    }
                }
                UiAction::RequestQuit => {
                    event_loop.exit();
                }
            }
        }
    }

    fn spawn_lyrics_fetch(&self, title: String, artist: String, album: String, duration_ms: u64) {
        let seq = self.lyrics_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let enabled = self.controller.settings.lyrics_enabled;
        let cache_mb = self.controller.settings.lyrics_cache_max_mb;
        let updates = Arc::clone(&self.async_updates);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let snap =
                lyrics::fetch_lyrics(enabled, &title, &artist, &album, duration_ms, cache_mb);
            if let Ok(mut u) = updates.lock() {
                u.lyrics = Some((seq, snap));
            }
            let _ = proxy.send_event(UserEvent::Wake);
        });
    }

    fn spawn_agents_refresh(&self) {
        let enabled = self.controller.settings.agents_enabled;
        let updates = Arc::clone(&self.async_updates);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let snap = superior_core::agents::sample_local_agents(enabled);
            if let Ok(mut u) = updates.lock() {
                u.agents = Some(snap);
            }
            let _ = proxy.send_event(UserEvent::Wake);
        });
    }

    fn handle_tray_commands(&mut self, event_loop: &ActiveEventLoop) {
        for cmd in self.tray.drain_commands() {
            match cmd {
                TrayCommand::ToggleVisible => {
                    self.controller.visible = !self.controller.visible;
                    self.controller.needs_repaint = true;
                    if let Some(win) = &self.window {
                        win.set_visible(self.controller.visible);
                        if self.controller.visible {
                            win.request_redraw();
                        }
                    }
                }
                TrayCommand::ToggleExpand => {
                    if !self.controller.visible {
                        self.controller.visible = true;
                        if let Some(win) = &self.window {
                            win.set_visible(true);
                        }
                    }
                    self.controller.toggle_expand();
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                }
                TrayCommand::Quit => {
                    event_loop.exit();
                }
            }
        }
    }

    fn drain_incoming_notifications(&mut self) {
        self.controller
            .set_notification_access(self.notifs.access());
        for notif in self.notifs.drain_incoming() {
            if self.controller.settings.focus_mode
                || (self.controller.settings.respect_dnd && self.controller.snapshots.dnd.active)
            {
                continue;
            }
            self.controller.push_incoming_notification(notif, 6);
        }
    }

    fn poll_background_if_due(&mut self) {
        self.drain_incoming_notifications();
        let pending_alerts = self.controller.drain_pending_actions();
        if !pending_alerts.is_empty() {
            for act in pending_alerts {
                if let UiAction::NotifyTimerAlert { title, body } = act {
                    if !self.controller.settings.focus_mode
                        && !(self.controller.settings.respect_dnd
                            && self.controller.snapshots.dnd.active)
                    {
                        self.controller.push_incoming_notification(
                            AppNotification {
                                id: 0,
                                app: "Timer".to_owned(),
                                title: title.clone(),
                                body: body.clone(),
                            },
                            6,
                        );
                    }
                    std::thread::spawn(move || controls::send_timer_notification(&title, &body));
                }
            }
        }

        let mut tool_banners: Vec<AppNotification> = Vec::new();
        if let Ok(mut u) = self.async_updates.lock() {
            if let Some(picked) = u.color_pick.take() {
                tool_banners.push(AppNotification {
                    id: 0,
                    app: "Color Picker".to_owned(),
                    title: picked.hex.clone(),
                    body: picked.rgb_css.clone(),
                });
                self.controller.color_pick_preview = Some(picked);
                self.controller.needs_repaint = true;
            }
            if let Some(ocr) = u.ocr_text.take() {
                if !ocr.trim().is_empty() {
                    tool_banners.push(AppNotification {
                        id: 0,
                        app: "OCR".to_owned(),
                        title: "Text Recognized".to_owned(),
                        body: ocr.trim().to_owned(),
                    });
                }
                self.controller.ocr_text = ocr;
                self.controller.needs_repaint = true;
            }
            if let Some(msg) = u.shot_message.take() {
                if !msg.trim().is_empty() {
                    tool_banners.push(AppNotification {
                        id: 0,
                        app: "Screenshot".to_owned(),
                        title: "Capture Complete".to_owned(),
                        body: msg.trim().to_owned(),
                    });
                }
                self.controller.shot_message = msg;
                self.controller.needs_repaint = true;
            }
            if let Some(picked_files) = u.picked_shelf_files.take()
                && !picked_files.is_empty()
            {
                let _ = self.controller.shelf.add(picked_files);
                self.controller
                    .shelf
                    .save_if_enabled(self.controller.settings.shelf_persist);
                self.controller.snapshots.shelf_items = self.controller.shelf.items().to_vec();
                self.controller.needs_repaint = true;
            }
            if let Some(path) = u.shot_shelf_path.take() {
                let _ = self.controller.shelf.add([path]);
                self.controller
                    .shelf
                    .save_if_enabled(self.controller.settings.shelf_persist);
                self.controller.snapshots.shelf_items = self.controller.shelf.items().to_vec();
                self.controller.needs_repaint = true;
            }
            if let Some(tp) = u.switch_tool_page.take() {
                self.controller.tool_page = tp;
                self.controller.needs_repaint = true;
            }
            if let Some(rgb) = u.custom_accent.take() {
                self.controller.settings.theme.accent = rgb;
                self.controller.settings.accent_mode = AccentMode::Theme;
                let _ = self.controller.settings.save();
                self.controller.needs_repaint = true;
            }
            if let Some(res) = u.lookup_result.take() {
                self.controller.lookup_snapshot = res;
                self.controller.needs_repaint = true;
            }
            if let Some(sys_acc) = u.system_accent.take()
                && self.controller.system_accent != sys_acc
            {
                self.controller.system_accent = sys_acc;
                self.controller.needs_repaint = true;
            }
            if let Some(ctrl_snap) = u.controls.take() {
                self.controller.snapshots.controls = ctrl_snap;
                self.controller.needs_repaint = true;
            }
            if let Some(dnd) = u.dnd.take()
                && self.controller.snapshots.dnd != dnd
            {
                self.controller.snapshots.dnd = dnd;
                self.controller.needs_repaint = true;
            }
            if let Some(priv_snap) = u.privacy.take()
                && self.controller.snapshots.privacy != priv_snap
            {
                self.controller.snapshots.privacy = priv_snap;
                self.controller.needs_repaint = true;
            }
            if let Some((seq, lyr)) = u.lyrics.take()
                && seq >= self.last_applied_lyrics_seq
            {
                self.last_applied_lyrics_seq = seq;
                if self.controller.snapshots.lyrics != lyr {
                    self.controller.snapshots.lyrics = lyr;
                    self.controller.lyrics_plain_scroll = 0;
                    self.controller.needs_repaint = true;
                }
            }
            if let Some(ag) = u.agents.take()
                && self.controller.snapshots.agents != ag
            {
                self.controller.snapshots.agents = ag;
                self.controller.needs_repaint = true;
            }
        }
        if !self.controller.settings.focus_mode
            && !(self.controller.settings.respect_dnd && self.controller.snapshots.dnd.active)
        {
            for banner in tool_banners {
                self.controller.push_incoming_notification(banner, 6);
            }
        }

        let now = Instant::now();
        if self.controller.active_tab != self.last_active_tab {
            self.last_active_tab = self.controller.active_tab;
            if self.controller.active_tab == TAB_VOLUME {
                self.last_av_poll = now - Duration::from_secs(5);
                self.last_controls_poll = now - Duration::from_secs(5);
            } else if self.controller.active_tab == TAB_MEDIA {
                self.last_media_poll = now - Duration::from_secs(5);
            } else if self.controller.active_tab == TAB_SYSTEM {
                self.last_sys_poll = now - Duration::from_secs(5);
            }
        }

        let mut media_changed = false;
        if let Ok(g) = self.shared_snaps.lock() {
            if self.controller.snapshots.audio != g.audio {
                self.controller.snapshots.audio = g.audio.clone();
                self.controller.needs_repaint = true;
            }
            if self.controller.snapshots.brightness != g.brightness {
                self.controller.snapshots.brightness = g.brightness.clone();
                self.controller.needs_repaint = true;
            }
            if self.controller.snapshots.weather != g.weather {
                self.controller.snapshots.weather = g.weather.clone();
                self.controller.needs_repaint = true;
            }
            if self.controller.snapshots.media != g.media {
                self.controller.snapshots.media = g.media.clone();
                self.controller.needs_repaint = true;
                media_changed = true;
            }
            if self.controller.snapshots.system != g.system {
                let sys = g.system.clone();
                drop(g);
                self.controller.push_system_sample(&sys);
                self.controller.snapshots.system = sys;
                self.controller.needs_repaint = true;
            }
        }
        if media_changed
            && let Some(UiAction::FetchLyrics {
                title,
                artist,
                album,
                duration_ms,
                ..
            }) = self.controller.sync_lyrics_for_current_track(false)
        {
            self.spawn_lyrics_fetch(title, artist, album, duration_ms);
        }

        let pill_mode = effective_pill_mode(&self.controller.settings);
        let need_media = (!self.controller.expanded && pill_mode.shows_media())
            || (self.controller.expanded && self.controller.active_tab == TAB_MEDIA);
        let media_interval = if self.controller.expanded {
            Duration::from_millis(1200)
        } else {
            Duration::from_secs(2)
        };
        if need_media && now.duration_since(self.last_media_poll) >= media_interval {
            self.last_media_poll = now;
            let snaps = Arc::clone(&self.shared_snaps);
            let pref = self.preferred_media_source.clone();
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let m = media::poll_mpris_snapshot(pref.as_deref());
                let changed = if let Ok(mut g) = snaps.lock() {
                    let diff = g.media != m;
                    g.media = m;
                    diff
                } else {
                    false
                };
                if changed {
                    let _ = proxy.send_event(UserEvent::Wake);
                }
            });
        }

        if self.controller.expanded
            && self.controller.active_tab == TAB_VOLUME
            && now.duration_since(self.last_av_poll) >= Duration::from_millis(1200)
        {
            self.last_av_poll = now;
            let snaps = Arc::clone(&self.shared_snaps);
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let a = audio::poll_audio_snapshot();
                let b = brightness::poll_brightness_snapshot();
                let changed = if let Ok(mut g) = snaps.lock() {
                    let diff = g.audio != a || g.brightness != b;
                    g.audio = a;
                    g.brightness = b;
                    diff
                } else {
                    false
                };
                if changed {
                    let _ = proxy.send_event(UserEvent::Wake);
                }
            });
        }

        if now.duration_since(self.last_controls_poll) >= Duration::from_secs(3) {
            self.last_controls_poll = now;
            let updates = Arc::clone(&self.async_updates);
            let night = self.night_tint_on;
            let poll_ctrl = self.controller.expanded && self.controller.active_tab == TAB_VOLUME;
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let priv_snap = controls::poll_privacy_snapshot();
                let dnd = controls::poll_dnd_status();
                let acc = controls::poll_system_accent();
                let ctrl = if poll_ctrl {
                    Some(controls::poll_controls_snapshot(night))
                } else {
                    None
                };
                let notify = if let Ok(mut u) = updates.lock() {
                    u.privacy = Some(priv_snap);
                    u.dnd = Some(dnd);
                    u.system_accent = Some(acc);
                    if let Some(c) = ctrl {
                        u.controls = Some(c);
                    }
                    true
                } else {
                    false
                };
                if notify {
                    let _ = proxy.send_event(UserEvent::Wake);
                }
            });
        }

        let sys_interval = if (self.controller.expanded && self.controller.active_tab == TAB_SYSTEM)
            || (!self.controller.expanded
                && matches!(
                    pill_mode,
                    CollapsedPillMode::Telemetry | CollapsedPillMode::NetSpeed
                )) {
            Some(Duration::from_secs(1))
        } else if !self.controller.expanded
            && matches!(
                pill_mode,
                CollapsedPillMode::Battery | CollapsedPillMode::ClockMedia
            )
        {
            Some(Duration::from_secs(5))
        } else {
            None
        };
        if let Some(interval) = sys_interval
            && now.duration_since(self.last_sys_poll) >= interval
        {
            self.last_sys_poll = now;
            let snaps = Arc::clone(&self.shared_snaps);
            let sampler = Arc::clone(&self.sys_sampler);
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let s = {
                    let mut guard = sampler.lock().unwrap_or_else(|p| p.into_inner());
                    guard.sample()
                };
                if let Ok(mut g) = snaps.lock() {
                    g.system = s;
                }
                let _ = proxy.send_event(UserEvent::Wake);
            });
        }

        if self.controller.settings.agents_enabled
            && self.controller.expanded
            && self.controller.active_tab == TAB_SYSTEM
            && now.duration_since(self.last_agents_poll) >= Duration::from_secs(5)
        {
            self.last_agents_poll = now;
            self.spawn_agents_refresh();
        }

        if self.controller.settings.weather_enabled
            && now.duration_since(self.last_weather_poll) >= Duration::from_secs(20 * 60)
        {
            self.last_weather_poll = now;
            let enabled = self.controller.settings.weather_enabled;
            let city = self.controller.settings.weather_city.clone();
            let snaps = Arc::clone(&self.shared_snaps);
            let cache = Arc::clone(&self.geo_cache);
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                let w = weather::fetch_weather(&city, enabled, &mut c);
                if let Ok(mut g) = snaps.lock() {
                    g.weather = w;
                }
                let _ = proxy.send_event(UserEvent::Wake);
            });
        }

        if self.controller.settings.clipboard_enabled
            && let Ok(mut cb) = self.clipboard_buf.lock()
            && clipboard::poll_clipboard(&mut cb)
        {
            self.controller.snapshots.clipboard = cb.snapshot();
            self.controller.needs_repaint = true;
        }

        let playing = self.controller.snapshots.media.playback == PlaybackState::Playing;
        let vis_enabled = self.controller.settings.spectrum_style != SpectrumStyle::Off;
        let want_spectrum = playing
            && vis_enabled
            && !self.controller.lookup_open
            && (if self.controller.expanded {
                self.controller.active_tab == TAB_MEDIA
            } else {
                pill_mode == CollapsedPillMode::ClockMedia
            });
        if want_spectrum {
            let phase = self.start_instant.elapsed().as_secs_f32();
            self.controller.snapshots.spectrum = spectrum::compute_spectrum(true, true, phase);
            self.controller.needs_repaint = true;
        } else if self.controller.snapshots.spectrum.active {
            self.controller.snapshots.spectrum = spectrum::compute_spectrum(false, false, 0.0);
            self.controller.needs_repaint = true;
        }
    }

    fn render_now(&mut self) {
        if !self.controller.visible {
            return;
        }
        self.sync_window_geometry();
        let eff_dpi = self.effective_dpi_now();
        if self.controller.needs_repaint || self.cached_ui.is_none() {
            let (uw, uh, rgba) =
                render_ui_foreground_rgba(&mut self.controller, &mut self.atlas, self.dpi);
            self.cached_ui = Some((uw, uh, rgba));
        }
        let elapsed = self.start_instant.elapsed().as_secs_f32();
        let mut params = build_frame_params_for_controller(&self.controller, self.dpi, elapsed);
        if let Some(comp) = &mut self.compositor {
            if let Some((uw, uh, _)) = self.cached_ui
                && comp.surface_size() != (uw, uh)
            {
                comp.resize(uw, uh);
            }
            let (sw, sh) = comp.surface_size();
            if sw > 0 && sh > 0 {
                let scale = eff_dpi as f32 / 96.0;
                params.canvas = [sw as f32, sh as f32, sw as f32, sh as f32];
                let (bw, bh) = self.controller.current_dims();
                params.body = [
                    SHADOW_PAD as f32 * scale,
                    SHADOW_PAD as f32 * scale,
                    bw as f32 * scale,
                    bh as f32 * scale,
                ];
            }
            let ui_ref = self
                .cached_ui
                .as_ref()
                .map(|(w, h, b)| (b.as_slice(), *w, *h));
            let _ = comp.render_frame(params, ui_ref);
        }
    }
}

impl ApplicationHandler<UserEvent> for AppState {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (bw, bh) = self.controller.target_dims();
        let total_w = bw + SHADOW_PAD * 2;
        let total_h = bh + SHADOW_PAD * 2;
        let attrs = WindowAttributes::default()
            .with_title("SuperiorIsland")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(LogicalPosition::new(400.0, 10.0))
            .with_inner_size(LogicalSize::new(total_w as f64, total_h as f64))
            .with_name("superior-island", "SuperiorIsland")
            .with_x11_window_type(vec![XWindowType::Utility]);
        match event_loop.create_window(attrs) {
            Ok(win) => {
                let win = Arc::new(win);
                let px_w = win.inner_size().width.max(1);
                let px_h = win.inner_size().height.max(1);
                self.compositor = WgpuCompositor::try_create(Arc::clone(&win), px_w, px_h).ok();
                self.window = Some(win);
                self.sync_window_geometry();
                self.render_now();
            }
            Err(e) => {
                eprintln!("Could not create SuperiorIsland Linux window: {e}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RevealWindow => {
                self.controller.visible = true;
                self.controller.needs_repaint = true;
                if let Some(win) = &self.window {
                    win.set_visible(true);
                    win.request_redraw();
                }
            }
            UserEvent::IncomingNotification => {
                self.drain_incoming_notifications();
                if self.controller.visible
                    && let Some(win) = &self.window
                {
                    win.request_redraw();
                }
            }
            UserEvent::TrayEvent => {
                self.handle_tray_commands(event_loop);
            }
            UserEvent::Wake => {
                self.handle_tray_commands(event_loop);
                self.poll_background_if_due();
                if self.controller.visible
                    && self.controller.needs_repaint
                    && let Some(win) = &self.window
                {
                    win.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                if let Some(comp) = &mut self.compositor {
                    comp.resize(new_size.width.max(1), new_size.height.max(1));
                }
                self.controller.needs_repaint = true;
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.dpi = (scale_factor * 96.0).round().max(96.0) as u32;
                self.last_dims_px = (0, 0);
                self.controller.needs_repaint = true;
                self.sync_window_geometry();
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                if let Some(win) = &self.window
                    && let Ok(outer) = win.outer_position()
                {
                    self.last_global_cursor = Some((
                        outer.x + position.x.round() as i32,
                        outer.y + position.y.round() as i32,
                    ));
                }
                let eff_scale = self.effective_dpi_now().max(72) as f64 / 96.0;
                let x_dip = ((position.x / eff_scale).round() as i32) - SHADOW_PAD;
                let y_dip = ((position.y / eff_scale).round() as i32) - SHADOW_PAD;
                let (bw, bh) = self.controller.current_dims();
                if x_dip >= 0 && x_dip < bw && y_dip >= 0 && y_dip < bh {
                    self.cursor_dip = Some((x_dip, y_dip));
                    self.controller.on_hover_move(Some((x_dip, y_dip)));
                } else {
                    self.cursor_dip = None;
                    self.controller.on_hover_leave();
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor_dip = None;
                self.controller.on_hover_leave();
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                if let Some((x, y)) = self.cursor_dip {
                    let acts = self.controller.on_click(x, y);
                    self.dispatch_actions(acts, event_loop);
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                }
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                if self.controller.expanded {
                    self.controller.pinned = false;
                    self.controller.lookup_open = false;
                    self.controller.set_expanded(false);
                } else {
                    self.controller.visible = false;
                    if let Some(win) = &self.window {
                        win.set_visible(false);
                    }
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y.round() as i32,
                    MouseScrollDelta::PixelDelta(p) => (p.y / 24.0).round() as i32,
                };
                if lines != 0
                    && self.controller.on_scroll(lines)
                    && let Some(win) = &self.window
                {
                    win.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                if self.controller.shelf.add([path]) > 0 {
                    self.controller
                        .shelf
                        .save_if_enabled(self.controller.settings.shelf_persist);
                    self.controller.snapshots.shelf_items = self.controller.shelf.items().to_vec();
                    self.controller.needs_repaint = true;
                    if let Some(win) = &self.window {
                        win.request_redraw();
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let ctrl_alt = self.modifiers.control_key() && self.modifiers.alt_key();
                if ctrl_alt
                    && let Key::Character(ref c) = event.logical_key
                    && c.eq_ignore_ascii_case("d")
                {
                    self.controller.visible = !self.controller.visible;
                    if let Some(win) = &self.window {
                        win.set_visible(self.controller.visible);
                    }
                } else if ctrl_alt && matches!(event.logical_key, Key::Named(NamedKey::Space)) {
                    self.controller.toggle_lookup();
                } else if ctrl_alt
                    && let Key::Character(ref c) = event.logical_key
                    && c.eq_ignore_ascii_case("g")
                {
                    let next = if self.controller.settings.pill_mode == CollapsedPillMode::Telemetry
                    {
                        CollapsedPillMode::ClockMedia
                    } else {
                        CollapsedPillMode::Telemetry
                    };
                    self.controller.settings.pill_mode = next;
                    self.controller.settings.game_overlay_enabled =
                        next == CollapsedPillMode::Telemetry;
                    let _ = self.controller.settings.save();
                    self.controller.needs_repaint = true;
                } else if ctrl_alt
                    && let Key::Character(ref c) = event.logical_key
                    && c.eq_ignore_ascii_case("m")
                {
                    self.dispatch_actions(
                        vec![UiAction::Audio(
                            superior_core::models::AudioAction::ToggleMicMute,
                        )],
                        event_loop,
                    );
                } else if self.controller.has_text_input_focus() {
                    match event.logical_key {
                        Key::Named(NamedKey::Escape) => {
                            self.controller.on_text_escape();
                        }
                        Key::Named(NamedKey::Backspace) => {
                            self.controller.on_text_backspace();
                        }
                        Key::Named(NamedKey::Enter) => {
                            let acts = self.controller.on_text_enter();
                            self.dispatch_actions(acts, event_loop);
                        }
                        _ => {
                            if let Some(text) = event.text {
                                for ch in text.chars() {
                                    self.controller.on_text_char(ch);
                                }
                            }
                        }
                    }
                } else if self.controller.expanded {
                    match event.logical_key {
                        Key::Named(NamedKey::Tab | NamedKey::ArrowRight) => {
                            self.controller.cycle_tab(1);
                        }
                        Key::Named(NamedKey::ArrowLeft) => {
                            self.controller.cycle_tab(-1);
                        }
                        Key::Named(NamedKey::Escape) => {
                            self.controller.pinned = false;
                            self.controller.set_expanded(false);
                        }
                        Key::Named(NamedKey::Space) => {
                            self.dispatch_actions(
                                vec![UiAction::MediaTransport(
                                    superior_core::models::TransportAction::TogglePlayback,
                                )],
                                event_loop,
                            );
                        }
                        Key::Character(ref ch) if ch == "/" => {
                            self.controller.toggle_lookup();
                        }
                        Key::Character(ref ch)
                            if ch.len() == 1 && matches!(ch.as_bytes()[0], b'1'..=b'9') =>
                        {
                            let idx = (ch.as_bytes()[0] - b'1') as u32;
                            self.controller.set_active_tab(idx);
                        }
                        _ => {}
                    }
                }
                if let Some(win) = &self.window {
                    win.request_redraw();
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_now();
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.handle_tray_commands(event_loop);
        if !self.controller.visible {
            self.drain_incoming_notifications();
            if self.controller.water_reminder.is_running() || !self.controller.tasks_load_error {
                let _ = self.controller.step_animation(0.0);
                for act in self.controller.drain_pending_actions() {
                    if let UiAction::NotifyTimerAlert { title, body } = act {
                        std::thread::spawn(move || {
                            controls::send_timer_notification(&title, &body)
                        });
                    }
                }
                let wait_ms =
                    (superior_core::calendar::ms_until_next_minute_now() as u64).min(15_000);
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_millis(wait_ms.max(500)),
                ));
            } else {
                event_loop.set_control_flow(ControlFlow::Wait);
            }
            return;
        }
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last_step).as_secs_f32();
        self.last_step = now;
        let animating = self.controller.step_animation(dt.clamp(0.001, 0.05));
        self.poll_background_if_due();

        let mode = self.controller.frame_drive_mode();
        if (animating || mode == FrameDriveMode::Drive || self.controller.needs_repaint)
            && let Some(win) = &self.window
        {
            win.request_redraw();
        }

        match mode {
            FrameDriveMode::Drive => {
                let fps = self.controller.effective_drive_target_fps().clamp(15, 120);
                let frame_ms = (1000 / fps as u64).max(8);
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    now + Duration::from_millis(frame_ms),
                ));
            }
            FrameDriveMode::Heartbeat => {
                event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_secs(1)));
            }
            FrameDriveMode::Stopped => {
                let wait_ms = superior_core::calendar::ms_until_next_minute_now() as u64;
                event_loop.set_control_flow(ControlFlow::WaitUntil(
                    now + Duration::from_millis(wait_ms.max(250)),
                ));
            }
        }
    }
}

pub fn run() {
    superior_core::panic_log::install_panic_hook();
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("Could not start Linux display loop: {e}");
            return;
        }
    };
    let proxy = event_loop.create_proxy();
    let reveal_proxy = proxy.clone();
    let Some(_instance_guard) = instance::acquire_or_signal_existing(move || {
        let _ = reveal_proxy.send_event(UserEvent::RevealWindow);
    }) else {
        return;
    };

    let (settings, migrated) = Settings::load_with_migration();
    if migrated {
        let _ = settings.save();
    }
    let mut app = AppState::new(settings, proxy);
    let _ = event_loop.run_app(&mut app);
}
