use crate::i18n::Language;
use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlayShape {
    #[default]
    Pill,
    Rounded,
    Square,
    Notch,
    Floating,
}

impl OverlayShape {
    pub fn next(self) -> Self {
        match self {
            Self::Pill => Self::Rounded,
            Self::Rounded => Self::Square,
            Self::Square => Self::Notch,
            Self::Notch => Self::Floating,
            Self::Floating => Self::Pill,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pill => "PILL",
            Self::Rounded => "ROUNDED",
            Self::Square => "SQUARE",
            Self::Notch => "NOTCH",
            Self::Floating => "FLOATING",
        }
    }

    pub fn top_offset_dip(self) -> i32 {
        match self {
            Self::Notch => 0,
            Self::Floating => 18,
            Self::Pill | Self::Rounded | Self::Square => 14,
        }
    }

    pub fn corner_radius_dip(self) -> i32 {
        match self {
            Self::Pill => 48,
            Self::Rounded | Self::Floating => 24,
            Self::Notch => 28,
            Self::Square => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MonitorFollowMode {
    #[default]
    ForegroundWindow,
    MouseCursor,
}

impl MonitorFollowMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::ForegroundWindow => Self::MouseCursor,
            Self::MouseCursor => Self::ForegroundWindow,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ForegroundWindow => "FOREGROUND APP",
            Self::MouseCursor => "MOUSE CURSOR",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentMode {
    #[default]
    AutoMedia,
    Theme,
    System,
}

impl AccentMode {
    pub fn next(self) -> Self {
        match self {
            Self::AutoMedia => Self::Theme,
            Self::Theme => Self::System,
            Self::System => Self::AutoMedia,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AutoMedia => "AUTO ART",
            Self::Theme => "THEME",
            Self::System => "SYSTEM",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropMaterial {
    #[default]
    None,
    Blur,
    Acrylic,
}

impl BackdropMaterial {
    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Blur,
            Self::Blur => Self::Acrylic,
            Self::Acrylic => Self::None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "SOLID",
            Self::Blur => "BLUR",
            Self::Acrylic => "ACRYLIC",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpectrumStyle {
    #[default]
    Bars,
    Orb,
    Led,
    Off,
}

impl SpectrumStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Bars => Self::Orb,
            Self::Orb => Self::Led,
            Self::Led => Self::Off,
            Self::Off => Self::Bars,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "BARS",
            Self::Orb => "ORB",
            Self::Led => "LED",
            Self::Off => "OFF",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgePosition {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl EdgePosition {
    pub fn next(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Left,
            Self::Left => Self::Right,
            Self::Right => Self::Top,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Top => "TOP EDGE",
            Self::Bottom => "BOTTOM EDGE",
            Self::Left => "LEFT EDGE",
            Self::Right => "RIGHT EDGE",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimatedBackground {
    Always,
    #[default]
    ActiveOnly,
    Off,
}

impl AnimatedBackground {
    pub fn next(self) -> Self {
        match self {
            Self::ActiveOnly => Self::Always,
            Self::Always => Self::Off,
            Self::Off => Self::ActiveOnly,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ActiveOnly => "ANIMATED BG: ACTIVE",
            Self::Always => "ANIMATED BG: ALWAYS",
            Self::Off => "ANIMATED BG: OFF",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationStyle {
    #[default]
    Fluid,
    Bouncy,
    Snappy,
    Minimal,
}

impl AnimationStyle {
    pub fn next(self) -> Self {
        match self {
            Self::Fluid => Self::Bouncy,
            Self::Bouncy => Self::Snappy,
            Self::Snappy => Self::Minimal,
            Self::Minimal => Self::Fluid,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fluid => "FLUID",
            Self::Bouncy => "BOUNCY",
            Self::Snappy => "SNAPPY",
            Self::Minimal => "MINIMAL",
        }
    }

    pub fn spring_params(self) -> (f32, f32) {
        match self {
            // Critically damped silky spring for crisp, tear-free open/close morphs.
            Self::Fluid => (400.0, 39.5),
            Self::Bouncy => (360.0, 22.0),
            Self::Snappy => (540.0, 46.5),
            Self::Minimal => (680.0, 56.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollapsedPillMode {
    #[default]
    ClockMedia,
    Telemetry,
    NetSpeed,
    Weather,
    Battery,
}

impl CollapsedPillMode {
    pub const ALL: [Self; 5] = [
        Self::ClockMedia,
        Self::Telemetry,
        Self::NetSpeed,
        Self::Weather,
        Self::Battery,
    ];

    pub fn next(self) -> Self {
        match self {
            Self::ClockMedia => Self::NetSpeed,
            Self::NetSpeed => Self::Telemetry,
            Self::Telemetry => Self::Weather,
            Self::Weather => Self::Battery,
            Self::Battery => Self::ClockMedia,
        }
    }

    pub const fn shows_media(self) -> bool {
        matches!(self, Self::ClockMedia)
    }

    pub const fn shows_clock(self) -> bool {
        matches!(self, Self::ClockMedia | Self::Weather)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ClockMedia => "Time & Media",
            Self::NetSpeed => "Net Speed",
            Self::Telemetry => "CPU / GPU / RAM",
            Self::Weather => "Time & Weather",
            Self::Battery => "Battery",
        }
    }
}

pub const SCALE_PRESETS: [u32; 4] = [85, 100, 115, 130];
pub const TOP_GAP_PRESETS: [i32; 4] = [10, 14, 18, 24];
pub const CURRENT_UI_VERSION: u32 = 6;

pub fn next_scale_percent(current: u32) -> u32 {
    for &step in &SCALE_PRESETS {
        if step > current {
            return step;
        }
    }
    SCALE_PRESETS[0]
}

pub fn next_top_gap_dip(current: i32) -> i32 {
    for &step in &TOP_GAP_PRESETS {
        if step > current {
            return step;
        }
    }
    TOP_GAP_PRESETS[0]
}

fn default_scale_percent() -> u32 {
    100
}

fn default_top_gap_dip() -> i32 {
    14
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedShortcut {
    pub label: String,
    pub target: String,
}

fn default_true() -> bool {
    true
}

fn default_target_fps() -> u32 {
    60
}

fn default_lyrics_offset_ms() -> i32 {
    450
}

fn default_lyrics_cache_mb() -> u32 {
    25
}

fn default_water_interval_minutes() -> u32 {
    60
}

pub const WATER_INTERVAL_PRESETS: [u32; 5] = [30, 45, 60, 90, 120];

pub fn next_water_interval_minutes(current: u32) -> u32 {
    for &step in &WATER_INTERVAL_PRESETS {
        if step > current {
            return step;
        }
    }
    WATER_INTERVAL_PRESETS[0]
}

pub fn dir() -> PathBuf {
    Settings::dir()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub shape: OverlayShape,
    pub accent_mode: AccentMode,
    pub backdrop_material: BackdropMaterial,
    pub spectrum_style: SpectrumStyle,
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub fullscreen_hidden: bool,
    pub clipboard_enabled: bool,
    pub clipboard_images_enabled: bool,
    pub notifications_enabled: bool,
    pub timer_alerts_enabled: bool,
    #[serde(default)]
    pub water_reminder_enabled: bool,
    #[serde(default = "default_water_interval_minutes")]
    pub water_interval_minutes: u32,
    pub reduced_motion: bool,
    pub click_through_collapsed: bool,
    pub follow_mode: MonitorFollowMode,
    pub language: Language,
    pub onboarding_completed: bool,
    #[serde(default = "default_target_fps")]
    pub target_fps: u32,
    pub lyrics_enabled: bool,
    #[serde(default = "default_lyrics_offset_ms")]
    pub lyrics_offset_ms: i32,
    #[serde(default = "default_lyrics_cache_mb")]
    pub lyrics_cache_max_mb: u32,
    pub weather_enabled: bool,
    pub weather_city: String,
    pub weather_fahrenheit: bool,
    pub game_overlay_enabled: bool,
    pub pill_mode: CollapsedPillMode,
    #[serde(default = "default_top_gap_dip")]
    pub top_gap_dip: i32,
    #[serde(default = "default_true")]
    pub quick_lookup_enabled: bool,
    #[serde(default = "default_true")]
    pub bluetooth_enabled: bool,
    #[serde(default = "default_true")]
    pub respect_dnd: bool,
    pub shelf_persist: bool,
    pub first_day_monday: bool,
    pub clock_24h: bool,
    pub edge: EdgePosition,
    #[serde(default = "default_true")]
    pub hover_open: bool,
    pub slim_on_maximized: bool,
    #[serde(default = "default_scale_percent")]
    pub scale_percent: u32,
    #[serde(default)]
    pub ui_version: u32,
    pub animation_style: AnimationStyle,
    #[serde(default)]
    pub animated_background: AnimatedBackground,
    pub agents_enabled: bool,
    pub focus_mode: bool,
    pub pinned_shortcuts: Vec<PinnedShortcut>,
    pub per_monitor_offsets: BTreeMap<String, i32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            shape: OverlayShape::default(),
            accent_mode: AccentMode::default(),
            backdrop_material: BackdropMaterial::default(),
            spectrum_style: SpectrumStyle::default(),
            start_with_windows: false,
            fullscreen_hidden: true,
            clipboard_enabled: false,
            clipboard_images_enabled: false,
            notifications_enabled: false,
            timer_alerts_enabled: false,
            water_reminder_enabled: false,
            water_interval_minutes: default_water_interval_minutes(),
            reduced_motion: false,
            click_through_collapsed: false,
            follow_mode: MonitorFollowMode::default(),
            language: Language::default(),
            onboarding_completed: false,
            target_fps: 60,
            lyrics_enabled: false,
            lyrics_offset_ms: 450,
            lyrics_cache_max_mb: 25,
            weather_enabled: false,
            weather_city: String::new(),
            weather_fahrenheit: false,
            game_overlay_enabled: false,
            pill_mode: CollapsedPillMode::default(),
            top_gap_dip: default_top_gap_dip(),
            quick_lookup_enabled: true,
            bluetooth_enabled: true,
            respect_dnd: true,
            shelf_persist: false,
            first_day_monday: false,
            clock_24h: false,
            edge: EdgePosition::default(),
            hover_open: true,
            slim_on_maximized: false,
            scale_percent: 100,
            ui_version: CURRENT_UI_VERSION,
            animation_style: AnimationStyle::default(),
            animated_background: AnimatedBackground::default(),
            agents_enabled: false,
            focus_mode: false,
            pinned_shortcuts: Vec::new(),
            per_monitor_offsets: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn dir() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir)
                .join("SuperiorIsland")
        }
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME")
                .filter(|v| !v.is_empty())
                .map(|home| {
                    PathBuf::from(home)
                        .join("Library")
                        .join("Application Support")
                })
                .unwrap_or_else(std::env::temp_dir)
                .join("SuperiorIsland")
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .or_else(|| {
                    std::env::var_os("HOME")
                        .filter(|v| !v.is_empty())
                        .map(|home| PathBuf::from(home).join(".config"))
                })
                .unwrap_or_else(std::env::temp_dir)
                .join("superior-island")
        }
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.json")
    }

    pub fn load() -> Self {
        Self::load_with_migration().0
    }

    pub fn load_with_migration() -> (Self, bool) {
        match std::fs::read(Self::path()) {
            Ok(bytes) => Self::from_bytes_with_migration(&bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (Self::default(), false),
            Err(error) => {
                eprintln!("Could not read SuperiorIsland settings: {error}");
                (Self::default(), false)
            }
        }
    }

    pub fn from_bytes_with_migration(bytes: &[u8]) -> (Self, bool) {
        match serde_json::from_slice::<Self>(bytes) {
            Ok(mut settings) => {
                let migrated = settings.migrate_legacy_defaults();
                (settings, migrated)
            }
            Err(error) => {
                eprintln!("Could not parse SuperiorIsland settings: {error}");
                (Self::default(), false)
            }
        }
    }

    pub fn effective_top_gap_dip(&self) -> i32 {
        match self.shape {
            OverlayShape::Notch => self.shape.top_offset_dip(),
            OverlayShape::Floating => self
                .top_gap_dip
                .max(self.shape.top_offset_dip())
                .clamp(6, 36),
            OverlayShape::Pill | OverlayShape::Rounded | OverlayShape::Square => {
                self.top_gap_dip.clamp(6, 36)
            }
        }
    }

    pub fn migrate_legacy_defaults(&mut self) -> bool {
        if self.ui_version >= CURRENT_UI_VERSION {
            return false;
        }
        if self.ui_version < 3 {
            self.hover_open = true;
            self.click_through_collapsed = false;
            self.game_overlay_enabled = false;
            self.pill_mode = CollapsedPillMode::ClockMedia;
            self.top_gap_dip = default_top_gap_dip();
            if self.shape == OverlayShape::Notch {
                self.shape = OverlayShape::Pill;
            }
        }
        if self.ui_version < 4 {
            self.animation_style = AnimationStyle::Fluid;
            let mapped = match self.theme.background {
                0x0C1322 => Some("liquid-glass"),
                0x090C14 => Some("midnight-obsidian"),
                0x061316 => Some("tokyo-night"),
                0x0A0A16 => Some("dracula"),
                0x0C091A => Some("rose-pine"),
                0x1A202B => Some("nord"),
                0x151521 => Some("catppuccin"),
                0x111317 => Some("midnight-slate"),
                0x151109 => Some("obsidian-gold"),
                0xECEFF5 => Some("obsidian-interface"),
                _ if self.theme.preset_name().is_none() => Some("liquid-glass"),
                _ => None,
            };
            if let Some(name) = mapped
                && let Some(fresh) = Theme::named(name)
            {
                self.theme = fresh;
            }
        }
        if self.ui_version < 5 {
            // Upgrade previous preview palettes and opaque v4 Liquid Glass to the 18 CSS palettes.
            let mapped = match self.theme.background {
                0x0B0F19 => Some("liquid-glass"),
                0x04070D => Some("midnight-obsidian"),
                0x1A1B26 => Some("tokyo-night"),
                0x282A36 => Some("dracula"),
                0x191724 => Some("rose-pine"),
                0x2E3440 => Some("nord"),
                0x1E1E2E => Some("catppuccin"),
                0x0F172A => Some("midnight-slate"),
                0x090909 => Some("obsidian-gold"),
                0x050607 => Some("obsidian-interface"),
                _ if self.theme.preset_name().is_none() => Some("liquid-glass"),
                _ => None,
            };
            if let Some(name) = mapped
                && let Some(fresh) = Theme::named(name)
            {
                self.theme = fresh;
            }
            if self.accent_mode == AccentMode::AutoMedia {
                self.accent_mode = AccentMode::Theme;
            }
            // Restore the smoother Fluid + Time & Weather + translucent Glass defaults after v4.
            if self.pill_mode == CollapsedPillMode::Telemetry {
                self.pill_mode = CollapsedPillMode::ClockMedia;
            }
            self.game_overlay_enabled = false;
            self.backdrop_material = BackdropMaterial::None;
            self.animation_style = AnimationStyle::Fluid;
        }
        if self.ui_version < 6 {
            let remap_removed = match self.theme.background {
                0x282A36 => Some("monokai"),
                0x191724 | 0x1E1E2E => Some("snowfall"),
                0x0C0C0E => Some("pitch-dark"),
                _ => None,
            };
            if let Some(name) = remap_removed
                && let Some(fresh) = Theme::named(name)
            {
                self.theme = fresh;
            }
            if self.clipboard_enabled {
                self.clipboard_images_enabled = true;
            }
        }
        self.ui_version = CURRENT_UI_VERSION;
        true
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(Self::dir())?;
        let bytes = serde_json::to_vec_pretty(self)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        std::fs::write(Self::path(), bytes)
    }

    pub fn monitor_offset_dip(&self, device_name: &str) -> i32 {
        self.per_monitor_offsets
            .get(device_name)
            .copied()
            .unwrap_or(0)
            .clamp(-400, 400)
    }

    pub fn adjust_monitor_offset_dip(&mut self, device_name: &str, delta_dip: i32) {
        if device_name.is_empty() {
            return;
        }
        let next = (self.monitor_offset_dip(device_name) + delta_dip).clamp(-400, 400);
        if next == 0 {
            self.per_monitor_offsets.remove(device_name);
        } else {
            self.per_monitor_offsets
                .insert(device_name.to_owned(), next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AccentMode, BackdropMaterial, MonitorFollowMode, OverlayShape, Settings, SpectrumStyle,
    };
    use crate::i18n::Language;

    #[test]
    fn missing_fields_in_existing_settings_use_privacy_safe_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.clipboard_enabled);
        assert!(!settings.clipboard_images_enabled);
        assert!(!settings.notifications_enabled);
        assert!(!settings.timer_alerts_enabled);
        assert!(!settings.water_reminder_enabled);
        assert_eq!(settings.water_interval_minutes, 60);
        assert!(!settings.lyrics_enabled);
        assert!(!settings.weather_enabled);
        assert!(!settings.shelf_persist);
        assert!(!settings.game_overlay_enabled);
        assert!(!settings.agents_enabled);
        assert!(settings.hover_open);
        assert!(!settings.slim_on_maximized);
        assert_eq!(settings.scale_percent, 100);
        assert_eq!(settings.top_gap_dip, 14);
        assert_eq!(settings.pill_mode, super::CollapsedPillMode::ClockMedia);
        assert_eq!(settings.animation_style, super::AnimationStyle::Fluid);
        assert!(!settings.focus_mode);
        assert_eq!(settings.edge, super::EdgePosition::Top);
        assert!(settings.bluetooth_enabled);
        assert!(settings.respect_dnd);
        assert!(settings.quick_lookup_enabled);
        assert!(settings.fullscreen_hidden);
        assert_eq!(settings.shape, OverlayShape::Pill);
        assert_eq!(settings.accent_mode, AccentMode::AutoMedia);
        assert_eq!(settings.backdrop_material, BackdropMaterial::None);
        assert_eq!(settings.spectrum_style, SpectrumStyle::Bars);
        assert_eq!(settings.follow_mode, MonitorFollowMode::ForegroundWindow);
        assert_eq!(settings.language, Language::En);
        assert_eq!(settings.target_fps, 60);
        assert_eq!(settings.lyrics_offset_ms, 450);
        assert_eq!(
            settings.animated_background,
            super::AnimatedBackground::ActiveOnly
        );
    }

    #[test]
    fn overlay_shape_selector_cycles_through_all_shapes() {
        assert_eq!(OverlayShape::Pill.next(), OverlayShape::Rounded);
        assert_eq!(OverlayShape::Rounded.next(), OverlayShape::Square);
        assert_eq!(OverlayShape::Square.next(), OverlayShape::Notch);
        assert_eq!(OverlayShape::Notch.next(), OverlayShape::Floating);
        assert_eq!(OverlayShape::Floating.next(), OverlayShape::Pill);
        assert_eq!(OverlayShape::Notch.top_offset_dip(), 0);
        assert!(OverlayShape::Floating.top_offset_dip() > OverlayShape::Pill.top_offset_dip());
    }

    #[test]
    fn new_style_selectors_cycle_cleanly() {
        assert_eq!(AccentMode::AutoMedia.next(), AccentMode::Theme);
        assert_eq!(AccentMode::Theme.next(), AccentMode::System);
        assert_eq!(AccentMode::System.next(), AccentMode::AutoMedia);

        assert_eq!(BackdropMaterial::None.next(), BackdropMaterial::Blur);
        assert_eq!(BackdropMaterial::Blur.next(), BackdropMaterial::Acrylic);
        assert_eq!(BackdropMaterial::Acrylic.next(), BackdropMaterial::None);

        assert_eq!(SpectrumStyle::Bars.next(), SpectrumStyle::Orb);
        assert_eq!(SpectrumStyle::Orb.next(), SpectrumStyle::Led);
        assert_eq!(SpectrumStyle::Led.next(), SpectrumStyle::Off);
        assert_eq!(SpectrumStyle::Off.next(), SpectrumStyle::Bars);

        assert_eq!(super::EdgePosition::Top.next(), super::EdgePosition::Bottom);
        assert_eq!(
            super::EdgePosition::Bottom.next(),
            super::EdgePosition::Left
        );
        assert_eq!(super::EdgePosition::Left.next(), super::EdgePosition::Right);
        assert_eq!(super::EdgePosition::Right.next(), super::EdgePosition::Top);

        assert_eq!(super::next_scale_percent(85), 100);
        assert_eq!(super::next_scale_percent(100), 115);
        assert_eq!(super::next_scale_percent(130), 85);
        assert_eq!(
            super::AnimationStyle::Fluid.next(),
            super::AnimationStyle::Bouncy
        );
    }

    #[test]
    fn per_monitor_offsets_are_clamped_and_pruned_when_zero() {
        let mut settings = Settings::default();
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", 120);
        assert_eq!(settings.monitor_offset_dip(r"\\.\DISPLAY1"), 120);
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", 500);
        assert_eq!(settings.monitor_offset_dip(r"\\.\DISPLAY1"), 400);
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", -400);
        assert!(!settings.per_monitor_offsets.contains_key(r"\\.\DISPLAY1"));
    }

    #[test]
    fn legacy_settings_migrate_to_hover_open_once_without_overwriting_v2_choice() {
        let legacy =
            br#"{"hover_open":false,"click_through_collapsed":true,"game_overlay_enabled":true}"#;
        let (migrated_settings, migrated) = Settings::from_bytes_with_migration(legacy);
        assert!(migrated);
        assert!(migrated_settings.hover_open);
        assert!(!migrated_settings.click_through_collapsed);
        assert!(!migrated_settings.game_overlay_enabled);
        assert_eq!(
            migrated_settings.pill_mode,
            super::CollapsedPillMode::ClockMedia
        );
        assert_eq!(migrated_settings.top_gap_dip, 14);
        assert_eq!(migrated_settings.ui_version, super::CURRENT_UI_VERSION);

        let explicit_current = format!(
            r#"{{"hover_open":false,"click_through_collapsed":true,"ui_version":{}}}"#,
            super::CURRENT_UI_VERSION
        );
        let (current_settings, migrated_again) =
            Settings::from_bytes_with_migration(explicit_current.as_bytes());
        assert!(!migrated_again);
        assert!(!current_settings.hover_open);
        assert!(current_settings.click_through_collapsed);
    }

    #[test]
    fn hidden_dead_toggle_fields_still_deserialize_from_legacy_json() {
        let json = br#"{"agents_enabled":true,"notifications_enabled":true,"ui_version":6}"#;
        let (parsed, migrated) = Settings::from_bytes_with_migration(json);
        assert!(!migrated);
        assert!(parsed.agents_enabled);
        assert!(parsed.notifications_enabled);
    }

    #[test]
    fn missing_animated_background_deserializes_to_active_only() {
        let legacy_json = br#"{
            "shape": "pill",
            "reduced_motion": false,
            "ui_version": 6
        }"#;
        let (parsed, migrated) = Settings::from_bytes_with_migration(legacy_json);
        assert!(!migrated);
        assert_eq!(
            parsed.animated_background,
            super::AnimatedBackground::ActiveOnly
        );

        let explicit_always: super::Settings =
            serde_json::from_slice(br#"{"animated_background":"always"}"#).unwrap();
        assert_eq!(
            explicit_always.animated_background,
            super::AnimatedBackground::Always
        );

        let explicit_off: super::Settings =
            serde_json::from_slice(br#"{"animated_background":"off"}"#).unwrap();
        assert_eq!(
            explicit_off.animated_background,
            super::AnimatedBackground::Off
        );

        assert_eq!(
            super::AnimatedBackground::ActiveOnly.next(),
            super::AnimatedBackground::Always
        );
        assert_eq!(
            super::AnimatedBackground::Always.next(),
            super::AnimatedBackground::Off
        );
        assert_eq!(
            super::AnimatedBackground::Off.next(),
            super::AnimatedBackground::ActiveOnly
        );
        assert_eq!(
            super::AnimatedBackground::ActiveOnly.label(),
            "ANIMATED BG: ACTIVE"
        );
        assert_eq!(
            super::AnimatedBackground::Always.label(),
            "ANIMATED BG: ALWAYS"
        );
        assert_eq!(super::AnimatedBackground::Off.label(), "ANIMATED BG: OFF");
    }

    #[test]
    fn pill_mode_clock_visibility_matches_rendered_modes() {
        assert!(super::CollapsedPillMode::ClockMedia.shows_clock());
        assert!(super::CollapsedPillMode::Weather.shows_clock());
        assert!(!super::CollapsedPillMode::Telemetry.shows_clock());
        assert!(!super::CollapsedPillMode::NetSpeed.shows_clock());
        assert!(!super::CollapsedPillMode::Battery.shows_clock());
    }
}
