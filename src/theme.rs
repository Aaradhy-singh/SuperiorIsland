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
            background: 0x090B10,
            surface: 0x131722,
            text: 0xF5F7FF,
            muted: 0x94A0B8,
            accent: 0x6E8BFF,
            success: 0x4ADE80,
            warning: 0xFBBF24,
        }
    }
}

impl Theme {
    pub const PRESET_NAMES: [&'static str; 12] = [
        "obsidian",
        "liquid",
        "graphite",
        "nord",
        "catppuccin",
        "tokyo",
        "rosepine",
        "emerald",
        "amber",
        "violet",
        "crimson",
        "porcelain",
    ];

    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "obsidian" | "midnight" => Some(Self::default()),
            "liquid" | "ocean" => Some(Self {
                background: 0x091019,
                surface: 0x142132,
                text: 0xF0F8FF,
                muted: 0x92B2CC,
                accent: 0x38BDF8,
                success: 0x34D399,
                warning: 0xFBBF24,
            }),
            "graphite" => Some(Self {
                background: 0x121316,
                surface: 0x202227,
                text: 0xF5F5F7,
                muted: 0xA1A1AA,
                accent: 0xE2E8F0,
                success: 0x4ADE80,
                warning: 0xFBBF24,
            }),
            "nord" => Some(Self {
                background: 0x1C212B,
                surface: 0x2A3140,
                text: 0xECEFF4,
                muted: 0x9AA7BE,
                accent: 0x88C0D0,
                success: 0xA3BE8C,
                warning: 0xEBCB8B,
            }),
            "catppuccin" => Some(Self {
                background: 0x151521,
                surface: 0x222336,
                text: 0xCDD6F4,
                muted: 0x9CA3C4,
                accent: 0xCBA6F7,
                success: 0xA6E3A1,
                warning: 0xF9E2AF,
            }),
            "tokyo" => Some(Self {
                background: 0x13141E,
                surface: 0x1D2030,
                text: 0xE0E7FF,
                muted: 0x8E97C2,
                accent: 0x7AA2F7,
                success: 0x73DACA,
                warning: 0xE0AF68,
            }),
            "rosepine" => Some(Self {
                background: 0x171522,
                surface: 0x242036,
                text: 0xFAF4ED,
                muted: 0xA89BBF,
                accent: 0xEBBCBA,
                success: 0x9CCFD8,
                warning: 0xF6C177,
            }),
            "emerald" | "forest" => Some(Self {
                background: 0x09130F,
                surface: 0x12231B,
                text: 0xECFDF5,
                muted: 0x8AB8A2,
                accent: 0x34D399,
                success: 0x6EE7B7,
                warning: 0xFBBF24,
            }),
            "amber" | "sunset" => Some(Self {
                background: 0x16100D,
                surface: 0x261B15,
                text: 0xFFF7ED,
                muted: 0xC2A291,
                accent: 0xFB923C,
                success: 0x4ADE80,
                warning: 0xFACC15,
            }),
            "violet" | "lavender" => Some(Self {
                background: 0x120D1D,
                surface: 0x201733,
                text: 0xF5F3FF,
                muted: 0xA799CC,
                accent: 0xC084FC,
                success: 0x4ADE80,
                warning: 0xFBBF24,
            }),
            "crimson" | "rose" => Some(Self {
                background: 0x160C10,
                surface: 0x28151C,
                text: 0xFFF1F2,
                muted: 0xC79BA4,
                accent: 0xFB7185,
                success: 0x4ADE80,
                warning: 0xFBBF24,
            }),
            "porcelain" | "light" => Some(Self {
                background: 0xE7ECF4,
                surface: 0xF9FBFF,
                text: 0x0F172A,
                muted: 0x5B677A,
                accent: 0x2563EB,
                success: 0x15803D,
                warning: 0xB45309,
            }),
            _ => None,
        }
    }

    pub fn preset_name(&self) -> Option<&'static str> {
        Self::PRESET_NAMES
            .into_iter()
            .find(|name| Self::named(name).as_ref() == Some(self))
    }

    pub fn display_label(name: &str) -> &'static str {
        match name {
            "obsidian" => "Obsidian",
            "liquid" => "Liquid",
            "graphite" => "Graphite",
            "nord" => "Nord",
            "catppuccin" => "Mocha",
            "tokyo" => "Tokyo",
            "rosepine" => "Rose",
            "emerald" => "Emerald",
            "amber" => "Amber",
            "violet" => "Violet",
            "crimson" => "Crimson",
            "porcelain" => "Porcelain",
            _ => "Custom",
        }
    }

    pub fn is_light(self) -> bool {
        let r = ((self.surface >> 16) & 0xFF) as f32;
        let g = ((self.surface >> 8) & 0xFF) as f32;
        let b = (self.surface & 0xFF) as f32;
        (0.299 * r + 0.587 * g + 0.114 * b) >= 148.0
    }

    pub fn top_grad_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.35)
        } else {
            Self::mix_rgb(self.surface, self.text, 0.06)
        }
    }

    pub fn card_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.background, 0xFFFFFF, 0.45)
        } else {
            Self::mix_rgb(self.background, self.text, 0.05)
        }
    }

    pub fn border_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.surface, self.text, 0.16)
        } else {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.16)
        }
    }

    pub fn contrast_fg(bg: u32) -> u32 {
        let r = ((bg >> 16) & 0xFF) as f32;
        let g = ((bg >> 8) & 0xFF) as f32;
        let b = (bg & 0xFF) as f32;
        if (0.299 * r + 0.587 * g + 0.114 * b) >= 156.0 {
            0x0B0E14
        } else {
            0xF8FAFC
        }
    }

    pub fn mix_rgb(a: u32, b: u32, t: f32) -> u32 {
        let t = t.clamp(0.0, 1.0);
        let ar = ((a >> 16) & 0xFF) as f32;
        let ag = ((a >> 8) & 0xFF) as f32;
        let ab = (a & 0xFF) as f32;
        let br = ((b >> 16) & 0xFF) as f32;
        let bg = ((b >> 8) & 0xFF) as f32;
        let bb = (b & 0xFF) as f32;
        let r = (ar + (br - ar) * t).round().clamp(0.0, 255.0) as u32;
        let g = (ag + (bg - ag) * t).round().clamp(0.0, 255.0) as u32;
        let bl = (ab + (bb - ab) * t).round().clamp(0.0, 255.0) as u32;
        (r << 16) | (g << 8) | bl
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn named_themes_are_available_case_insensitively_and_unknown_names_are_rejected() {
        assert_eq!(Theme::named("obsidian").unwrap().accent, 0x6E8BFF);
        assert_eq!(Theme::named("midnight").unwrap().accent, 0x6E8BFF);
        assert_eq!(Theme::named("ocean").unwrap().accent, 0x38BDF8);
        assert_eq!(Theme::named("CATPPUCCIN").unwrap().accent, 0xCBA6F7);
        assert_eq!(
            Theme::named("light").unwrap().preset_name(),
            Some("porcelain")
        );
        assert!(Theme::named("porcelain").unwrap().is_light());
        assert!(!Theme::named("obsidian").unwrap().is_light());
        assert_eq!(Theme::PRESET_NAMES.len(), 12);
        assert!(Theme::PRESET_NAMES.len() >= 10);
        assert!(Theme::named("unknown").is_none());
    }

    #[test]
    fn older_theme_files_use_defaults_for_missing_colors() {
        let theme: Theme = serde_json::from_str(r#"{"accent": 1193046}"#).unwrap();
        assert_eq!(theme.accent, 0x123456);
        assert_eq!(theme.surface, Theme::default().surface);
    }
}
