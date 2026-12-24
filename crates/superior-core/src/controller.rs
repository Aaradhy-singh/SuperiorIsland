use crate::calendar;
use crate::layout::*;
use crate::lookup::{LocalCommandOutcome, try_local_command};
use crate::models::{
    AppNotification, AudioAction, BrightnessAction, ControlsAction, ExpandedSnapshots,
    LaunchTarget, LookupSnapshot, LookupStatus, NotificationAccess, PlaybackState, SystemSnapshot,
    TransportAction,
};
use crate::painter::{ColorPickPreview, PaintState, paint_layered};
use crate::settings::{AccentMode, CollapsedPillMode, SCALE_PRESETS, Settings, next_top_gap_dip};
use crate::shelf::FileShelf;
use crate::surface::Canvas2d;
use crate::theme::Theme;
use crate::timer::{CountdownTimer, FocusPhase, PomodoroTimer, Stopwatch};
use std::collections::VecDeque;
use std::time::Instant;

const SPARK_HISTORY_LEN: usize = 24;

#[derive(Clone, Debug)]
pub enum UiAction {
    MediaTransport(TransportAction),
    MediaSeek(u64),
    MediaSelectSource(Option<String>),
    Audio(AudioAction),
    Brightness(BrightnessAction),
    Controls(ControlsAction),
    ToggleClipboardCapture(bool),
    ToggleClipboardImages(bool),
    ClipboardCopyText(usize),
    ClipboardCopyPinned(usize),
    ClipboardPinText(usize),
    ClipboardUnpinText(usize),
    ClipboardDeleteText(usize),
    ClipboardCopyImage(usize),
    ClipboardDeleteImage(usize),
    ClipboardClear,
    ClipboardCopyString(String),
    ConfigureWeather { enabled: bool, city: String },
    RefreshWeather,
    PickShelfFile,
    PasteIntoShelf,
    OpenShelfItem(usize),
    SaveShelf(FileShelf),
    ColorPickerCapture,
    ScreenshotCapture,
    OcrCapture,
    LockWorkstation,
    PickCustomAccent,
    QuickLookupQuery(String),
    LaunchTarget(String),
    NotifyTimerAlert { title: String, body: String },
    SetNotificationsEnabled(bool),
    UpdateAutostart(bool),
    SaveSettings(Settings),
    RequestHide,
    RequestQuit,
}

pub struct IslandController {
    pub settings: Settings,
    pub snapshots: ExpandedSnapshots,
    pub expanded: bool,
    pub pinned: bool,
    pub visible: bool,
    pub active_tab: u32,
    pub style_page: u32,
    pub style_theme_scroll_px: i32,
    pub timer_mode: u32,
    pub tool_page: u32,
    pub calendar_offset_months: i32,
    pub shelf_app_picker_open: bool,
    pub shelf_app_scroll: i32,
    pub qr_use_custom: bool,
    pub slim_maximized: bool,
    pub hover_pos: Option<(i32, i32)>,
    pub pointer_over_island: bool,
    pub rig: SpringRig,
    pub countdown: CountdownTimer,
    pub stopwatch: Stopwatch,
    pub pomodoro: PomodoroTimer,
    pub shelf: FileShelf,
    pub launch_targets: Vec<LaunchTarget>,
    pub spark_cpu: VecDeque<u8>,
    pub spark_gpu: VecDeque<u8>,
    pub spark_net: VecDeque<u8>,
    pub system_accent: Option<u32>,
    pub autostart_enabled: bool,
    pub color_pick_preview: Option<ColorPickPreview>,
    pub ocr_text: String,
    pub shot_message: String,
    pub lookup_open: bool,
    pub lookup_query: String,
    pub lookup_snapshot: LookupSnapshot,
    pub pending_actions: Vec<UiAction>,
    last_clock_minute: u16,
    last_timer_second: u64,
    pub active_banner_deadline: Option<Instant>,
    pub frames_presented: u64,
    pub needs_repaint: bool,
    pub anim_active: bool,
}

impl IslandController {
    pub fn new(
        settings: Settings,
        launch_targets: Vec<LaunchTarget>,
        autostart_enabled: bool,
    ) -> Self {
        let shelf = FileShelf::load_persisted(settings.shelf_persist);
        let snapshots = ExpandedSnapshots {
            shelf_items: shelf.items().to_vec(),
            ..Default::default()
        };
        let mut ctrl = Self {
            settings,
            snapshots,
            expanded: false,
            pinned: false,
            visible: true,
            active_tab: TAB_MEDIA,
            style_page: STYLE_PAGE_COLORS,
            style_theme_scroll_px: 0,
            timer_mode: TIMER_MODE_COUNTDOWN,
            tool_page: TOOL_COLOR,
            calendar_offset_months: 0,
            shelf_app_picker_open: false,
            shelf_app_scroll: 0,
            qr_use_custom: false,
            slim_maximized: false,
            hover_pos: None,
            pointer_over_island: false,
            rig: SpringRig::default(),
            countdown: CountdownTimer::default(),
            stopwatch: Stopwatch::default(),
            pomodoro: PomodoroTimer::default(),
            shelf,
            launch_targets,
            spark_cpu: VecDeque::from(vec![8; 6]),
            spark_gpu: VecDeque::from(vec![4; 6]),
            spark_net: VecDeque::from(vec![4; 6]),
            system_accent: None,
            autostart_enabled,
            color_pick_preview: None,
            ocr_text: String::new(),
            shot_message: String::new(),
            lookup_open: false,
            lookup_query: String::new(),
            lookup_snapshot: LookupSnapshot::default(),
            pending_actions: Vec::new(),
            last_clock_minute: u16::MAX,
            last_timer_second: u64::MAX,
            active_banner_deadline: None,
            frames_presented: 0,
            needs_repaint: true,
            anim_active: false,
        };
        let (cw, ch) = ctrl.collapsed_dims();
        ctrl.rig.width.snap(cw as f32);
        ctrl.rig.height.snap(ch as f32);
        ctrl
    }

    pub fn collapsed_dims(&self) -> (i32, i32) {
        active_collapsed_dims_from_snaps(&self.settings, &self.snapshots, self.slim_maximized)
    }

    pub fn target_dims(&self) -> (i32, i32) {
        if self.expanded {
            (EXPANDED_WIDTH, EXPANDED_HEIGHT)
        } else {
            self.collapsed_dims()
        }
    }

    pub fn current_dims(&self) -> (i32, i32) {
        if self.rig.has_active_transition() || self.anim_active {
            (
                self.rig
                    .width
                    .value
                    .round()
                    .clamp(120.0, EXPANDED_WIDTH as f32) as i32,
                self.rig
                    .height
                    .value
                    .round()
                    .clamp(26.0, EXPANDED_HEIGHT as f32) as i32,
            )
        } else {
            self.target_dims()
        }
    }

