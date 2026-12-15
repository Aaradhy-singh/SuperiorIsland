use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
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
    pub fn named(name: &str) -> Option<Self> {
        match name {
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
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn named_themes_are_available_and_unknown_names_are_rejected() {
        assert_eq!(Theme::named("midnight").unwrap().accent, 0x8297FF);
        assert_eq!(Theme::named("ocean").unwrap().accent, 0x54C7E8);
        assert_eq!(Theme::named("sunset").unwrap().accent, 0xFF8A78);
        assert!(Theme::named("unknown").is_none());
    }

    #[test]
    fn older_theme_files_use_defaults_for_missing_colors() {
        let theme: Theme = serde_json::from_str(r#"{"accent": 1193046}"#).unwrap();
        assert_eq!(theme.accent, 0x123456);
        assert_eq!(theme.surface, Theme::default().surface);
    }
}
