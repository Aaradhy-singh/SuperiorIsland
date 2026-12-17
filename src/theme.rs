use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShaderEffect {
    #[default]
    LiquidGlass,
    Aurora,
    CyberGrid,
    Nebula,
    Prism,
    Caustics,
    SolarGlow,
    MicaFrost,
}

impl ShaderEffect {
    pub const fn shader_index(self) -> f32 {
        match self {
            Self::LiquidGlass => 0.0,
            Self::Aurora => 1.0,
            Self::CyberGrid => 2.0,
            Self::Nebula => 3.0,
            Self::Prism => 4.0,
            Self::Caustics => 5.0,
            Self::SolarGlow => 6.0,
            Self::MicaFrost => 7.0,
        }
    }

    pub const fn is_animated(self) -> bool {
        matches!(
            self,
            Self::LiquidGlass
                | Self::Aurora
                | Self::CyberGrid
                | Self::Nebula
                | Self::Prism
                | Self::Caustics
                | Self::SolarGlow
        )
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::LiquidGlass => "Liquid",
            Self::Aurora => "Aurora",
            Self::CyberGrid => "Cyber",
            Self::Nebula => "Nebula",
            Self::Prism => "Prism",
            Self::Caustics => "Caustics",
            Self::SolarGlow => "Solar",
            Self::MicaFrost => "Frosted",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub background: u32,
    pub surface: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub secondary: u32,
    pub success: u32,
    pub warning: u32,
    pub effect: ShaderEffect,
    pub glass_alpha_pct: u8,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            background: 0x0B0F19,
            surface: 0x161D2E,
            text: 0xE6E9EE,
            muted: 0x9CA7BA,
            accent: 0xA78BFA,
            secondary: 0xF472B6,
            success: 0x34D399,
            warning: 0xFBBF24,
            effect: ShaderEffect::LiquidGlass,
            glass_alpha_pct: 80,
        }
    }
}

