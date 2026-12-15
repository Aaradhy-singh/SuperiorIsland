use crate::theme::Theme;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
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
            clipboard_enabled: true,
            notifications_enabled: true,
            target_fps: 144,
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
        std::fs::read(Self::path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(Self::dir())?;
        std::fs::write(Self::path(), serde_json::to_vec_pretty(self).unwrap())
    }
}