    pub fn frame_drive_mode(&self) -> FrameDriveMode {
        let th = effective_theme(&self.settings, &self.snapshots.media, self.system_accent);
        let inputs = FrameDriveInputs {
            anim_active: self.anim_active,
            reduced_motion: self.settings.reduced_motion,
            shader_animated: th.effect.is_animated(),
            expanded: self.expanded,
            spectrum_ready: self.snapshots.spectrum.active,
            media_playing: self.snapshots.media.playback == PlaybackState::Playing,
            spectrum_enabled: self.settings.spectrum_style != crate::settings::SpectrumStyle::Off,
            on_media_tab: self.active_tab == TAB_MEDIA,
            pill_shows_media: effective_pill_mode(&self.settings) == CollapsedPillMode::ClockMedia,
            lookup_open: self.lookup_open,
            pointer_over_island: self.pointer_over_island,
            hover_glow_settling: self.rig.has_hover_glow_settling(),
            transition_running: self.rig.has_active_transition(),
            animated_background: self.settings.animated_background,
        };
        let mode = decide_frame_drive(inputs);
        let any_timer_running = self.countdown.is_running()
            || self.stopwatch.is_running()
            || self.pomodoro.is_running()
            || self.active_banner_deadline.is_some();
        if mode == FrameDriveMode::Stopped && any_timer_running {
            FrameDriveMode::Heartbeat
        } else {
            mode
        }
    }

    pub fn set_notification_access(&mut self, access: NotificationAccess) {
        if self.snapshots.notifications.access != access {
            self.snapshots.notifications.access = access;
            self.needs_repaint = true;
        }
    }

    pub fn push_incoming_notification(&mut self, notif: AppNotification, duration_secs: u64) {
        if notif.id != 0 {
            self.snapshots
                .notifications
                .items
                .retain(|n| n.id != notif.id);
        }
        self.snapshots.notifications.items.insert(0, notif.clone());
        self.snapshots.notifications.items.truncate(16);
        self.snapshots.notifications.active_banner = Some(notif);
        self.active_banner_deadline =
            Some(Instant::now() + std::time::Duration::from_secs(duration_secs.max(1)));
        self.retarget_collapsed_dimensions();
        self.needs_repaint = true;
    }

    pub fn dismiss_active_banner(&mut self) {
        let had_banner = self.snapshots.notifications.active_banner.take().is_some();
        let had_deadline = self.active_banner_deadline.take().is_some();
        if had_banner || had_deadline {
            self.retarget_collapsed_dimensions();
            self.needs_repaint = true;
        }
    }

    fn retarget_collapsed_dimensions(&mut self) {
        if self.expanded {
            return;
        }
        let (tw, th) = self.target_dims();
        if self.settings.reduced_motion {
            self.rig.width.snap(tw as f32);
            self.rig.height.snap(th as f32);
            self.anim_active = false;
        } else {
            self.rig.width.set_target(tw as f32);
            self.rig.height.set_target(th as f32);
            self.anim_active = true;
        }
    }

    pub fn push_system_sample(&mut self, sys: &SystemSnapshot) {
        Self::push_spark(&mut self.spark_cpu, sys.cpu_percent.unwrap_or(0).min(100));
        Self::push_spark(&mut self.spark_gpu, sys.gpu_percent.unwrap_or(0).min(100));
        let net_kbps = sys
            .download_bytes_per_second
            .unwrap_or(0)
            .saturating_add(sys.upload_bytes_per_second.unwrap_or(0))
            / 1024;
        let scaled = ((net_kbps as f32 / 10.0).min(100.0)).round() as u8;
        Self::push_spark(&mut self.spark_net, scaled.max(3));
    }

    fn push_spark(slot: &mut VecDeque<u8>, value: u8) {
        if slot.len() >= SPARK_HISTORY_LEN {
            slot.pop_front();
        }
        slot.push_back(value);
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        if self.expanded == expanded {
            return;
        }
        self.expanded = expanded;
        self.anim_active = true;
        self.needs_repaint = true;
        if self.settings.reduced_motion {
            let (tw, th) = self.target_dims();
            self.rig.width.snap(tw as f32);
            self.rig.height.snap(th as f32);
            self.rig.expand_mix.snap(if expanded { 1.0 } else { 0.0 });
            self.anim_active = false;
        } else {
            let (tw, th) = self.target_dims();
            self.rig.width.set_target(tw as f32);
            self.rig.height.set_target(th as f32);
            self.rig
                .expand_mix
                .set_target(if expanded { 1.0 } else { 0.0 });
        }
    }

    pub fn toggle_expand(&mut self) {
        let next = !self.expanded;
        if !next {
            self.pinned = false;
        }
        self.set_expanded(next);
    }

    pub fn set_active_tab(&mut self, tab: u32) {
        let clamped = tab.min((TAB_COUNT - 1) as u32);
        let prev = self.active_tab;
        self.active_tab = clamped;
        self.needs_repaint = true;
        if self.settings.reduced_motion {
            self.rig.tab_pill_slot.snap(clamped as f32 * 100.0);
            self.rig.tab_slide_px.snap(0.0);
        } else {
            self.rig.tab_pill_slot.set_target(clamped as f32 * 100.0);
            let dir = if clamped >= prev { 1.0 } else { -1.0 };
            self.rig.tab_slide_px.snap(dir * 26.0);
            self.rig.tab_slide_px.set_target(0.0);
            self.anim_active = true;
        }
    }

    pub fn cycle_tab(&mut self, delta: i32) {
        let cur = self.active_tab as i32;
        let next = (cur + delta).rem_euclid(TAB_COUNT) as u32;
        self.set_active_tab(next);
    }

    pub fn on_hover_move(&mut self, pos: Option<(i32, i32)>) {
        if self.hover_pos != pos {
            self.hover_pos = pos;
            self.needs_repaint = true;
        }
        let over = pos.is_some();
        if over != self.pointer_over_island {
            self.pointer_over_island = over;
            self.rig
                .hover_glow
                .set_target(if over { 100.0 } else { 0.0 });
            if over && self.settings.hover_open && !self.expanded {
                self.set_expanded(true);
            }
            self.needs_repaint = true;
        }
    }

    pub fn on_hover_leave(&mut self) {
        self.hover_pos = None;
        self.pointer_over_island = false;
        self.rig.hover_glow.set_target(0.0);
        if self.expanded && !self.pinned && self.settings.hover_open {
            self.set_expanded(false);
        }
        self.needs_repaint = true;
    }

    pub fn on_scroll(&mut self, delta_lines: i32) -> bool {
        if !self.expanded {
            return false;
        }
        if self.active_tab == TAB_SETTINGS && self.style_page == STYLE_PAGE_COLORS {
            let max_scroll = max_theme_scroll_px();
            let next = (self.style_theme_scroll_px - delta_lines * 36).clamp(0, max_scroll);
            if next != self.style_theme_scroll_px {
                self.style_theme_scroll_px = next;
                self.needs_repaint = true;
                return true;
            }
        } else if self.active_tab == TAB_SHELF && self.shelf_app_picker_open {
            let max_scroll = (self.launch_targets.len() as i32 - 6).max(0);
            let next = (self.shelf_app_scroll - delta_lines).clamp(0, max_scroll);
            if next != self.shelf_app_scroll {
                self.shelf_app_scroll = next;
                self.needs_repaint = true;
                return true;
            }
        }
        false
    }

