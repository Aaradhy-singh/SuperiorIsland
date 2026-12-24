use crate::audio;
use crate::autostart;
use crate::brightness;
use crate::clipboard::{self, ClipboardBuffer};
use crate::instance;
use crate::launcher;
use crate::media;
use crate::system::MacSystemSampler;
use crate::weather;
use objc2_app_kit::{NSColor, NSScreen, NSView, NSWindowCollectionBehavior};
use objc2_foundation::MainThreadMarker;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use superior_core::controller::{IslandController, UiAction};
use superior_core::layout::{FrameDriveMode, SHADOW_PAD, TAB_MEDIA, TAB_SYSTEM, scale_for_dpi};
use superior_core::models::ExpandedSnapshots;
use superior_core::settings::{EdgePosition, Settings};
use superior_core::weather::GeoCache;
use superior_wgpu::{
    SkiaFontAtlas, WgpuCompositor, build_frame_params_for_controller, render_ui_foreground_rgba,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

#[derive(Clone, Copy, Debug)]
enum UserEvent {
    RevealWindow,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct MacScreenLayout {
    pub(crate) mon_x: i32,
    pub(crate) mon_y: i32,
    pub(crate) mon_w: i32,
    pub(crate) mon_h: i32,
    pub(crate) menu_bar_px: i32,
    pub(crate) win_w: i32,
    pub(crate) win_h: i32,
    pub(crate) pad: i32,
    pub(crate) gap: i32,
    pub(crate) edge: EdgePosition,
}

pub(crate) fn compute_overlay_origin(layout: MacScreenLayout) -> (i32, i32) {
    crate::compute_macos_overlay_origin(
        (layout.mon_x, layout.mon_y),
        (layout.mon_w, layout.mon_h),
        layout.menu_bar_px,
        (layout.win_w, layout.win_h),
        layout.pad,
        layout.gap,
        layout.edge,
    )
}

fn current_menu_bar_height_dip() -> i32 {
    let Some(mtm) = MainThreadMarker::new() else {
        return 26;
    };
    let Some(screen) = NSScreen::mainScreen(mtm) else {
        return 26;
    };
    let frame = screen.frame();
    let vis = screen.visibleFrame();
    let inset =
        (frame.size.height - (vis.origin.y - frame.origin.y + vis.size.height)).round() as i32;
    inset.clamp(0, 64)
}

fn configure_macos_overlay_window(win: &Window) {
    if let Ok(wh) = win.window_handle()
        && let RawWindowHandle::AppKit(handle) = wh.as_raw()
    {
        unsafe {
            let ns_view: &NSView = handle.ns_view.cast().as_ref();
            if let Some(ns_win) = ns_view.window() {
                ns_win.setLevel(25); // NSStatusWindowLevel: clears standard chrome cleanly
                ns_win.setOpaque(false);
                ns_win.setHasShadow(false);
                ns_win.setBackgroundColor(Some(&NSColor::clearColor()));
                ns_win.setCollectionBehavior(
                    NSWindowCollectionBehavior::CanJoinAllSpaces
                        | NSWindowCollectionBehavior::FullScreenAuxiliary
                        | NSWindowCollectionBehavior::Stationary,
                );
            }
        }
    }
}

struct MacAppState {
    window: Option<Arc<Window>>,
    compositor: Option<WgpuCompositor>,
    atlas: SkiaFontAtlas,
    controller: IslandController,
    start_instant: Instant,
    last_step: Instant,
    last_provider_poll: Instant,
    last_weather_poll: Instant,
    last_sys_poll: Instant,
    modifiers: ModifiersState,
    cursor_dip: Option<(i32, i32)>,
    dpi: u32,
    shared_snaps: Arc<Mutex<ExpandedSnapshots>>,
    clipboard_buf: Arc<Mutex<ClipboardBuffer>>,
    clip_change_count: isize,
    geo_cache: Arc<Mutex<Option<GeoCache>>>,
    cached_ui: Option<(u32, u32, Vec<u8>)>,
    last_dims_dip: (i32, i32),
}

impl MacAppState {
    fn new(settings: Settings) -> Self {
        let targets = launcher::scan_macos_applications();
        let auto = autostart::is_enabled();
        let mut clip_buf = ClipboardBuffer::default();
        clip_buf.set_enabled(settings.clipboard_enabled);
        clip_buf.set_images_enabled(settings.clipboard_images_enabled);
        let controller = IslandController::new(settings, targets, auto);
        let now = Instant::now();
        Self {
            window: None,
            compositor: None,
            atlas: SkiaFontAtlas::new(),
            controller,
            start_instant: now,
            last_step: now,
            last_provider_poll: now - Duration::from_secs(5),
            last_weather_poll: now - Duration::from_secs(1800),
            last_sys_poll: now - Duration::from_secs(2),
            modifiers: ModifiersState::empty(),
            cursor_dip: None,
            dpi: 192, // Retina default scaled dynamically per monitor
            shared_snaps: Arc::new(Mutex::new(ExpandedSnapshots::default())),
            clipboard_buf: Arc::new(Mutex::new(clip_buf)),
            clip_change_count: -1,
            geo_cache: Arc::new(Mutex::new(None)),
            cached_ui: None,
            last_dims_dip: (0, 0),
        }
    }

    fn sync_window_geometry(&mut self) {
        let Some(win) = &self.window else {
            return;
        };
        let (body_w, body_h) = self.controller.current_dims();
        let total_w = body_w + SHADOW_PAD * 2;
        let total_h = body_h + SHADOW_PAD * 2;
        if self.last_dims_dip != (total_w, total_h) {
            self.last_dims_dip = (total_w, total_h);
            let _ = win.request_inner_size(LogicalSize::new(total_w as f64, total_h as f64));
            if let Some(mon) = win.current_monitor().or_else(|| win.primary_monitor()) {
                let scale = mon.scale_factor();
                self.dpi = (scale * 96.0).round().max(96.0) as u32;
                let mon_pos = mon.position();
                let mon_size = mon.size();
                let win_w_px = scale_for_dpi(total_w, self.dpi);
                let win_h_px = scale_for_dpi(total_h, self.dpi);
                let pad_px = scale_for_dpi(SHADOW_PAD, self.dpi);
                let gap_px =
                    scale_for_dpi(self.controller.settings.effective_top_gap_dip(), self.dpi);
                let menu_bar_px = scale_for_dpi(current_menu_bar_height_dip(), self.dpi);
                let (x, y) = compute_overlay_origin(MacScreenLayout {
                    mon_x: mon_pos.x,
                    mon_y: mon_pos.y,
                    mon_w: mon_size.width as i32,
                    mon_h: mon_size.height as i32,
                    menu_bar_px,
                    win_w: win_w_px,
                    win_h: win_h_px,
                    pad: pad_px,
                    gap: gap_px,
                    edge: self.controller.settings.edge,
                });
                win.set_outer_position(PhysicalPosition::new(x, y));
            }
            if let Some(comp) = &mut self.compositor {
                let px_w = scale_for_dpi(total_w, self.dpi).max(1) as u32;
                let px_h = scale_for_dpi(total_h, self.dpi).max(1) as u32;
                comp.resize(px_w, px_h);
            }
            self.controller.needs_repaint = true;
        }
    }

    fn dispatch_actions(&mut self, actions: Vec<UiAction>, event_loop: &ActiveEventLoop) {
        for act in actions {
            match act {
                UiAction::MediaTransport(t) => {
                    let src = self.controller.snapshots.media.source_id.clone();
                    std::thread::spawn(move || media::send_macos_transport(&src, t));
                }
                UiAction::Audio(a) => {
                    let snaps = Arc::clone(&self.shared_snaps);
                    std::thread::spawn(move || {
                        audio::apply_macos_audio_action(a);
                        let updated = audio::poll_macos_audio();
                        if let Ok(mut g) = snaps.lock() {
                            g.audio = updated;
                        }
                    });
                }
                UiAction::Brightness(b) => {
                    let snaps = Arc::clone(&self.shared_snaps);
                    std::thread::spawn(move || {
                        brightness::apply_macos_brightness_action(b);
                        let updated = brightness::poll_macos_brightness();
                        if let Ok(mut g) = snaps.lock() {
                            g.brightness = updated;
                        }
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
                    std::thread::spawn(move || {
                        let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                        let w = weather::fetch_weather(&city, enabled, &mut c);
                        if let Ok(mut g) = snaps.lock() {
                            g.weather = w;
                        }
                    });
                }
                UiAction::RefreshWeather => {
                    let enabled = self.controller.settings.weather_enabled;
                    let city = self.controller.settings.weather_city.clone();
                    let snaps = Arc::clone(&self.shared_snaps);
                    let cache = Arc::clone(&self.geo_cache);
                    std::thread::spawn(move || {
                        let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                        let w = weather::fetch_weather(&city, enabled, &mut c);
                        if let Ok(mut g) = snaps.lock() {
                            g.weather = w;
                        }
                    });
                }
                UiAction::PickShelfFile => {
                    let picked = launcher::pick_shelf_files();
                    if !picked.is_empty() {
                        let _ = self.controller.shelf.add(picked);
                        self.controller
                            .shelf
                            .save_if_enabled(self.controller.settings.shelf_persist);
                        self.controller.snapshots.shelf_items =
                            self.controller.shelf.items().to_vec();
                        self.controller.needs_repaint = true;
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
                _ => {}
            }
        }
    }

    fn poll_background_if_due(&mut self) {
        let now = Instant::now();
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
            }
            if self.controller.snapshots.system != g.system {
                let sys = g.system.clone();
                drop(g);
                self.controller.push_system_sample(&sys);
                self.controller.snapshots.system = sys;
                self.controller.needs_repaint = true;
            }
        }

        let need_media = !self.controller.expanded || self.controller.active_tab == TAB_MEDIA;
        if need_media && now.duration_since(self.last_provider_poll) >= Duration::from_millis(1200)
        {
            self.last_provider_poll = now;
            let snaps = Arc::clone(&self.shared_snaps);
            let expand = self.controller.expanded;
            let active_tab = self.controller.active_tab;
            std::thread::spawn(move || {
                let m = media::poll_macos_media(None);
                let (a, b) = if expand && active_tab == superior_core::layout::TAB_VOLUME {
                    (
                        Some(audio::poll_macos_audio()),
                        Some(brightness::poll_macos_brightness()),
                    )
                } else {
                    (None, None)
                };
                if let Ok(mut g) = snaps.lock() {
                    g.media = m;
                    if let Some(a) = a {
                        g.audio = a;
                    }
                    if let Some(b) = b {
                        g.brightness = b;
                    }
                }
            });
        }

        if (self.controller.expanded && self.controller.active_tab == TAB_SYSTEM)
            && now.duration_since(self.last_sys_poll) >= Duration::from_secs(1)
        {
            self.last_sys_poll = now;
            let snaps = Arc::clone(&self.shared_snaps);
            std::thread::spawn(move || {
                let mut sampler = MacSystemSampler::new();
                let s = sampler.sample();
                if let Ok(mut g) = snaps.lock() {
                    g.system = s;
                }
            });
        }

        if self.controller.settings.weather_enabled
            && now.duration_since(self.last_weather_poll) >= Duration::from_secs(20 * 60)
        {
            self.last_weather_poll = now;
            let enabled = self.controller.settings.weather_enabled;
            let city = self.controller.settings.weather_city.clone();
            let snaps = Arc::clone(&self.shared_snaps);
            let cache = Arc::clone(&self.geo_cache);
            std::thread::spawn(move || {
                let mut c = cache.lock().unwrap_or_else(|p| p.into_inner());
                let w = weather::fetch_weather(&city, enabled, &mut c);
                if let Ok(mut g) = snaps.lock() {
                    g.weather = w;
                }
            });
        }

        if self.controller.settings.clipboard_enabled
            && let Ok(mut cb) = self.clipboard_buf.lock()
            && clipboard::poll_clipboard_text(&mut cb, &mut self.clip_change_count)
        {
            self.controller.snapshots.clipboard = cb.snapshot();
            self.controller.needs_repaint = true;
        }
    }

    fn render_now(&mut self) {
        self.sync_window_geometry();
        if self.controller.needs_repaint || self.cached_ui.is_none() {
            let (uw, uh, rgba) =
                render_ui_foreground_rgba(&mut self.controller, &mut self.atlas, self.dpi);
            self.cached_ui = Some((uw, uh, rgba));
        }
        let elapsed = self.start_instant.elapsed().as_secs_f32();
        let params = build_frame_params_for_controller(&self.controller, self.dpi, elapsed);
        if let Some(comp) = &mut self.compositor {
            let ui_ref = self
                .cached_ui
                .as_ref()
                .map(|(w, h, b)| (b.as_slice(), *w, *h));
            let _ = comp.render_frame(params, ui_ref);
        }
    }
}

impl ApplicationHandler<UserEvent> for MacAppState {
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
            .with_position(LogicalPosition::new(400.0, 32.0))
            .with_inner_size(LogicalSize::new(total_w as f64, total_h as f64));
        match event_loop.create_window(attrs) {
            Ok(win) => {
                configure_macos_overlay_window(&win);
                let win = Arc::new(win);
                let px_w = win.inner_size().width.max(1);
                let px_h = win.inner_size().height.max(1);
                self.compositor = WgpuCompositor::try_create(Arc::clone(&win), px_w, px_h).ok();
                self.window = Some(win);
                self.sync_window_geometry();
                self.render_now();
            }
            Err(e) => {
                eprintln!("Could not create SuperiorIsland macOS window: {e}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::RevealWindow => {
                self.controller.visible = true;
                if let Some(win) = &self.window {
                    win.set_visible(true);
                    win.request_redraw();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::ModifiersChanged(mods) => {
                self.modifiers = mods.state();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.dpi.max(96) as f64 / 96.0;
                let x_dip = ((position.x / scale).round() as i32) - SHADOW_PAD;
                let y_dip = ((position.y / scale).round() as i32) - SHADOW_PAD;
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
                let cmd_or_ctrl = self.modifiers.super_key()
                    || (self.modifiers.control_key() && self.modifiers.alt_key());
                if cmd_or_ctrl
                    && let Key::Character(ref c) = event.logical_key
                    && c.eq_ignore_ascii_case("d")
                {
                    self.controller.visible = !self.controller.visible;
                    if let Some(win) = &self.window {
                        win.set_visible(self.controller.visible);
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
                event_loop
                    .set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(16)));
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
            eprintln!("Could not start macOS Cocoa loop: {e}");
            return;
        }
    };
    let proxy = event_loop.create_proxy();
    let Some(_instance_guard) = instance::acquire_or_signal_existing(move || {
        let _ = proxy.send_event(UserEvent::RevealWindow);
    }) else {
        return;
    };

    let (settings, migrated) = Settings::load_with_migration();
    if migrated {
        let _ = settings.save();
    }
    let mut app = MacAppState::new(settings);
    let _ = event_loop.run_app(&mut app);
}
