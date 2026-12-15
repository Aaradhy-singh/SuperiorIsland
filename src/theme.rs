use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub success: u32,
    pub warning: u32,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: 0x11131A,
            surface: 0x202431,
            text: 0xF4F6FC,
            muted: 0xA6AEC2,
            accent: 0x8297FF,
            success: 0x62D6A5,
            warning: 0xF2BD62,
        }
    }
}

impl Theme {
    pub const PRESET_NAMES: [&'static str; 8] = [
        "midnight", "ocean", "sunset", "forest", "rose", "lavender", "graphite", "light",
    ];

    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "midnight" => Some(Self::default()),
            "ocean" => Some(Self {
                background: 0x0C1720,
                surface: 0x142A38,
                text: 0xEFFAFF,
                muted: 0x9BB8C5,
                accent: 0x54C7E8,
                success: 0x65D6A0,
                warning: 0xF2BD62,
            }),
            "sunset" => Some(Self {
                background: 0x21131A,
                surface: 0x35202A,
                text: 0xFFF4F4,
                muted: 0xD1AEB8,
                accent: 0xFF8A78,
                success: 0x76D6A2,
                warning: 0xFFC56E,
            }),
            "forest" => Some(Self {
                background: 0x101C16,
                surface: 0x1B2A21,
                text: 0xF1FFF4,
                muted: 0xA1B9A6,
                accent: 0x69D391,
                success: 0x7CE0A8,
                warning: 0xE2C46A,
            }),
            "rose" => Some(Self {
                background: 0x1F131C,
                surface: 0x32202D,
                text: 0xFFF4FC,
                muted: 0xD1ADBF,
                accent: 0xFF73B7,
                success: 0x69D4A8,
                warning: 0xFFC56E,
            }),
            "lavender" => Some(Self {
                background: 0x181525,
                surface: 0x28233C,
                text: 0xF7F2FF,
                muted: 0xB6AACF,
                accent: 0xB79CFF,
                success: 0x75D6B2,
                warning: 0xF3C76E,
            }),
            "graphite" => Some(Self {
                background: 0x111315,
                surface: 0x22262A,
                text: 0xF5F7F8,
                muted: 0xA5ADB4,
                accent: 0xA9BAC8,
                success: 0x71D39B,
                warning: 0xF0BF68,
            }),
            "light" => Some(Self {
                background: 0xDDE3EA,
                surface: 0xF5F7FA,
                text: 0x1A2330,
                muted: 0x667386,
                accent: 0x3D5AFE,
                success: 0x19734A,
                warning: 0x916000,
            }),
            _ => None,
        }
    }

    pub fn preset_name(&self) -> Option<&'static str> {
        Self::PRESET_NAMES
            .into_iter()
            .find(|name| Self::named(name).as_ref() == Some(self))
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn named_themes_are_available_case_insensitively_and_unknown_names_are_rejected() {
        assert_eq!(Theme::named("midnight").unwrap().accent, 0x8297FF);
        assert_eq!(Theme::named("ocean").unwrap().accent, 0x54C7E8);
        assert_eq!(Theme::named("sunset").unwrap().accent, 0xFF8A78);
        assert_eq!(Theme::named("FOREST").unwrap().accent, 0x69D391);
        assert_eq!(Theme::named("light").unwrap().preset_name(), Some("light"));
        assert_eq!(Theme::PRESET_NAMES.len(), 8);
        assert!(Theme::named("unknown").is_none());
    }

    #[test]
    fn older_theme_files_use_defaults_for_missing_colors() {
        let theme: Theme = serde_json::from_str(r#"{"accent": 1193046}"#).unwrap();
        assert_eq!(theme.accent, 0x123456);
        assert_eq!(theme.surface, Theme::default().surface);
    }
}