    pub fn toggle_lookup(&mut self) {
        if self.lookup_open {
            self.lookup_open = false;
        } else {
            self.set_expanded(true);
            self.pinned = true;
            self.lookup_open = true;
        }
        self.needs_repaint = true;
    }

    pub fn on_lookup_char(&mut self, ch: char) -> bool {
        if !self.lookup_open || ch.is_control() || self.lookup_query.chars().count() >= 80 {
            return false;
        }
        self.lookup_query.push(ch);
        if let Some(LocalCommandOutcome::Snapshot(snap)) =
            try_local_command(&self.lookup_query, &self.launch_targets)
        {
            self.lookup_snapshot = snap;
        }
        self.needs_repaint = true;
        true
    }

    pub fn on_lookup_backspace(&mut self) -> bool {
        if !self.lookup_open || self.lookup_query.is_empty() {
            return false;
        }
        self.lookup_query.pop();
        if self.lookup_query.is_empty() {
            self.lookup_snapshot = LookupSnapshot::default();
        } else if let Some(LocalCommandOutcome::Snapshot(snap)) =
            try_local_command(&self.lookup_query, &self.launch_targets)
        {
            self.lookup_snapshot = snap;
        }
        self.needs_repaint = true;
        true
    }

    pub fn submit_lookup(&mut self) -> Vec<UiAction> {
        let mut out = Vec::new();
        let trimmed = self.lookup_query.trim().to_owned();
        if trimmed.is_empty() {
            return out;
        }
        if let Some(outcome) = try_local_command(&trimmed, &self.launch_targets) {
            match outcome {
                LocalCommandOutcome::Snapshot(snap) => {
                    self.lookup_snapshot = snap;
                }
                LocalCommandOutcome::SetWeatherCity(city) => {
                    self.settings.weather_enabled = true;
                    self.settings.weather_city = city.clone();
                    self.lookup_snapshot = LookupSnapshot {
                        status: LookupStatus::Found,
                        query: trimmed,
                        title: format!("Weather city: {city}"),
                        subtitle: "Open-Meteo".to_owned(),
                        definition: "Fetching forecast for selected city.".to_owned(),
                        example: String::new(),
                        source: "Weather".to_owned(),
                        recent: Vec::new(),
                    };
                    out.push(UiAction::ConfigureWeather {
                        enabled: true,
                        city,
                    });
                    out.push(UiAction::SaveSettings(self.settings.clone()));
                }
                LocalCommandOutcome::LaunchTarget { title, target } => {
                    self.lookup_open = false;
                    self.lookup_query.clear();
                    self.lookup_snapshot = LookupSnapshot::default();
                    let _ = &title;
                    out.push(UiAction::LaunchTarget(target));
                }
            }
            self.needs_repaint = true;
            return out;
        }
        self.lookup_snapshot = LookupSnapshot {
            status: LookupStatus::Loading,
            query: trimmed.clone(),
            ..LookupSnapshot::default()
        };
        out.push(UiAction::QuickLookupQuery(trimmed));
        self.needs_repaint = true;
        out
    }

    pub fn drain_pending_actions(&mut self) -> Vec<UiAction> {
        std::mem::take(&mut self.pending_actions)
    }

    pub fn step_animation(&mut self, dt_sec: f32) -> bool {
        let mut active = self.rig.step(dt_sec, self.settings.animation_style);
        let now = Instant::now();
        if self
            .active_banner_deadline
            .is_some_and(|deadline| now >= deadline)
        {
            self.dismiss_active_banner();
        }
        if self.countdown.tick(now) && self.settings.timer_alerts_enabled {
            self.pending_actions.push(UiAction::NotifyTimerAlert {
                title: "Countdown Complete".to_owned(),
                body: "Your SuperiorIsland timer finished.".to_owned(),
            });
            self.needs_repaint = true;
        }
        if self.pomodoro.tick(now) && self.settings.timer_alerts_enabled {
            let phase_name = match self.pomodoro.phase() {
                FocusPhase::Focus => "Focus Session Started",
                FocusPhase::Break => "Break Time",
            };
            self.pending_actions.push(UiAction::NotifyTimerAlert {
                title: phase_name.to_owned(),
                body: "SuperiorIsland Pomodoro cycle updated.".to_owned(),
            });
            self.needs_repaint = true;
        }
        let timer_sec = match self.timer_mode {
            TIMER_MODE_STOPWATCH => self.stopwatch.elapsed_seconds(now),
            TIMER_MODE_POMODORO => self.pomodoro.remaining_seconds(now),
            _ => self.countdown.remaining_seconds(now),
        };
        let timer_active = self.countdown.is_running()
            || self.stopwatch.is_running()
            || self.pomodoro.is_running();
        if timer_active && timer_sec != self.last_timer_second {
            self.last_timer_second = timer_sec;
            self.needs_repaint = true;
        }
        let dt = calendar::current_local_datetime();
        let hm = (dt.hour as u16) * 60 + dt.minute as u16;
        if hm != self.last_clock_minute {
            self.last_clock_minute = hm;
            if effective_pill_mode(&self.settings).shows_clock()
                || (self.expanded && self.active_tab == TAB_PLAN)
            {
                self.needs_repaint = true;
            }
        }
        if !active && !self.rig.has_active_transition() {
            self.anim_active = false;
        } else {
            active = true;
            self.needs_repaint = true;
        }
        active
    }