impl Theme {
    pub const PRESET_NAMES: [&'static str; 18] = [
        "liquid",
        "obsidian",
        "aurora",
        "cyber",
        "nebula",
        "prism",
        "frosted",
        "ocean",
        "emerald",
        "sunset",
        "crimson",
        "violet",
        "sakura",
        "amber",
        "carbon",
        "nord",
        "catppuccin",
        "porcelain",
    ];

    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "liquid" => Some(Self::default()),
            "obsidian" | "midnight" => Some(Self {
                background: 0x04070D,
                surface: 0x0A1320,
                text: 0xE6F7FB,
                muted: 0x8BAEC0,
                accent: 0x4DD4F0,
                secondary: 0x38BDF8,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::LiquidGlass,
                glass_alpha_pct: 90,
            }),
            "aurora" | "tokyo-night" => Some(Self {
                background: 0x1A1B26,
                surface: 0x24283B,
                text: 0xC0CAF5,
                muted: 0x8F9BC2,
                accent: 0x7AA2F7,
                secondary: 0xBB9AF7,
                success: 0x9ECE6A,
                warning: 0xE0AF68,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 92,
            }),
            "cyber" | "tokyo" | "dracula" => Some(Self {
                background: 0x282A36,
                surface: 0x343746,
                text: 0xF8F8F2,
                muted: 0xA6ACCD,
                accent: 0xBD93F9,
                secondary: 0xFF79C6,
                success: 0x50FA7B,
                warning: 0xF1FA8C,
                effect: ShaderEffect::CyberGrid,
                glass_alpha_pct: 93,
            }),
            "nebula" | "rosepine" | "rose-pine" => Some(Self {
                background: 0x191724,
                surface: 0x1F1D2E,
                text: 0xE0DEF4,
                muted: 0x908CAA,
                accent: 0xC4A7E7,
                secondary: 0xEBBCBA,
                success: 0x9CCFD8,
                warning: 0xF6C177,
                effect: ShaderEffect::Nebula,
                glass_alpha_pct: 92,
            }),
            "prism" => Some(Self {
                background: 0x0D0F18,
                surface: 0x1A1E30,
                text: 0xF8FAFC,
                muted: 0x9FAAC0,
                accent: 0x60A5FA,
                secondary: 0xF472B6,
                success: 0x4ADE80,
                warning: 0xFACC15,
                effect: ShaderEffect::Prism,
                glass_alpha_pct: 86,
            }),
            "frosted" => Some(Self {
                background: 0xE2ECF6,
                surface: 0xF5F9FF,
                text: 0x0F172A,
                muted: 0x475569,
                accent: 0x0284C7,
                secondary: 0x6366F1,
                success: 0x059669,
                warning: 0xD97706,
                effect: ShaderEffect::MicaFrost,
                glass_alpha_pct: 88,
            }),
            "ocean" => Some(Self {
                background: 0x051320,
                surface: 0x0C2236,
                text: 0xE0F2FE,
                muted: 0x7FAACC,
                accent: 0x0EA5E9,
                secondary: 0x2DD4BF,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::Caustics,
                glass_alpha_pct: 92,
            }),
            "emerald" => Some(Self {
                background: 0x061611,
                surface: 0x0E271E,
                text: 0xECFDF5,
                muted: 0x8BB5A2,
                accent: 0x10B981,
                secondary: 0x38BDF8,
                success: 0x4ADE80,
                warning: 0xFBBF24,
                effect: ShaderEffect::Caustics,
                glass_alpha_pct: 92,
            }),
            "sunset" => Some(Self {
                background: 0x180C16,
                surface: 0x291525,
                text: 0xFFF7ED,
                muted: 0xCEA6AF,
                accent: 0xFB923C,
                secondary: 0xF43F5E,
                success: 0x4ADE80,
                warning: 0xFDE047,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 92,
            }),
            "crimson" => Some(Self {
                background: 0x16090E,
                surface: 0x271018,
                text: 0xFFF1F2,
                muted: 0xC699A3,
                accent: 0xFB7185,
                secondary: 0xF97316,
                success: 0x4ADE80,
                warning: 0xFACC15,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 94,
            }),
            "violet" => Some(Self {
                background: 0x120B20,
                surface: 0x201538,
                text: 0xF5F3FF,
                muted: 0xAFA2CC,
                accent: 0xA855F7,
                secondary: 0xEC4899,
                success: 0x4ADE80,
                warning: 0xFBBF24,
                effect: ShaderEffect::Nebula,
                glass_alpha_pct: 92,
            }),
            "sakura" => Some(Self {
                background: 0x19121B,
                surface: 0x281D2B,
                text: 0xFDF2F8,
                muted: 0xC7A6B9,
                accent: 0xF472B6,
                secondary: 0xC084FC,
                success: 0x4ADE80,
                warning: 0xFCD34D,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 91,
            }),
            "amber" | "obsidian-gold" => Some(Self {
                background: 0x090909,
                surface: 0x151412,
                text: 0xF5EFE6,
                muted: 0xA69780,
                accent: 0xB08D57,
                secondary: 0xD4AF7A,
                success: 0x4ADE80,
                warning: 0xE5C07B,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 94,
            }),
            "carbon" | "graphite" | "midnight-slate" => Some(Self {
                background: 0x0F172A,
                surface: 0x1E293B,
                text: 0xE2E8F0,
                muted: 0x94A3B8,
                accent: 0x38BDF8,
                secondary: 0x818CF8,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::MicaFrost,
                glass_alpha_pct: 93,
            }),
            "nord" => Some(Self {
                background: 0x2E3440,
                surface: 0x3B4252,
                text: 0xECEFF4,
                muted: 0xA5B1C2,
                accent: 0x88C0D0,
                secondary: 0x81A1C1,
                success: 0xA3BE8C,
                warning: 0xEBCB8B,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 92,
            }),
            "catppuccin" => Some(Self {
                background: 0x1E1E2E,
                surface: 0x313244,
                text: 0xCDD6F4,
                muted: 0xA6ADC8,
                accent: 0xCBA6F7,
                secondary: 0x89DCEB,
                success: 0xA6E3A1,
                warning: 0xF9E2AF,
                effect: ShaderEffect::Nebula,
                glass_alpha_pct: 92,
            }),
            "porcelain" | "obsidian-interface" => Some(Self {
                background: 0x050607,
                surface: 0x0F1115,
                text: 0xE6E9EE,
                muted: 0x9AA1AB,
                accent: 0xD7DCE3,
                secondary: 0x94A3B8,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::MicaFrost,
                glass_alpha_pct: 94,
            }),
            _ => None,
        }
    }

    pub fn preset_name(self) -> Option<&'static str> {
        Self::PRESET_NAMES
            .iter()
            .copied()
            .find(|name| Self::named(name) == Some(self))
    }

    pub fn display_label(name: &str) -> &'static str {
        match name {
            "liquid" => "Liquid Glass",
            "obsidian" => "Midnight Obsidian",
            "aurora" => "Tokyo Night",
            "cyber" => "Dracula",
            "nebula" => "Rose Pine",
            "prism" => "Prism",
            "frosted" => "Frosted Ice",
            "ocean" => "Abyss",
            "emerald" => "Emerald",
            "sunset" => "Sunset",
            "crimson" => "Crimson",
            "violet" => "Violet",
            "sakura" => "Sakura",
            "amber" => "Obsidian Gold",
            "carbon" => "Midnight Slate",
            "nord" => "Nord",
            "catppuccin" => "Catppuccin Mocha",
            "porcelain" => "Obsidian Interface",
            _ => "Custom",
        }
    }

    pub fn is_light(self) -> bool {
        let r = (self.background >> 16) & 0xFF;
        let g = (self.background >> 8) & 0xFF;
        let b = self.background & 0xFF;
        (r * 299 + g * 587 + b * 114) / 1000 > 140
    }

    pub fn glass_alpha(self) -> f32 {
        (self.glass_alpha_pct.clamp(65, 98) as f32) / 100.0
    }

    pub fn top_grad_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.25)
        } else {
            Self::mix_rgb(self.surface, self.accent, 0.14)
        }
    }

    pub fn card_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.background, 0xFFFFFF, 0.72)
        } else if self.effect == ShaderEffect::LiquidGlass {
            Self::mix_rgb(self.background, 0xFFFFFF, 0.08)
        } else {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.05)
        }
    }

    pub fn border_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.muted, 0xFFFFFF, 0.48)
        } else if self.effect == ShaderEffect::LiquidGlass {
            Self::mix_rgb(self.background, 0xFFFFFF, 0.18)
        } else {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.18)
        }
    }

    pub fn contrast_fg(bg_rgb: u32) -> u32 {
        let r = (bg_rgb >> 16) & 0xFF;
        let g = (bg_rgb >> 8) & 0xFF;
        let b = bg_rgb & 0xFF;
        let luma = (r * 299 + g * 587 + b * 114) / 1000;
        if luma > 152 { 0x0B0E14 } else { 0xFFFFFF }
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
    use super::{ShaderEffect, Theme};

    #[test]
    fn named_themes_are_available_case_insensitively_and_unknown_names_are_rejected() {
        assert_eq!(Theme::PRESET_NAMES.len(), 18);
        for name in Theme::PRESET_NAMES {
            let theme = Theme::named(name).unwrap();
            assert_eq!(theme.preset_name(), Some(name));
            assert_eq!(Theme::named(&name.to_ascii_uppercase()), Some(theme));
        }
        assert_eq!(Theme::named("midnight"), Theme::named("obsidian"));
        assert_eq!(Theme::named("graphite"), Theme::named("carbon"));
        assert!(Theme::named("frosted").unwrap().is_light());
        assert!(!Theme::named("porcelain").unwrap().is_light());
        let liquid = Theme::named("liquid").unwrap();
        assert_eq!(liquid.background, 0x0B0F19);
        assert_eq!(liquid.accent, 0xA78BFA);
        assert_eq!(liquid.secondary, 0xF472B6);
        assert_eq!(liquid.effect, ShaderEffect::LiquidGlass);
        assert_eq!(Theme::named("obsidian").unwrap().accent, 0x4DD4F0);
        assert_eq!(Theme::named("aurora").unwrap().background, 0x1A1B26);
        assert_eq!(Theme::named("cyber").unwrap().background, 0x282A36);
        assert_eq!(Theme::named("nebula").unwrap().background, 0x191724);
        assert_eq!(Theme::named("nord").unwrap().background, 0x2E3440);
        assert_eq!(Theme::named("catppuccin").unwrap().background, 0x1E1E2E);
        assert_eq!(Theme::named("carbon").unwrap().background, 0x0F172A);
        assert_eq!(Theme::named("amber").unwrap().accent, 0xB08D57);
        assert_eq!(Theme::named("porcelain").unwrap().background, 0x050607);
        assert_eq!(Theme::named("aurora").unwrap().effect, ShaderEffect::Aurora);
        assert_eq!(Theme::named("unknown-theme"), None);
    }

    #[test]
    fn older_theme_files_use_defaults_for_missing_colors() {
        let theme: Theme = serde_json::from_str(r#"{"accent":123456}"#).unwrap();
        assert_eq!(theme.accent, 123456);
        assert_eq!(theme.background, Theme::default().background);
        assert_eq!(theme.text, Theme::default().text);
        assert_eq!(theme.effect, ShaderEffect::LiquidGlass);
    }
}
