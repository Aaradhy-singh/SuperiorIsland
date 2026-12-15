use crate::theme::Theme;
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub shape: OverlayShape,
    pub start_with_windows: bool,
    pub fullscreen_hidden: bool,
    pub clipboard_enabled: bool,
    pub notifications_enabled: bool,
    pub timer_alerts_enabled: bool,
    pub target_fps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            shape: OverlayShape::default(),
            start_with_windows: false,
            fullscreen_hidden: true,
            clipboard_enabled: false,
            notifications_enabled: false,
            timer_alerts_enabled: false,
            target_fps: 60,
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
}

#[cfg(test)]
mod tests {
    use super::{OverlayShape, Settings};

    #[test]
    fn missing_fields_in_existing_settings_use_privacy_safe_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.clipboard_enabled);
        assert!(!settings.notifications_enabled);
        assert!(!settings.timer_alerts_enabled);
        assert!(settings.fullscreen_hidden);
        assert_eq!(settings.shape, OverlayShape::Pill);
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
}