    pub fn paint(&mut self, canvas: &mut dyn Canvas2d, now_ticks: i64) {
        let (w, h) = self.current_dims();
        let cpu_slice: Vec<u8> = self.spark_cpu.iter().copied().collect();
        let gpu_slice: Vec<u8> = self.spark_gpu.iter().copied().collect();
        let net_slice: Vec<u8> = self.spark_net.iter().copied().collect();
        let now = Instant::now();
        let countdown_sec = self.countdown.remaining_seconds(now);
        let countdown_run = self.countdown.is_running();
        let countdown_fin = self.countdown.is_finished();
        let stopwatch_sec = self.stopwatch.elapsed_seconds(now);
        let stopwatch_run = self.stopwatch.is_running();
        let stopwatch_laps = self.stopwatch.laps().to_vec();
        let focus_phase = self.pomodoro.phase();
        let focus_comp = self.pomodoro.completed_focus_sessions();
        let focus_rem = self.pomodoro.remaining_seconds(now);
        let focus_run = self.pomodoro.is_running();
        self.snapshots.shelf_items = self.shelf.items().to_vec();

        let state = PaintState {
            settings: &self.settings,
            snapshots: &self.snapshots,
            expanded: self.expanded,
            pinned: self.pinned,
            active_tab: self.active_tab,
            style_page: self.style_page,
            style_theme_scroll_px: self.style_theme_scroll_px,
            timer_mode: self.timer_mode,
            tool_page: self.tool_page,
            calendar_offset_months: self.calendar_offset_months,
            shelf_app_picker_open: self.shelf_app_picker_open,
            shelf_app_scroll: self.shelf_app_scroll,
            qr_use_custom: self.qr_use_custom,
            slim_maximized: self.slim_maximized,
            lookup_open: self.lookup_open,
            lookup_query: &self.lookup_query,
            lookup_result: &self.lookup_snapshot,
            hover_pos: self.hover_pos,
            tab_pill_slot: self.rig.tab_pill_slot.value,
            tab_slide_px: self.rig.tab_slide_px.value,
            hover_glow_pct: self.rig.hover_glow.value,
            countdown_seconds: countdown_sec,
            countdown_running: countdown_run,
            countdown_finished: countdown_fin,
            stopwatch_seconds: stopwatch_sec,
            stopwatch_running: stopwatch_run,
            stopwatch_laps: &stopwatch_laps,
            focus_phase,
            focus_completed_sessions: focus_comp,
            focus_remaining_seconds: focus_rem,
            focus_running: focus_run,
            spark_cpu: &cpu_slice,
            spark_gpu: &gpu_slice,
            spark_net: &net_slice,
            launch_targets: &self.launch_targets,
            system_accent: self.system_accent,
            autostart_enabled: self.autostart_enabled,
            color_pick_preview: self.color_pick_preview.as_ref(),
            ocr_text: &self.ocr_text,
            shot_message: &self.shot_message,
            now_ticks,
        };
        paint_layered(canvas, w, h, SHADOW_PAD, self.rig.expand_mix.value, &state);
        self.frames_presented = self.frames_presented.saturating_add(1);
        self.needs_repaint = false;
    }

    pub fn on_click(&mut self, x: i32, y: i32) -> Vec<UiAction> {
        let mut actions = Vec::new();
        self.needs_repaint = true;
        if !self.expanded {
            if self.snapshots.notifications.active_banner.is_some() {
                self.dismiss_active_banner();
                return actions;
            }
            self.set_expanded(true);
            return actions;
        }

        if HEADER_THEME_BUTTON.contains(x, y) {
            let cur = self.settings.theme.preset_name();
            let next_idx = cur
                .and_then(|c| Theme::PRESET_NAMES.iter().position(|n| *n == c))
                .map(|i| (i + 1) % Theme::PRESET_NAMES.len())
                .unwrap_or(0);
            if let Some(next_theme) = Theme::named(Theme::PRESET_NAMES[next_idx]) {
                self.settings.theme = next_theme;
                self.settings.accent_mode = AccentMode::Theme;
                actions.push(UiAction::SaveSettings(self.settings.clone()));
            }
            return actions;
        }
        if HEADER_PILL_MODE_BUTTON.contains(x, y) {
            let next = effective_pill_mode(&self.settings).next();
            self.settings.pill_mode = next;
            self.settings.game_overlay_enabled = next == CollapsedPillMode::Telemetry;
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return actions;
        }
        if (96..=308).contains(&x) && (12..=38).contains(&y) {
            self.toggle_lookup();
            return actions;
        }
        if HEADER_GAP_BUTTON.contains(x, y) {
            self.settings.top_gap_dip = next_top_gap_dip(self.settings.top_gap_dip);
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return actions;
        }
        if HEADER_SIZE_BUTTON.contains(x, y) {
            self.settings.scale_percent =
                crate::settings::next_scale_percent(self.settings.scale_percent);
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return actions;
        }
        if PIN_BUTTON.contains(x, y) {
            self.pinned = !self.pinned;
            return actions;
        }
        if QUIT_BUTTON.contains(x, y) {
            actions.push(UiAction::RequestQuit);
            return actions;
        }
        if HIDE_BUTTON.contains(x, y) {
            self.pinned = false;
            self.set_expanded(false);
            return actions;
        }
        if let Some(tab) = tab_at(x, y) {
            self.lookup_open = false;
            if tab != self.active_tab {
                self.set_active_tab(tab);
            }
            return actions;
        }

        if self.lookup_open {
            if ButtonRect::new(422, 102, 42, 32).contains(x, y) {
                self.lookup_open = false;
            } else if ButtonRect::new(422, 144, 42, 26).contains(x, y)
                && !self.lookup_snapshot.title.is_empty()
            {
                actions.push(UiAction::ClipboardCopyString(
                    self.lookup_snapshot.title.clone(),
                ));
            }
            return actions;
        }

        match self.active_tab {
            TAB_MEDIA => self.handle_media_click(x, y, &mut actions),
            TAB_VOLUME => self.handle_volume_click(x, y, &mut actions),
            TAB_CLIPBOARD => self.handle_clipboard_click(x, y, &mut actions),
            TAB_TIMER => self.handle_timer_click(x, y),
            TAB_SYSTEM => {}
            TAB_PLAN => self.handle_plan_click(x, y, &mut actions),
            TAB_SHELF => self.handle_shelf_click(x, y, &mut actions),
            TAB_TOOLS => self.handle_tools_click(x, y, &mut actions),
            TAB_SETTINGS => self.handle_settings_click(x, y, &mut actions),
            _ => {}
        }
        actions
    }

