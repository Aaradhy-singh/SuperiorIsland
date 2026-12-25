use crate::calendar;
use crate::layout::*;
use crate::lookup::{LocalCommandOutcome, try_local_command};
use crate::lyrics::{self, LyricsStatus};
use crate::models::{
    AppNotification, AudioAction, BrightnessAction, ClipboardFilterKind, ControlsAction,
    ExpandedSnapshots, LaunchTarget, LookupSnapshot, LookupStatus, NotificationAccess,
    PlaybackState, SystemSnapshot, TransportAction, filter_clips,
};
use crate::notes_store::NotesStore;
use crate::painter::{ColorPickPreview, PaintState, paint_layered};
use crate::settings::{
    AccentMode, CollapsedPillMode, SCALE_PRESETS, Settings, next_top_gap_dip,
    next_water_interval_minutes,
};
use crate::shelf::FileShelf;
use crate::surface::Canvas2d;
use crate::tasks::{
    TaskReminderQueue, TaskRow, add_task_line, delete_task_line, load_tasks_text,
    now_unix_epoch_seconds, parse_checklist_rows, postpone_task_line, save_tasks_text,
    sorted_open_then_done_rows, toggle_checklist_line, update_task_line,
};
use crate::theme::Theme;
use crate::timer::{CountdownTimer, FocusPhase, PomodoroTimer, Stopwatch, WaterReminder};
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
    ConfigureWeather {
        enabled: bool,
        city: String,
    },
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
    FetchLyrics {
        title: String,
        artist: String,
        album: String,
        duration_ms: u64,
        force: bool,
    },
    RefreshAgents,
    NotifyTimerAlert {
        title: String,
        body: String,
    },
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
    pub media_lyrics_view: bool,
    pub lyrics_plain_scroll: usize,
    pub last_lyrics_track_key: String,
    pub clipboard_filter: ClipboardFilterKind,
    pub clipboard_search_focused: bool,
    pub clipboard_search_query: String,
    pub plan_page: u32,
    pub tasks_text: String,
    pub tasks_rows: Vec<TaskRow>,
    pub tasks_queue: TaskReminderQueue,
    pub tasks_load_error: bool,
    pub tasks_scroll: usize,
    pub task_input: String,
    pub task_input_focused: bool,
    pub task_due_preset: u8,
    pub task_editing_line: Option<usize>,
    pub task_status_msg: String,
    pub notes_store: NotesStore,
    pub selected_note_idx: usize,
    pub note_editor_focused: bool,
    pub note_status_msg: String,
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
    pub water_reminder: WaterReminder,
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
        let now_inst = Instant::now();
        let mut water_reminder = WaterReminder::from_minutes(settings.water_interval_minutes);
        water_reminder.ensure_enabled(settings.water_reminder_enabled, now_inst);

        let (tasks_text, tasks_load_error) = load_tasks_text();
        let tasks_rows = if tasks_load_error {
            Vec::new()
        } else {
            parse_checklist_rows(&tasks_text)
        };
        let mut tasks_queue = TaskReminderQueue::default();
        if !tasks_load_error {
            tasks_queue.replace_from_text(&tasks_text);
            let _ = tasks_queue.seed_on_startup(now_unix_epoch_seconds());
        }
        let notes_store = NotesStore::load_default();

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
            media_lyrics_view: false,
            lyrics_plain_scroll: 0,
            last_lyrics_track_key: String::new(),
            clipboard_filter: ClipboardFilterKind::All,
            clipboard_search_focused: false,
            clipboard_search_query: String::new(),
            plan_page: PLAN_PAGE_CALENDAR,
            tasks_text,
            tasks_rows,
            tasks_queue,
            tasks_load_error,
            tasks_scroll: 0,
            task_input: String::new(),
            task_input_focused: false,
            task_due_preset: 1,
            task_editing_line: None,
            task_status_msg: if tasks_load_error {
                "Could not read tasks.txt cleanly".to_owned()
            } else {
                String::new()
            },
            notes_store,
            selected_note_idx: 0,
            note_editor_focused: false,
            note_status_msg: String::new(),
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
            water_reminder,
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
            || self.water_reminder.is_running()
            || self.active_banner_deadline.is_some();
        if mode == FrameDriveMode::Stopped && any_timer_running {
            FrameDriveMode::Heartbeat
        } else {
            mode
        }
    }

    pub fn effective_drive_target_fps(&self) -> u32 {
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
        effective_drive_target_fps(inputs, self.settings.target_fps)
    }

    pub fn clear_text_focus(&mut self) {
        self.clipboard_search_focused = false;
        self.task_input_focused = false;
        self.note_editor_focused = false;
    }

    pub fn has_text_input_focus(&self) -> bool {
        self.lookup_open
            || (self.expanded
                && ((self.active_tab == TAB_CLIPBOARD && self.clipboard_search_focused)
                    || (self.active_tab == TAB_PLAN
                        && (self.task_input_focused || self.note_editor_focused))))
    }

    pub fn sync_lyrics_for_current_track(&mut self, force: bool) -> Option<UiAction> {
        if !self.settings.lyrics_enabled {
            self.last_lyrics_track_key.clear();
            if self.snapshots.lyrics.status != LyricsStatus::Disabled {
                self.snapshots.lyrics = crate::lyrics::LyricsSnapshot {
                    status: LyricsStatus::Disabled,
                    status_note: "Lyrics off (enable in Style > Options)".to_owned(),
                    ..Default::default()
                };
                self.needs_repaint = true;
            }
            return None;
        }
        let title = self.snapshots.media.title.trim();
        if title.is_empty() {
            self.last_lyrics_track_key.clear();
            if self.snapshots.lyrics.status != LyricsStatus::Unavailable {
                self.snapshots.lyrics = crate::lyrics::LyricsSnapshot {
                    status: LyricsStatus::Unavailable,
                    status_note: "Play a track to fetch lyrics".to_owned(),
                    ..Default::default()
                };
                self.needs_repaint = true;
            }
            return None;
        }
        let key = lyrics::track_key(
            title,
            &self.snapshots.media.artist,
            &self.snapshots.media.album_title,
            self.snapshots.media.duration_ms,
        );
        if !force && key == self.last_lyrics_track_key {
            return None;
        }
        self.last_lyrics_track_key = key.clone();
        self.lyrics_plain_scroll = 0;
        self.snapshots.lyrics = crate::lyrics::LyricsSnapshot {
            track_key: key,
            status: LyricsStatus::Loading,
            status_note: "Fetching lyrics from lrclib.net...".to_owned(),
            ..Default::default()
        };
        self.needs_repaint = true;
        Some(UiAction::FetchLyrics {
            title: title.to_owned(),
            artist: self.snapshots.media.artist.clone(),
            album: self.snapshots.media.album_title.clone(),
            duration_ms: self.snapshots.media.duration_ms,
            force,
        })
    }

    fn reload_tasks_from_text(&mut self, text: String) {
        self.tasks_text = text;
        self.tasks_rows = parse_checklist_rows(&self.tasks_text);
        self.tasks_queue.replace_from_text(&self.tasks_text);
        self.needs_repaint = true;
    }

    fn persist_tasks(&mut self) {
        if self.tasks_load_error {
            return;
        }
        match save_tasks_text(&self.tasks_text) {
            Ok(()) => self.task_status_msg.clear(),
            Err(err) => self.task_status_msg = err,
        }
    }

    fn persist_notes(&mut self) {
        if let Err(err) = self
            .notes_store
            .save_to(&crate::notes_store::notes_file_path())
        {
            self.note_status_msg = err;
        } else {
            self.note_status_msg = "Saved to notes.txt".to_owned();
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
        } else if self.active_tab == TAB_MEDIA && self.media_lyrics_view {
            let max_scroll = self.snapshots.lyrics.lines.len().saturating_sub(4);
            let next = (self.lyrics_plain_scroll as i32 - delta_lines).clamp(0, max_scroll as i32)
                as usize;
            if next != self.lyrics_plain_scroll {
                self.lyrics_plain_scroll = next;
                self.needs_repaint = true;
                return true;
            }
        } else if self.active_tab == TAB_PLAN && self.plan_page == PLAN_PAGE_TASKS {
            let max_scroll = self.tasks_rows.len().saturating_sub(4);
            let next =
                (self.tasks_scroll as i32 - delta_lines).clamp(0, max_scroll as i32) as usize;
            if next != self.tasks_scroll {
                self.tasks_scroll = next;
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

    pub fn on_text_char(&mut self, ch: char) -> bool {
        if self.lookup_open {
            return self.on_lookup_char(ch);
        }
        if !self.expanded || ch.is_control() {
            return false;
        }
        if self.active_tab == TAB_CLIPBOARD && self.clipboard_search_focused {
            if self.clipboard_search_query.chars().count() < 40 {
                self.clipboard_search_query.push(ch);
                self.needs_repaint = true;
            }
            return true;
        }
        if self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_TASKS
            && self.task_input_focused
        {
            if self.task_input.chars().count() < 100 {
                self.task_input.push(ch);
                self.needs_repaint = true;
            }
            return true;
        }
        if self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_NOTES
            && self.note_editor_focused
        {
            if let Some(note) = self.notes_store.notes.get(self.selected_note_idx) {
                let mut next_body = note.body.clone();
                next_body.push(ch);
                if self
                    .notes_store
                    .update_note(self.selected_note_idx, &next_body)
                    .is_ok()
                {
                    self.persist_notes();
                    self.needs_repaint = true;
                }
            }
            return true;
        }
        false
    }

    pub fn on_text_backspace(&mut self) -> bool {
        if self.lookup_open {
            return self.on_lookup_backspace();
        }
        if !self.expanded {
            return false;
        }
        if self.active_tab == TAB_CLIPBOARD && self.clipboard_search_focused {
            if self.clipboard_search_query.pop().is_some() {
                self.needs_repaint = true;
            }
            return true;
        }
        if self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_TASKS
            && self.task_input_focused
        {
            if self.task_input.pop().is_some() {
                self.needs_repaint = true;
            }
            return true;
        }
        if self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_NOTES
            && self.note_editor_focused
        {
            if let Some(note) = self.notes_store.notes.get(self.selected_note_idx) {
                let mut next_body = note.body.clone();
                if next_body.pop().is_some()
                    && self
                        .notes_store
                        .update_note(self.selected_note_idx, &next_body)
                        .is_ok()
                {
                    self.persist_notes();
                    self.needs_repaint = true;
                }
            }
            return true;
        }
        false
    }

    pub fn on_text_enter(&mut self) -> Vec<UiAction> {
        if self.lookup_open {
            return self.submit_lookup();
        }
        if self.expanded
            && self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_TASKS
            && self.task_input_focused
        {
            self.commit_task_input();
            return Vec::new();
        }
        if self.expanded
            && self.active_tab == TAB_PLAN
            && self.plan_page == PLAN_PAGE_NOTES
            && self.note_editor_focused
            && let Some(note) = self.notes_store.notes.get(self.selected_note_idx)
        {
            let mut next_body = note.body.clone();
            next_body.push('\n');
            if self
                .notes_store
                .update_note(self.selected_note_idx, &next_body)
                .is_ok()
            {
                self.persist_notes();
                self.needs_repaint = true;
            }
        }
        Vec::new()
    }

    pub fn on_text_escape(&mut self) -> bool {
        if self.lookup_open {
            self.lookup_open = false;
            self.needs_repaint = true;
            return true;
        }
        if self.has_text_input_focus() {
            self.clear_text_focus();
            self.needs_repaint = true;
            return true;
        }
        false
    }

    fn commit_task_input(&mut self) {
        if self.tasks_load_error {
            self.task_status_msg = "Refusing to modify unreadable tasks.txt".to_owned();
            return;
        }
        let now_u64 = now_unix_epoch_seconds().max(0) as u64;
        let due_epoch = match self.task_due_preset {
            1 => Some(now_u64 + 15 * 60),
            2 => Some(now_u64 + 60 * 60),
            3 => Some(now_u64 + 24 * 60 * 60),
            _ => None,
        };
        let res = if let Some(edit_line) = self.task_editing_line {
            update_task_line(&self.tasks_text, edit_line, &self.task_input, due_epoch)
        } else {
            add_task_line(&self.tasks_text, &self.task_input, due_epoch)
        };
        match res {
            Ok(next) => {
                self.task_input.clear();
                self.task_editing_line = None;
                self.task_input_focused = false;
                self.reload_tasks_from_text(next);
                self.persist_tasks();
            }
            Err(err) => {
                self.task_status_msg = err.to_owned();
            }
        }
        self.needs_repaint = true;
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
        if self.water_reminder.poll_due_once(now) {
            self.pending_actions.push(UiAction::NotifyTimerAlert {
                title: "Water Reminder".to_owned(),
                body: format!(
                    "Time to hydrate ({}m interval)",
                    self.water_reminder.interval_minutes()
                ),
            });
            self.needs_repaint = true;
        }
        if !self.tasks_load_error {
            let due_tasks = self.tasks_queue.poll_due(now_unix_epoch_seconds());
            if let Some(first) = due_tasks.first() {
                let body = if due_tasks.len() > 1 {
                    format!("{} (+{} more due)", first.title, due_tasks.len() - 1)
                } else {
                    first.title.clone()
                };
                self.pending_actions.push(UiAction::NotifyTimerAlert {
                    title: "Task Reminder".to_owned(),
                    body,
                });
                self.needs_repaint = true;
            }
        }
        let timer_sec = match self.timer_mode {
            TIMER_MODE_STOPWATCH => self.stopwatch.elapsed_seconds(now),
            TIMER_MODE_POMODORO => self.pomodoro.remaining_seconds(now),
            TIMER_MODE_WATER => self.water_reminder.remaining_seconds(now),
            _ => self.countdown.remaining_seconds(now),
        };
        let timer_active = self.countdown.is_running()
            || self.stopwatch.is_running()
            || self.pomodoro.is_running()
            || self.water_reminder.is_running();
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
        let water_rem = self.water_reminder.remaining_seconds(now);
        let water_run = self.water_reminder.is_running();
        let water_due = self.water_reminder.is_due();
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
            media_lyrics_view: self.media_lyrics_view,
            lyrics_plain_scroll: self.lyrics_plain_scroll,
            clipboard_filter: self.clipboard_filter,
            clipboard_search_focused: self.clipboard_search_focused,
            clipboard_search_query: &self.clipboard_search_query,
            plan_page: self.plan_page,
            tasks_rows: &self.tasks_rows,
            tasks_scroll: self.tasks_scroll,
            task_input: &self.task_input,
            task_input_focused: self.task_input_focused,
            task_due_preset: self.task_due_preset,
            task_editing_line: self.task_editing_line,
            task_status_msg: &self.task_status_msg,
            notes_store: &self.notes_store,
            selected_note_idx: self.selected_note_idx,
            note_editor_focused: self.note_editor_focused,
            note_status_msg: &self.note_status_msg,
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
            water_seconds: water_rem,
            water_running: water_run,
            water_due,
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
            self.clear_text_focus();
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
            TAB_TIMER => self.handle_timer_click(x, y, &mut actions),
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
        if self.media_lyrics_view {
            if MEDIA_LYR_BACK_BUTTON.contains(x, y) {
                self.media_lyrics_view = false;
                return;
            }
            if MEDIA_LYR_ENABLE_BUTTON.contains(x, y) {
                self.settings.lyrics_enabled = !self.settings.lyrics_enabled;
                actions.push(UiAction::SaveSettings(self.settings.clone()));
                if let Some(act) = self.sync_lyrics_for_current_track(true) {
                    actions.push(act);
                }
                return;
            }
            if MEDIA_LYR_OFFSET_DOWN_BUTTON.contains(x, y) {
                self.settings.lyrics_offset_ms =
                    (self.settings.lyrics_offset_ms - 250).clamp(-3000, 3000);
                actions.push(UiAction::SaveSettings(self.settings.clone()));
                return;
            }
            if MEDIA_LYR_OFFSET_UP_BUTTON.contains(x, y) {
                self.settings.lyrics_offset_ms =
                    (self.settings.lyrics_offset_ms + 250).clamp(-3000, 3000);
                actions.push(UiAction::SaveSettings(self.settings.clone()));
                return;
            }
            if MEDIA_LYR_REFRESH_BUTTON.contains(x, y) {
                if let Some(act) = self.sync_lyrics_for_current_track(true) {
                    actions.push(act);
                }
                return;
            }
            if MEDIA_LYR_SCROLL_UP_BUTTON.contains(x, y) {
                self.lyrics_plain_scroll = self.lyrics_plain_scroll.saturating_sub(1);
                return;
            }
            if MEDIA_LYR_SCROLL_DOWN_BUTTON.contains(x, y) {
                let max_s = self.snapshots.lyrics.lines.len().saturating_sub(4);
                self.lyrics_plain_scroll = (self.lyrics_plain_scroll + 1).min(max_s);
                return;
            }
            if (260..=288).contains(&y) {
                if (20..=164).contains(&x) {
                    actions.push(UiAction::MediaTransport(TransportAction::Previous));
                } else if (176..=320).contains(&x) {
                    actions.push(UiAction::MediaTransport(TransportAction::TogglePlayback));
                } else if (332..=476).contains(&x) {
                    actions.push(UiAction::MediaTransport(TransportAction::Next));
                }
            }
            return;
        }

        if MEDIA_LYRICS_BUTTON.contains(x, y) {
            self.media_lyrics_view = true;
            if let Some(act) = self.sync_lyrics_for_current_track(false) {
                actions.push(act);
            }
            return;
        }
        if (92..=118).contains(&y) {
            if MEDIA_AUTO_BUTTON.contains(x, y) {
                actions.push(UiAction::MediaSelectSource(None));
            } else if (158..=244).contains(&x)
                && let Some(src) = self.snapshots.media.sources.first()
            {
                actions.push(UiAction::MediaSelectSource(Some(src.aumid.clone())));
            } else if (250..=336).contains(&x)
                && let Some(src) = self.snapshots.media.sources.get(1)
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
            self.clipboard_search_focused = false;
            let next = !self.snapshots.clipboard.enabled;
            self.settings.clipboard_enabled = next;
            self.snapshots.clipboard.enabled = next;
            actions.push(UiAction::ToggleClipboardCapture(next));
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return;
        }
        if CLIP_IMAGES_BUTTON.contains(x, y) {
            self.clipboard_search_focused = false;
            let next = !self.snapshots.clipboard.images_enabled;
            self.settings.clipboard_images_enabled = next;
            self.snapshots.clipboard.images_enabled = next;
            actions.push(UiAction::ToggleClipboardImages(next));
            actions.push(UiAction::SaveSettings(self.settings.clone()));
            return;
        }
        if !self.clipboard_search_query.is_empty() && CLIP_SEARCH_CLEAR_BUTTON.contains(x, y) {
            self.clipboard_search_query.clear();
            self.clipboard_search_focused = true;
            return;
        }
        if CLIP_SEARCH_BOX.contains(x, y) {
            self.clipboard_search_focused = true;
            self.pinned = true;
            return;
        }
        self.clipboard_search_focused = false;
        if CLIP_CLEAR_BUTTON.contains(x, y) {
            actions.push(UiAction::ClipboardClear);
            return;
        }
        if CLIP_FILTER_ALL_BUTTON.contains(x, y) {
            self.clipboard_filter = ClipboardFilterKind::All;
            return;
        }
        if CLIP_FILTER_TEXT_BUTTON.contains(x, y) {
            self.clipboard_filter = ClipboardFilterKind::Text;
            return;
        }
        if CLIP_FILTER_IMAGES_BUTTON.contains(x, y) {
            self.clipboard_filter = ClipboardFilterKind::Images;
            return;
        }
        if CLIP_FILTER_PINNED_BUTTON.contains(x, y) {
            self.clipboard_filter = ClipboardFilterKind::Pinned;
            return;
        }

        let filtered_pinned = filter_clips(
            &self.snapshots.clipboard.pinned,
            &self.clipboard_search_query,
        );
        let filtered_items = filter_clips(
            &self.snapshots.clipboard.items,
            &self.clipboard_search_query,
        );
        let show_pin = matches!(
            self.clipboard_filter,
            ClipboardFilterKind::All | ClipboardFilterKind::Pinned
        ) && !filtered_pinned.is_empty();
        if show_pin && (146..=168).contains(&y) {
            let orig_pin_idx = filtered_pinned[0].0;
            if x >= 440 {
                actions.push(UiAction::ClipboardUnpinText(orig_pin_idx));
            } else {
                actions.push(UiAction::ClipboardCopyPinned(orig_pin_idx));
            }
            return;
        }
        let show_text = matches!(
            self.clipboard_filter,
            ClipboardFilterKind::All | ClipboardFilterKind::Text
        );
        let show_img = matches!(
            self.clipboard_filter,
            ClipboardFilterKind::All | ClipboardFilterKind::Images
        );
        let list_top = if show_pin { 174 } else { 146 };
        if (list_top..=268).contains(&y) {
            if show_img && !self.snapshots.clipboard.images.is_empty() && (y >= 220 || !show_text) {
                if x >= 440 {
                    actions.push(UiAction::ClipboardDeleteImage(0));
                } else {
                    actions.push(UiAction::ClipboardCopyImage(0));
                }
                return;
            }
            if show_text {
                let vis_row = ((y - list_top) / 24) as usize;
                if let Some((orig_idx, _)) = filtered_items.get(vis_row) {
                    if x >= 440 {
                        actions.push(UiAction::ClipboardDeleteText(*orig_idx));
                    } else if x >= 400 {
                        actions.push(UiAction::ClipboardPinText(*orig_idx));
                    } else {
                        actions.push(UiAction::ClipboardCopyText(*orig_idx));
                    }
                }
            }
        }
    }

    fn handle_timer_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        let now = Instant::now();
        if (92..=120).contains(&y) {
            let mode = match x {
                20..=128 => Some(TIMER_MODE_COUNTDOWN),
                136..=244 => Some(TIMER_MODE_STOPWATCH),
                252..=360 => Some(TIMER_MODE_POMODORO),
                368..=476 => Some(TIMER_MODE_WATER),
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
        } else if self.timer_mode == TIMER_MODE_WATER {
            if WATER_TOGGLE_BUTTON.contains(x, y) {
                let next = !self.settings.water_reminder_enabled;
                self.settings.water_reminder_enabled = next;
                self.water_reminder.ensure_enabled(next, now);
                actions.push(UiAction::SaveSettings(self.settings.clone()));
            } else if WATER_INTERVAL_BUTTON.contains(x, y) {
                let next_min = next_water_interval_minutes(self.settings.water_interval_minutes);
                self.settings.water_interval_minutes = next_min;
                self.water_reminder.set_interval_minutes(next_min, now);
                actions.push(UiAction::SaveSettings(self.settings.clone()));
            } else if WATER_RESET_BUTTON.contains(x, y) {
                self.water_reminder.reset();
                if self.settings.water_reminder_enabled {
                    self.water_reminder.ensure_enabled(true, now);
                }
            } else if WATER_PRIMARY_BUTTON.contains(x, y) {
                if self.water_reminder.is_due() {
                    self.water_reminder
                        .dismiss(now, self.settings.water_reminder_enabled);
                } else {
                    self.water_reminder.toggle(now);
                }
            } else if WATER_SNOOZE_BUTTON.contains(x, y) {
                self.settings.water_reminder_enabled = true;
                self.water_reminder.snooze(10, now);
                actions.push(UiAction::SaveSettings(self.settings.clone()));
            }
        }
    }

    fn handle_plan_click(&mut self, x: i32, y: i32, actions: &mut Vec<UiAction>) {
        if PLAN_CALENDAR_BUTTON.contains(x, y) {
            self.plan_page = PLAN_PAGE_CALENDAR;
            self.clear_text_focus();
            return;
        }
        if PLAN_TASKS_BUTTON.contains(x, y) {
            self.plan_page = PLAN_PAGE_TASKS;
            self.note_editor_focused = false;
            return;
        }
        if PLAN_NOTES_BUTTON.contains(x, y) {
            self.plan_page = PLAN_PAGE_NOTES;
            self.task_input_focused = false;
            return;
        }

        if self.plan_page == PLAN_PAGE_CALENDAR {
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
            } else if PLAN_SUMMARY_TASKS_BUTTON.contains(x, y) {
                self.plan_page = PLAN_PAGE_TASKS;
            }
            return;
        }

        if self.plan_page == PLAN_PAGE_TASKS {
            if TASK_INPUT_BOX.contains(x, y) {
                self.task_input_focused = true;
                self.pinned = true;
                return;
            }
            self.task_input_focused = false;
            if TASK_DUE_PRESET_BUTTON.contains(x, y) {
                self.task_due_preset = (self.task_due_preset + 1) % 4;
                return;
            }
            if TASK_ADD_SAVE_BUTTON.contains(x, y) {
                self.commit_task_input();
                return;
            }
            if TASK_CLEAR_DONE_BUTTON.contains(x, y) {
                if !self.tasks_load_error {
                    let mut next = self.tasks_text.clone();
                    let completed_lines: Vec<usize> = self
                        .tasks_rows
                        .iter()
                        .filter(|r| r.completed)
                        .map(|r| r.line_index)
                        .rev()
                        .collect();
                    for idx in completed_lines {
                        if let Some(updated) = delete_task_line(&next, idx) {
                            next = updated;
                        }
                    }
                    self.task_editing_line = None;
                    self.reload_tasks_from_text(next);
                    self.persist_tasks();
                }
                return;
            }
            if (150..=260).contains(&y) && (20..=476).contains(&x) {
                let ordered = sorted_open_then_done_rows(&self.tasks_rows);
                let vis_idx = ((y - 150) / 28) as usize;
                if let Some(row) = ordered.get(self.tasks_scroll + vis_idx) {
                    let line_idx = row.line_index;
                    if x < 48 {
                        if let Some(updated) = toggle_checklist_line(&self.tasks_text, line_idx) {
                            self.reload_tasks_from_text(updated);
                            self.persist_tasks();
                        }
                    } else if (342..=386).contains(&x) {
                        let now_u64 = now_unix_epoch_seconds().max(0) as u64;
                        if let Ok(updated) =
                            postpone_task_line(&self.tasks_text, line_idx, now_u64, 15 * 60)
                        {
                            self.reload_tasks_from_text(updated);
                            self.persist_tasks();
                        }
                    } else if (390..=432).contains(&x) || x < 340 {
                        self.task_input = row.title.clone();
                        self.task_editing_line = Some(line_idx);
                        self.task_input_focused = true;
                        self.pinned = true;
                    } else if x >= 436
                        && let Some(updated) = delete_task_line(&self.tasks_text, line_idx)
                    {
                        self.task_editing_line = None;
                        self.reload_tasks_from_text(updated);
                        self.persist_tasks();
                    }
                }
            }
            return;
        }

        if self.plan_page == PLAN_PAGE_NOTES {
            if NOTE_NEW_BUTTON.contains(x, y) {
                let next_num = self.notes_store.notes.len() + 1;
                if let Ok(idx) = self
                    .notes_store
                    .create_note(&format!("Note {next_num}"), "New note")
                {
                    self.selected_note_idx = idx;
                    self.note_editor_focused = true;
                    self.pinned = true;
                    self.persist_notes();
                }
                return;
            }
            if NOTE_DEL_BUTTON.contains(x, y) {
                if self.notes_store.delete_note(self.selected_note_idx) {
                    if self.selected_note_idx >= self.notes_store.notes.len()
                        && self.selected_note_idx > 0
                    {
                        self.selected_note_idx -= 1;
                    }
                    self.note_editor_focused = false;
                    self.persist_notes();
                }
                return;
            }
            if (118..=258).contains(&y) && (20..=160).contains(&x) {
                let row = ((y - 118) / 28) as usize;
                if row < self.notes_store.notes.len() {
                    self.selected_note_idx = row;
                    self.note_editor_focused = false;
                }
                return;
            }
            if NOTE_EDITOR_BOX.contains(x, y) {
                if self.notes_store.notes.is_empty()
                    && let Ok(idx) = self.notes_store.create_note("Quick Note", " ")
                {
                    self.selected_note_idx = idx;
                    let _ = self.notes_store.update_note(0, "");
                }
                self.note_editor_focused = true;
                self.pinned = true;
                return;
            }
            self.note_editor_focused = false;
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
                } else if STYLE_LYRICS_BUTTON.contains(x, y) {
                    self.settings.lyrics_enabled = !self.settings.lyrics_enabled;
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                    if let Some(act) = self.sync_lyrics_for_current_track(true) {
                        actions.push(act);
                    }
                } else if STYLE_WATER_BUTTON.contains(x, y) {
                    let next = !self.settings.water_reminder_enabled;
                    self.settings.water_reminder_enabled = next;
                    self.water_reminder.ensure_enabled(next, Instant::now());
                    actions.push(UiAction::SaveSettings(self.settings.clone()));
                } else if STYLE_AGENTS_BUTTON.contains(x, y) {
                    self.settings.agents_enabled = !self.settings.agents_enabled;
                    if !self.settings.agents_enabled {
                        self.snapshots.agents = crate::agents::AgentsSnapshot::default();
                    } else {
                        actions.push(UiAction::RefreshAgents);
                    }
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
    fn controller_supports_lyrics_water_clipboard_filter_and_tasks_notes() {
        use crate::layout::{
            CLIP_FILTER_PINNED_BUTTON, CLIP_SEARCH_BOX, MEDIA_LYR_ENABLE_BUTTON,
            MEDIA_LYRICS_BUTTON, NOTE_EDITOR_BOX, PLAN_NOTES_BUTTON, PLAN_TASKS_BUTTON,
            STYLE_AGENTS_BUTTON, STYLE_LYRICS_BUTTON, STYLE_PAGE_OPTIONS, STYLE_WATER_BUTTON,
            TAB_MEDIA, TAB_PLAN, TAB_SETTINGS, TAB_TIMER, TIMER_MODE_WATER, WATER_INTERVAL_BUTTON,
            WATER_PRIMARY_BUTTON, WATER_SNOOZE_BUTTON, WATER_TOGGLE_BUTTON,
        };
        use crate::models::ClipboardFilterKind;

        let mut ctrl = IslandController::new(Settings::default(), Vec::new(), false);
        ctrl.set_expanded(true);

        // 1. Media Lyrics View & Opt-In Toggle
        ctrl.set_active_tab(TAB_MEDIA);
        ctrl.snapshots.media.title = "Track A".into();
        let _ = ctrl.on_click(MEDIA_LYRICS_BUTTON.x + 5, MEDIA_LYRICS_BUTTON.y + 5);
        assert!(ctrl.media_lyrics_view);
        let acts = ctrl.on_click(MEDIA_LYR_ENABLE_BUTTON.x + 5, MEDIA_LYR_ENABLE_BUTTON.y + 5);
        assert!(ctrl.settings.lyrics_enabled);
        assert!(
            acts.iter()
                .any(|a| matches!(a, UiAction::FetchLyrics { .. }))
        );

        // 2. Water Reminder enable, interval, due notification (single fire), snooze, dismiss
        ctrl.set_active_tab(TAB_TIMER);
        let _ = ctrl.on_click(380, 100); // WATER mode
        assert_eq!(ctrl.timer_mode, TIMER_MODE_WATER);
        let _ = ctrl.on_click(WATER_TOGGLE_BUTTON.x + 5, WATER_TOGGLE_BUTTON.y + 5);
        assert!(ctrl.settings.water_reminder_enabled);
        assert!(ctrl.water_reminder.is_running());
        let _ = ctrl.on_click(WATER_INTERVAL_BUTTON.x + 5, WATER_INTERVAL_BUTTON.y + 5);
        assert_eq!(ctrl.settings.water_interval_minutes, 90);
        let _ = ctrl.on_click(WATER_SNOOZE_BUTTON.x + 5, WATER_SNOOZE_BUTTON.y + 5);
        assert!(!ctrl.water_reminder.is_due());
        assert!(
            ctrl.water_reminder
                .remaining_seconds(std::time::Instant::now())
                <= 600
        );
        assert!(
            ctrl.water_reminder
                .poll_due_once(std::time::Instant::now() + std::time::Duration::from_secs(700))
        );
        assert!(
            !ctrl
                .water_reminder
                .poll_due_once(std::time::Instant::now() + std::time::Duration::from_secs(800))
        );
        let _ = ctrl.on_click(WATER_PRIMARY_BUTTON.x + 5, WATER_PRIMARY_BUTTON.y + 5);
        assert!(!ctrl.water_reminder.is_due());

        // 3. Clipboard Search + Filter
        ctrl.set_active_tab(TAB_CLIPBOARD);
        ctrl.snapshots.clipboard.enabled = true;
        ctrl.snapshots.clipboard.items = vec!["Alpha token".into(), "Beta note".into()];
        let _ = ctrl.on_click(CLIP_SEARCH_BOX.x + 10, CLIP_SEARCH_BOX.y + 10);
        assert!(ctrl.clipboard_search_focused);
        assert!(ctrl.on_text_char('b'));
        assert!(ctrl.on_text_char('e'));
        assert_eq!(ctrl.clipboard_search_query, "be");
        let _ = ctrl.on_click(
            CLIP_FILTER_PINNED_BUTTON.x + 5,
            CLIP_FILTER_PINNED_BUTTON.y + 5,
        );
        assert_eq!(ctrl.clipboard_filter, ClipboardFilterKind::Pinned);

        // 4. Plan Tasks & Notes inline typing + toggling
        ctrl.set_active_tab(TAB_PLAN);
        let _ = ctrl.on_click(PLAN_TASKS_BUTTON.x + 5, PLAN_TASKS_BUTTON.y + 5);
        assert_eq!(ctrl.plan_page, crate::layout::PLAN_PAGE_TASKS);
        let _ = ctrl.on_click(PLAN_NOTES_BUTTON.x + 5, PLAN_NOTES_BUTTON.y + 5);
        assert_eq!(ctrl.plan_page, crate::layout::PLAN_PAGE_NOTES);
        let _ = ctrl.on_click(NOTE_EDITOR_BOX.x + 10, NOTE_EDITOR_BOX.y + 10);
        assert!(ctrl.note_editor_focused);

        // 5. Options toggles
        ctrl.set_active_tab(TAB_SETTINGS);
        ctrl.style_page = STYLE_PAGE_OPTIONS;
        let _ = ctrl.on_click(STYLE_LYRICS_BUTTON.x + 5, STYLE_LYRICS_BUTTON.y + 5);
        assert!(!ctrl.settings.lyrics_enabled);
        let _ = ctrl.on_click(STYLE_WATER_BUTTON.x + 5, STYLE_WATER_BUTTON.y + 5);
        assert!(!ctrl.settings.water_reminder_enabled);
        let acts = ctrl.on_click(STYLE_AGENTS_BUTTON.x + 5, STYLE_AGENTS_BUTTON.y + 5);
        assert!(ctrl.settings.agents_enabled);
        assert!(acts.iter().any(|a| matches!(a, UiAction::RefreshAgents)));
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
