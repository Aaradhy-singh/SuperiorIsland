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
            Self::Floating => 14,
            Self::Pill | Self::Rounded | Self::Square => 8,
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

fn default_true() -> bool {
    true
}

fn default_target_fps() -> u32 {
    60
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub shape: OverlayShape,
    pub start_with_windows: bool,
    #[serde(default = "default_true")]
    pub fullscreen_hidden: bool,
    pub clipboard_enabled: bool,
    pub clipboard_images_enabled: bool,
    pub notifications_enabled: bool,
    pub timer_alerts_enabled: bool,
    pub reduced_motion: bool,
    pub click_through_collapsed: bool,
    pub follow_mode: MonitorFollowMode,
    pub language: Language,
    pub onboarding_completed: bool,
    #[serde(default = "default_target_fps")]
    pub target_fps: u32,
    pub per_monitor_offsets: BTreeMap<String, i32>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            shape: OverlayShape::default(),
            start_with_windows: false,
            fullscreen_hidden: true,
            clipboard_enabled: false,
            clipboard_images_enabled: false,
            notifications_enabled: false,
            timer_alerts_enabled: false,
            reduced_motion: false,
            click_through_collapsed: false,
            follow_mode: MonitorFollowMode::default(),
            language: Language::default(),
            onboarding_completed: false,
            target_fps: 60,
            per_monitor_offsets: BTreeMap::new(),
        }
    }
}

impl Settings {
    pub fn dir() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("SuperiorIsland")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.json")
    }

    pub fn load() -> Self {
        match std::fs::read(Self::path()) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("Could not parse SuperiorIsland settings: {error}");
                    Self::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                eprintln!("Could not read SuperiorIsland settings: {error}");
                Self::default()
            }
        }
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
    use super::{MonitorFollowMode, OverlayShape, Settings};
    use crate::i18n::Language;

    #[test]
    fn missing_fields_in_existing_settings_use_privacy_safe_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.clipboard_enabled);
        assert!(!settings.clipboard_images_enabled);
        assert!(!settings.notifications_enabled);
        assert!(!settings.timer_alerts_enabled);
        assert!(!settings.reduced_motion);
        assert!(!settings.click_through_collapsed);
        assert!(!settings.onboarding_completed);
        assert!(settings.fullscreen_hidden);
        assert_eq!(settings.shape, OverlayShape::Pill);
        assert_eq!(settings.follow_mode, MonitorFollowMode::ForegroundWindow);
        assert_eq!(settings.language, Language::En);
        assert_eq!(settings.target_fps, 60);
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
    fn per_monitor_offsets_are_clamped_and_pruned_when_zero() {
        let mut settings = Settings::default();
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", 120);
        assert_eq!(settings.monitor_offset_dip(r"\\.\DISPLAY1"), 120);
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", 500);
        assert_eq!(settings.monitor_offset_dip(r"\\.\DISPLAY1"), 400);
        settings.adjust_monitor_offset_dip(r"\\.\DISPLAY1", -400);
        assert!(!settings.per_monitor_offsets.contains_key(r"\\.\DISPLAY1"));
    }
}
