use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub start_with_windows: bool,
    pub fullscreen_hidden: bool,
    pub clipboard_enabled: bool,
    pub notifications_enabled: bool,
    pub target_fps: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            start_with_windows: false,
            fullscreen_hidden: true,
            clipboard_enabled: false,
            notifications_enabled: false,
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
    use super::Settings;

    #[test]
    fn missing_fields_in_existing_settings_use_privacy_safe_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert!(!settings.clipboard_enabled);
        assert!(!settings.notifications_enabled);
        assert!(settings.fullscreen_hidden);
        assert_eq!(settings.target_fps, 60);
    }
}