    fn handle_media_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if (92..=118).contains(&y) {
            if (96..=156).contains(&x) {
                actions.push(UiAction::MediaSelectSource(None));
            } else if (164..=264).contains(&x)
                && let Some(src) = self.snapshots.media.sources.first()
            {
                actions.push(UiAction::MediaSelectSource(Some(src.aumid.clone())));
            } else if (270..=370).contains(&x)
                && let Some(src) = self.snapshots.media.sources.get(1)
            {
                actions.push(UiAction::MediaSelectSource(Some(src.aumid.clone())));
            } else if (376..=476).contains(&x)
                && let Some(src) = self.snapshots.media.sources.get(2)
            {
                actions.push(UiAction::MediaSelectSource(Some(src.aumid.clone())));
            }
            return;
        }
        if !self.settings.onboarding_completed && ONBOARDING_GOT_IT_BUTTON.contains(x, y) {
            self.settings.onboarding_completed = true;
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return;
        }
        if (158..=178).contains(&y)
            && (20..=476).contains(&x)
            && self.snapshots.media.duration_ms > 0
        {
            let frac = ((x - 20) as f32 / 456.0).clamp(0.0, 1.0);
            let pos_ms = ((self.snapshots.media.duration_ms as f32) * frac).round() as u64;
            actions.push(UiAction::MediaSeek(pos_ms));
            return;
        }
        if (206..=248).contains(&y) {
            if (20..162).contains(&x) {
                actions.push(UiAction::MediaTransport(TransportAction::Previous));
            } else if (177..319).contains(&x) {
                actions.push(UiAction::MediaTransport(TransportAction::TogglePlayback));
            } else if (334..476).contains(&x) {
                actions.push(UiAction::MediaTransport(TransportAction::Next));
            }
        }
    }

    fn handle_volume_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if (109..=126).contains(&y) && (28..=234).contains(&x) {
            let pct = (((x - 28) as f32 / 206.0) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            actions.push(UiAction::Audio(AudioAction::SetPercent(pct)));
            return;
        }
        if (128..=156).contains(&y) && x < 246 {
            if (28..90).contains(&x) {
                actions.push(UiAction::Audio(AudioAction::Down));
            } else if (97..165).contains(&x) {
                actions.push(UiAction::Audio(AudioAction::ToggleMute));
            } else if (172..234).contains(&x) {
                actions.push(UiAction::Audio(AudioAction::Up));
            }
            return;
        }
        if (109..=126).contains(&y) && (262..=468).contains(&x) {
            let pct = (((x - 262) as f32 / 206.0) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            actions.push(UiAction::Brightness(BrightnessAction::SetPercent(pct)));
            return;
        }
        if (128..=156).contains(&y) && x >= 254 {
            if (262..360).contains(&x) {
                actions.push(UiAction::Brightness(BrightnessAction::Down));
            } else if (370..468).contains(&x) {
                actions.push(UiAction::Brightness(BrightnessAction::Up));
            }
            return;
        }
        if (166..=198).contains(&y) && x >= 20 {
            let idx = (x - 20) / 58;
            let offset = (x - 20) % 58;
            if (0..8).contains(&idx) && offset < 50 {
                match idx {
                    0 => actions.push(UiAction::Controls(ControlsAction::ToggleWifi)),
                    1 => actions.push(UiAction::Controls(ControlsAction::ToggleBluetooth)),
                    2 => actions.push(UiAction::Audio(AudioAction::ToggleMicMute)),
                    3 => actions.push(UiAction::Controls(ControlsAction::ToggleNightTint)),
                    4 => actions.push(UiAction::ColorPickerCapture),
                    5 => actions.push(UiAction::ScreenshotCapture),
                    6 => actions.push(UiAction::OcrCapture),
                    7 => actions.push(UiAction::LockWorkstation),
                    _ => {}
                }
                return;
            }
        }
        if (206..=280).contains(&y) {
            let row = ((y - 206) / 24) as usize;
            if let Some(sess) = self.snapshots.audio.sessions.get(row) {
                let pid = sess.pid;
                if (316..362).contains(&x) {
                    actions.push(UiAction::Audio(AudioAction::AppDelta {
                        pid,
                        increase: false,
                    }));
                } else if (368..414).contains(&x) {
                    actions.push(UiAction::Audio(AudioAction::AppDelta {
                        pid,
                        increase: true,
                    }));
                } else if (420..476).contains(&x) {
                    actions.push(UiAction::Audio(AudioAction::AppToggleMute { pid }));
                }
            }
        }
    }

    fn handle_clipboard_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if CLIP_CAPTURE_BUTTON.contains(x, y) {
            let next = !self.snapshots.clipboard.enabled;
            self.settings.clipboard_enabled = next;
            self.snapshots.clipboard.enabled = next;
            actions.push(UiAction::ToggleClipboardCapture(next));
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return;
        }
        if CLIP_IMAGES_BUTTON.contains(x, y) {
            let next = !self.snapshots.clipboard.images_enabled;
            self.settings.clipboard_images_enabled = next;
            self.snapshots.clipboard.images_enabled = next;
            actions.push(UiAction::ToggleClipboardImages(next));
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return;
        }
        if CLIP_CLEAR_BUTTON.contains(x, y) {
            actions.push(UiAction::ClipboardClear);
            return;
        }
        let has_pinned = !self.snapshots.clipboard.pinned.is_empty();
        if has_pinned && (126..=148).contains(&y) {
            if x >= 440 {
                actions.push(UiAction::ClipboardUnpinText(0));
            } else {
                actions.push(UiAction::ClipboardCopyPinned(0));
            }
            return;
        }
        let list_top = if has_pinned { 156 } else { 128 };
        if (list_top..=268).contains(&y) {
            if !self.snapshots.clipboard.images.is_empty() && y >= 210 {
                if x >= 440 {
                    actions.push(UiAction::ClipboardDeleteImage(0));
                } else {
                    actions.push(UiAction::ClipboardCopyImage(0));
                }
                return;
            }
            let vis_row = ((y - list_top) / 24) as usize;
            if vis_row < self.snapshots.clipboard.items.len() {
                if x >= 440 {
                    actions.push(UiAction::ClipboardDeleteText(vis_row));
                } else if x >= 400 {
                    actions.push(UiAction::ClipboardPinText(vis_row));
                } else {
                    actions.push(UiAction::ClipboardCopyText(vis_row));
                }
            }
        }
    }

    fn handle_timer_click(&mut self, x: i32, y: i32) {
        let now = Instant::now();
        if (92..=122).contains(&y) {
            let mode = match x {
                20..=164 => Some(TIMER_MODE_COUNTDOWN),
                176..=320 => Some(TIMER_MODE_STOPWATCH),
                332..=476 => Some(TIMER_MODE_POMODORO),
                _ => None,
            };
            if let Some(m) = mode {
                self.timer_mode = m;
            }
            return;
        }
        if self.timer_mode == TIMER_MODE_COUNTDOWN && (164..=194).contains(&y) {
            match x {
                20..=164 => self.countdown.select_minutes(5),
                176..=320 => self.countdown.select_minutes(10),
                332..=476 => self.countdown.select_minutes(25),
                _ => {}
            }
        } else if self.timer_mode == TIMER_MODE_COUNTDOWN && (204..=246).contains(&y) {
            match x {
                20..=164 => self.countdown.adjust_minutes(-1, now),
                176..=320 => {
                    if self.countdown.is_finished() {
                        self.countdown.reset();
                    }
                    self.countdown.toggle(now);
                }
                332..=476 => self.countdown.adjust_minutes(1, now),
                _ => {}
            }
        } else if self.timer_mode == TIMER_MODE_STOPWATCH && (194..=234).contains(&y) {
            match x {
                20..=164 => {
                    let _ = self.stopwatch.record_lap(now);
                }
                176..=320 => self.stopwatch.reset(),
                332..=476 => self.stopwatch.toggle(now),
                _ => {}
            }
        } else if self.timer_mode == TIMER_MODE_POMODORO && (198..=238).contains(&y) {
            match x {
                84..=234 => self.pomodoro.reset(),
                262..=412 => self.pomodoro.toggle(now),
                _ => {}
            }
        }
    }

    fn handle_plan_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if CAL_PREV_BUTTON.contains(x, y) {
            self.calendar_offset_months -= 1;
        } else if CAL_NEXT_BUTTON.contains(x, y) {
            self.calendar_offset_months += 1;
        } else if PLAN_WEATHER_UNIT_BUTTON.contains(x, y) {
            self.settings.weather_fahrenheit = !self.settings.weather_fahrenheit;
            actions.push(UiAction::SaveSettings(self.settings.clone()));
        } else if PLAN_WEATHER_TOGGLE_BUTTON.contains(x, y) && !self.settings.weather_enabled {
            self.settings.weather_enabled = true;
            if self.settings.weather_city.trim().is_empty() {
                self.settings.weather_city = WEATHER_PRESET_CITIES[0].to_owned();
            }
            actions.push(UiAction::ConfigureWeather {
                enabled: true,
                city: self.settings.weather_city.clone(),
            });
            actions.push(UiAction::SaveSettings(self.settings.clone()));
        } else if self.settings.weather_enabled && PLAN_WEATHER_CITY_BUTTON.contains(x, y) {
            self.settings.weather_city = cycle_weather_city(&self.settings.weather_city);
            actions.push(UiAction::ConfigureWeather {
                enabled: true,
                city: self.settings.weather_city.clone(),
            });
            actions.push(UiAction::SaveSettings(self.settings.clone()));
        } else if self.settings.weather_enabled && PLAN_WEATHER_REFRESH_BUTTON.contains(x, y) {
            actions.push(UiAction::RefreshWeather);
        }
    }

    fn handle_tools_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if (92..=124).contains(&y) {
            let page = match x {
                20..=166 => Some(TOOL_COLOR),
                175..=321 => Some(TOOL_SHOT_OCR),
                330..=476 => Some(TOOL_QR),
                _ => None,
            };
            if let Some(p) = page {
                self.tool_page = p;
            }
            return;
        }
        match self.tool_page {
            TOOL_COLOR => {
                if (132..=162).contains(&y) && (20..=226).contains(&x) {
                    actions.push(UiAction::ColorPickerCapture);
                } else if (132..=162).contains(&y)
                    && let Some(c) = &self.color_pick_preview
                {
                    if (236..=350).contains(&x) {
                        actions.push(UiAction::ClipboardCopyString(c.hex.clone()));
                    } else if (360..=476).contains(&x) {
                        actions.push(UiAction::ClipboardCopyString(c.rgb_css.clone()));
                    }
                }
            }
            TOOL_SHOT_OCR => {
                if (132..=164).contains(&y) {
                    if (20..=242).contains(&x) {
                        actions.push(UiAction::ScreenshotCapture);
                    } else if (254..=476).contains(&x) {
                        actions.push(UiAction::OcrCapture);
                    }
                } else if (172..=198).contains(&y)
                    && (362..=476).contains(&x)
                    && !self.ocr_text.is_empty()
                {
                    actions.push(UiAction::ClipboardCopyString(self.ocr_text.clone()));
                }
            }
            TOOL_QR if (132..=162).contains(&y) && (20..=236).contains(&x) => {
                self.qr_use_custom = !self.qr_use_custom;
            }
            _ => {}
        }
    }

    fn handle_shelf_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if SHELF_ADD_FILE_BUTTON.contains(x, y) {
            self.shelf_app_picker_open = false;
            actions.push(UiAction::PickShelfFile);
            return;
        }
        if SHELF_ADD_APP_BUTTON.contains(x, y) {
            self.shelf_app_picker_open = !self.shelf_app_picker_open;
            self.shelf_app_scroll = 0;
            return;
        }
        if SHELF_PASTE_BUTTON.contains(x, y) {
            self.shelf_app_picker_open = false;
            actions.push(UiAction::PasteIntoShelf);
            return;
        }
        if SHELF_CLEAR_BUTTON.contains(x, y) {
            self.shelf_app_picker_open = false;
            self.shelf.clear();
            self.snapshots.shelf_items.clear();
            actions.push(UiAction::SaveShelf(self.shelf.clone()));
            return;
        }
        if self.shelf_app_picker_open {
            if (128..=260).contains(&y) && (20..=476).contains(&x) {
                let row = ((y - 128) / 22) as usize;
                let offset = self.shelf_app_scroll.max(0) as usize;
                if let Some(app) = self.launch_targets.get(offset + row)
                    && self.shelf.add_shortcut(&app.title, &app.target)
                {
                    self.snapshots.shelf_items = self.shelf.items().to_vec();
                    actions.push(UiAction::SaveShelf(self.shelf.clone()));
                }
                self.shelf_app_picker_open = false;
            }
            return;
        }
        if (128..=260).contains(&y) {
            let row = ((y - 128) / 22) as usize;
            if x >= 440 {
                if self.shelf.remove(row).is_some() {
                    self.snapshots.shelf_items = self.shelf.items().to_vec();
                    actions.push(UiAction::SaveShelf(self.shelf.clone()));
                }
            } else if row < self.shelf.items().len() {
                actions.push(UiAction::OpenShelfItem(row));
            }
        }
    }

    fn handle_settings_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        let prev_page = self.style_page;
        if STYLE_COLORS_BUTTON.contains(x, y) {
            self.style_page = STYLE_PAGE_COLORS;
            if !self.settings.reduced_motion {
                self.rig.tab_slide_px.snap(-20.0);
                self.rig.tab_slide_px.set_target(0.0);
            }
            return;
        }
        if STYLE_OPTIONS_BUTTON.contains(x, y) {
            self.style_page = STYLE_PAGE_OPTIONS;
            if !self.settings.reduced_motion {
                self.rig
                    .tab_slide_px
                    .snap(if prev_page > STYLE_PAGE_OPTIONS {
                        -20.0
                    } else {
                        20.0
                    });
                self.rig.tab_slide_px.set_target(0.0);
            }
            return;
        }
        if STYLE_PREFS_BUTTON.contains(x, y) {
            self.style_page = STYLE_PAGE_PREFS;
            if !self.settings.reduced_motion {
                self.rig.tab_slide_px.snap(if prev_page > STYLE_PAGE_PREFS {
                    -20.0
                } else {
                    20.0
                });
                self.rig.tab_slide_px.set_target(0.0);
            }
            return;
        }
        if STYLE_SHELL_BUTTON.contains(x, y) {
            self.style_page = STYLE_PAGE_SHELL;
            if !self.settings.reduced_motion {
                self.rig.tab_slide_px.snap(20.0);
                self.rig.tab_slide_px.set_target(0.0);
            }
            return;
        }

        match self.style_page {
            STYLE_PAGE_COLORS => {
                if (465..=482).contains(&x)
                    && (THEME_VIEWPORT_TOP..=THEME_VIEWPORT_BOTTOM).contains(&y)
                {
                    let max_scroll = max_theme_scroll_px();
                    let frac = ((y - THEME_VIEWPORT_TOP) as f32
                        / (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP).max(1) as f32)
                        .clamp(0.0, 1.0);
                    self.style_theme_scroll_px = (frac * max_scroll as f32).round() as i32;
                } else if let Some(idx) =
                    settings_palette_index_at(x, y, self.style_theme_scroll_px)
                    && let Some(name) = Theme::PRESET_NAMES.get(idx)
                    && let Some(next_theme) = Theme::named(name)
                {
                    self.settings.theme = next_theme;
                    self.settings.accent_mode = AccentMode::Theme;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_ACCENT_MODE_BUTTON.contains(x, y) {
                    self.settings.accent_mode = self.settings.accent_mode.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_CUSTOM_ACCENT_BUTTON.contains(x, y) {
                    actions.push(UiAction::PickCustomAccent);
                } else if STYLE_BACKDROP_BUTTON.contains(x, y) {
                    self.settings.backdrop_material = self.settings.backdrop_material.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_ANIM_BUTTON.contains(x, y) {
                    self.settings.animation_style = self.settings.animation_style.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                }
            }
            STYLE_PAGE_OPTIONS => {
                if STYLE_FULLSCREEN_BUTTON.contains(x, y) {
                    self.settings.fullscreen_hidden = !self.settings.fullscreen_hidden;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_STARTUP_BUTTON.contains(x, y) {
                    self.autostart_enabled = !self.autostart_enabled;
                    self.settings.start_with_windows = self.autostart_enabled;
                    actions.push(UiAction::UpdateAutostart(self.autostart_enabled));
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_SOUND_BUTTON.contains(x, y) {
                    self.settings.timer_alerts_enabled = !self.settings.timer_alerts_enabled;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_SHAPE_BUTTON.contains(x, y) {
                    self.settings.shape = self.settings.shape.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_SPECTRUM_BUTTON.contains(x, y) {
                    self.settings.spectrum_style = self.settings.spectrum_style.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_GAME_HUD_BUTTON.contains(x, y) {
                    self.settings.game_overlay_enabled = !self.settings.game_overlay_enabled;
                    if self.settings.game_overlay_enabled {
                        self.settings.pill_mode = CollapsedPillMode::Telemetry;
                    } else if self.settings.pill_mode == CollapsedPillMode::Telemetry {
                        self.settings.pill_mode = CollapsedPillMode::ClockMedia;
                    }
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_DND_BUTTON.contains(x, y) {
                    self.settings.respect_dnd = !self.settings.respect_dnd;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_WEATHER_BUTTON.contains(x, y) {
                    self.settings.weather_enabled = !self.settings.weather_enabled;
                    if self.settings.weather_enabled && self.settings.weather_city.trim().is_empty()
                    {
                        self.settings.weather_city = WEATHER_PRESET_CITIES[0].to_owned();
                    }
                    actions.push(UiAction::ConfigureWeather {
                        enabled: self.settings.weather_enabled,
                        city: self.settings.weather_city.clone(),
                    });
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                }
            }
            STYLE_PAGE_PREFS => {
                if PREFS_MOTION_BUTTON.contains(x, y) {
                    self.settings.reduced_motion = !self.settings.reduced_motion;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_CLICK_THROUGH_BUTTON.contains(x, y) {
                    self.settings.click_through_collapsed = !self.settings.click_through_collapsed;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_FOLLOW_BUTTON.contains(x, y) {
                    self.settings.follow_mode = self.settings.follow_mode.toggle();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_LANG_BUTTON.contains(x, y) {
                    self.settings.language = self.settings.language.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_SHELF_PERSIST_BUTTON.contains(x, y) {
                    self.settings.shelf_persist = !self.settings.shelf_persist;
                    actions.push(UiAction::SaveShelf(self.shelf.clone()));
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_ANIMATED_BG_BUTTON.contains(x, y) {
                    self.settings.animated_background = self.settings.animated_background.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_OFFSET_LEFT_BUTTON.contains(x, y)
                    || PREFS_OFFSET_RIGHT_BUTTON.contains(x, y)
                {
                    let delta = if PREFS_OFFSET_LEFT_BUTTON.contains(x, y) {
                        -40
                    } else {
                        40
                    };
                    self.settings.adjust_monitor_offset_dip("default", delta);
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_WEEKDAY_BUTTON.contains(x, y) {
                    self.settings.first_day_monday = !self.settings.first_day_monday;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if PREFS_CLOCK_24H_BUTTON.contains(x, y) {
                    self.settings.clock_24h = !self.settings.clock_24h;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                }
            }
            _ => {
                if (130..=156).contains(&y) {
                    for (i, pct) in SCALE_PRESETS.iter().enumerate() {
                        if ButtonRect::new(20 + i as i32 * 78, 130, 74, 26).contains(x, y) {
                            self.settings.scale_percent = *pct;
                            actions.push(UiAction::SaveSettings(self.settings.clone()));
                            return;
                        }
                    }
                }
                if SHELL_TOP_GAP_BUTTON.contains(x, y) {
                    self.settings.top_gap_dip = next_top_gap_dip(self.settings.top_gap_dip);
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_EDGE_BUTTON.contains(x, y) {
                    self.settings.edge = self.settings.edge.next();
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_HOVER_BUTTON.contains(x, y) {
                    self.settings.hover_open = !self.settings.hover_open;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_SLIM_MAX_BUTTON.contains(x, y) {
                    self.settings.slim_on_maximized = !self.settings.slim_on_maximized;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_PILL_MODE_BUTTON.contains(x, y) {
                    let next = effective_pill_mode(&self.settings).next();
                    self.settings.pill_mode = next;
                    self.settings.game_overlay_enabled = next == CollapsedPillMode::Telemetry;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_FOCUS_BUTTON.contains(x, y) {
                    self.settings.focus_mode = !self.settings.focus_mode;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_NOTIF_BUTTON.contains(x, y) {
                    let next = !self.settings.notifications_enabled;
                    self.settings.notifications_enabled = next;
                    self.snapshots.notifications.enabled = next;
                    actions.push(UiAction::SetNotificationsEnabled(next));
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_HIDE_NOW_BUTTON.contains(x, y) {
                    self.visible = false;
                    actions.push(UiAction::RequestHide);
                } else if SHELL_REMOVE_STARTUP_BUTTON.contains(x, y) {
                    self.autostart_enabled = false;
                    self.settings.start_with_windows = false;
                    actions.push(UiAction::UpdateAutostart(false));
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if SHELL_QUIT_NOW_BUTTON.contains(x, y) {
                    actions.push(UiAction::RequestQuit);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{IslandController, UiAction};
    use crate::layout::{
        CLIP_CAPTURE_BUTTON, HEADER_THEME_BUTTON, PIN_BUTTON, STYLE_PAGE_COLORS, TAB_CLIPBOARD,
        TAB_SETTINGS, TAB_TIMER, TAB_VOLUME,
    };
    use crate::models::{AudioAction, LaunchTarget, TransportAction};
    use crate::settings::Settings;

    #[test]
    fn controller_handles_hover_pin_collapse_tabs_and_volume_slider() {
        let settings = Settings::default();
        let mut ctrl = IslandController::new(settings, Vec::new(), false);
        assert!(!ctrl.expanded);

        // Hover expands when hover_open = true
        ctrl.on_hover_move(Some((80, 20)));
        assert!(ctrl.expanded);

        // Unpinned collapses on hover leave
        ctrl.on_hover_leave();
        assert!(!ctrl.expanded);

        // Expanding and pinning keeps expanded on leave
        ctrl.on_hover_move(Some((80, 20)));
        let _ = ctrl.on_click(PIN_BUTTON.x + 4, PIN_BUTTON.y + 4);
        assert!(ctrl.pinned);
        ctrl.on_hover_leave();
        assert!(ctrl.expanded);

        // Media Play/Pause button
        let acts = ctrl.on_click(220, 220);
        assert!(matches!(
            acts.as_slice(),
            [UiAction::MediaTransport(TransportAction::TogglePlayback)]
        ));

        // Tab switch to Volume + click center of slider -> 50%
        let _ = ctrl.on_click(76, 60);
        assert_eq!(ctrl.active_tab, TAB_VOLUME);
        let acts = ctrl.on_click(131, 117);
        assert!(
            matches!(acts.first(), Some(UiAction::Audio(AudioAction::SetPercent(p))) if (48..=52).contains(p))
        );

        // Clipboard opt-in toggle
        let _ = ctrl.on_click(125, 60);
        assert_eq!(ctrl.active_tab, TAB_CLIPBOARD);
        let acts = ctrl.on_click(CLIP_CAPTURE_BUTTON.x + 10, CLIP_CAPTURE_BUTTON.y + 10);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::ToggleClipboardCapture(true)))
        );

        // Theme cycle header icon + scroll
        let _ = ctrl.on_click(430, 60);
        assert_eq!(ctrl.active_tab, TAB_SETTINGS);
        assert_eq!(ctrl.style_page, STYLE_PAGE_COLORS);
        let old_theme = ctrl.settings.theme.preset_name();
        let _ = ctrl.on_click(HEADER_THEME_BUTTON.x + 5, HEADER_THEME_BUTTON.y + 5);
        assert_ne!(ctrl.settings.theme.preset_name(), old_theme);
        assert!(ctrl.on_scroll(-1));
        assert!(ctrl.style_theme_scroll_px > 0);
    }

    #[test]
    fn controller_timer_and_shelf_actions_work() {
        let mut ctrl = IslandController::new(
            Settings::default(),
            vec![LaunchTarget {
                title: "Terminal".into(),
                subtitle: "Shell".into(),
                target: "xterm".into(),
                kind_badge: "APP",
            }],
            false,
        );
        ctrl.set_expanded(true);
        ctrl.set_active_tab(TAB_TIMER);
        let _ = ctrl.on_click(40, 170); // 5 MIN preset
        assert_eq!(
            ctrl.countdown.remaining_seconds(std::time::Instant::now()),
            300
        );
        ctrl.cycle_tab(2);
        assert_eq!(ctrl.active_tab, 5);
    }

    #[test]
    fn controller_supports_media_seek_quick_lookup_and_timer_heartbeat() {
        let s = Settings {
            theme: crate::theme::Theme {
                effect: crate::theme::ShaderEffect::MicaFrost,
                ..crate::theme::Theme::default()
            },
            ..Settings::default()
        };
        let mut ctrl = IslandController::new(
            s,
            vec![LaunchTarget {
                title: "Firefox".into(),
                subtitle: "Browser".into(),
                target: "firefox".into(),
                kind_badge: "APP",
            }],
            false,
        );
        assert_eq!(
            ctrl.frame_drive_mode(),
            crate::layout::FrameDriveMode::Stopped
        );
        ctrl.countdown.select_minutes(5);
        ctrl.countdown.toggle(std::time::Instant::now());
        assert_eq!(
            ctrl.frame_drive_mode(),
            crate::layout::FrameDriveMode::Heartbeat
        );

        ctrl.set_expanded(true);
        ctrl.snapshots.media.duration_ms = 100_000;
        let acts = ctrl.on_click(248, 168);
        assert!(matches!(
            acts.as_slice(),
            [UiAction::MediaSeek(ms)] if (48_000..=52_000).contains(ms)
        ));

        ctrl.toggle_lookup();
        assert!(ctrl.lookup_open);
        for ch in "=120+5%".chars() {
            assert!(ctrl.on_lookup_char(ch));
        }
        assert_eq!(ctrl.lookup_snapshot.title, "126");
        assert_eq!(crate::layout::effective_dpi(96, 130), 125);
    }

    #[test]
    fn incoming_notification_banner_widens_pill_and_dismisses() {
        use crate::layout::{
            COLLAPSED_HEIGHT, FrameDriveMode, NOTIFICATION_PILL_WIDTH, SHELL_NOTIF_BUTTON,
            STYLE_PAGE_SHELL,
        };
        use crate::models::{AppNotification, NotificationAccess};

        let s = Settings {
            theme: crate::theme::Theme {
                effect: crate::theme::ShaderEffect::MicaFrost,
                ..crate::theme::Theme::default()
            },
            ..Settings::default()
        };
        let mut ctrl = IslandController::new(s, Vec::new(), false);
        ctrl.set_notification_access(NotificationAccess::Allowed);

        ctrl.push_incoming_notification(
            AppNotification {
                id: 77,
                app: "WhatsApp".into(),
                title: "Aaradhy".into(),
                body: "See you at 6".into(),
            },
            6,
        );
        assert_eq!(
            ctrl.target_dims(),
            (NOTIFICATION_PILL_WIDTH, COLLAPSED_HEIGHT)
        );
        assert_eq!(ctrl.frame_drive_mode(), FrameDriveMode::Drive);

        // Once the spring settles, Heartbeat remains active until the 6s banner expires.
        for _ in 0..120 {
            if !ctrl.step_animation(0.016) {
                break;
            }
        }
        assert_eq!(ctrl.frame_drive_mode(), FrameDriveMode::Heartbeat);

        let _ = ctrl.on_click(40, 20);
        assert!(!ctrl.expanded);
        assert!(ctrl.snapshots.notifications.active_banner.is_none());
        assert_ne!(ctrl.target_dims().0, NOTIFICATION_PILL_WIDTH);

        ctrl.push_incoming_notification(
            AppNotification {
                id: 78,
                app: "Browser".into(),
                title: "Download".into(),
                body: "Ready".into(),
            },
            6,
        );
        ctrl.active_banner_deadline =
            Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        ctrl.step_animation(0.016);
        assert!(ctrl.snapshots.notifications.active_banner.is_none());

        ctrl.set_expanded(true);
        ctrl.set_active_tab(TAB_SETTINGS);
        ctrl.style_page = STYLE_PAGE_SHELL;
        let acts = ctrl.on_click(SHELL_NOTIF_BUTTON.x + 8, SHELL_NOTIF_BUTTON.y + 8);
        assert!(ctrl.settings.notifications_enabled);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::SetNotificationsEnabled(true)))
        );
    }
}
