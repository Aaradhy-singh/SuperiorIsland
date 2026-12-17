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
            Self::LiquidGlass => "Liquid Glass",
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
    pub border: u32,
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
            surface: 0x1E222B,
            border: 0x373A42,
            text: 0xE6E9EE,
            muted: 0x9AA3B2,
            accent: 0xA78BFA,
            secondary: 0xF472B6,
            success: 0x34D399,
            warning: 0xFBBF24,
            effect: ShaderEffect::LiquidGlass,
            glass_alpha_pct: 58,
        }
    }
}

impl Theme {
    pub const PRESET_NAMES: [&'static str; 18] = [
        "liquid-glass",
        "midnight-obsidian",
        "tokyo-night",
        "dracula",
        "rose-pine",
        "nord",
        "catppuccin",
        "midnight-slate",
        "obsidian-gold",
        "obsidian-interface",
        "github-dark",
        "night-owl",
        "everforest",
        "gruvbox",
        "monokai",
        "one-dark",
        "solarized-dark",
        "carbon",
    ];

    pub fn named(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "liquid-glass" | "liquid" => Some(Self::default()),
            "midnight-obsidian" | "obsidian" | "midnight" => Some(Self {
                background: 0x04070D,
                surface: 0x0A1320,
                border: 0x16263A,
                text: 0xE6F7FB,
                muted: 0x7C8B9C,
                accent: 0x4DD4F0,
                secondary: 0x22D3EE,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::LiquidGlass,
                glass_alpha_pct: 76,
            }),
            "tokyo-night" | "aurora" => Some(Self {
                background: 0x1A1B26,
                surface: 0x24283B,
                border: 0x2F3549,
                text: 0xC0CAF5,
                muted: 0x565F89,
                accent: 0x7AA2F7,
                secondary: 0xBB9AF7,
                success: 0x9ECE6A,
                warning: 0xE0AF68,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 84,
            }),
            "dracula" | "cyber" | "tokyo" => Some(Self {
                background: 0x282A36,
                surface: 0x343746,
                border: 0x44475A,
                text: 0xF8F8F2,
                muted: 0x6272A4,
                accent: 0xBD93F9,
                secondary: 0xFF79C6,
                success: 0x50FA7B,
                warning: 0xF1FA8C,
                effect: ShaderEffect::CyberGrid,
                glass_alpha_pct: 86,
            }),
            "rose-pine" | "nebula" | "rosepine" => Some(Self {
                background: 0x191724,
                surface: 0x1F1D2E,
                border: 0x26233A,
                text: 0xE0DEF4,
                muted: 0x908CAA,
                accent: 0xC4A7E7,
                secondary: 0xEBBCBA,
                success: 0x9CCFD8,
                warning: 0xF6C177,
                effect: ShaderEffect::Nebula,
                glass_alpha_pct: 84,
            }),
            "nord" => Some(Self {
                background: 0x2E3440,
                surface: 0x3B4252,
                border: 0x434C5E,
                text: 0xECEFF4,
                muted: 0xA3ADBF,
                accent: 0x88C0D0,
                secondary: 0x81A1C1,
                success: 0xA3BE8C,
                warning: 0xEBCB8B,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 86,
            }),
            "catppuccin" | "catppuccin-mocha" | "mocha" => Some(Self {
                background: 0x1E1E2E,
                surface: 0x313244,
                border: 0x45475A,
                text: 0xCDD6F4,
                muted: 0xA6ADC8,
                accent: 0xCBA6F7,
                secondary: 0xF5C2E7,
                success: 0xA6E3A1,
                warning: 0xF9E2AF,
                effect: ShaderEffect::Nebula,
                glass_alpha_pct: 85,
            }),
            "midnight-slate" | "graphite" => Some(Self {
                background: 0x0F172A,
                surface: 0x1E293B,
                border: 0x334155,
                text: 0xE2E8F0,
                muted: 0x94A3B8,
                accent: 0x38BDF8,
                secondary: 0x818CF8,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::Prism,
                glass_alpha_pct: 84,
            }),
            "obsidian-gold" | "amber" | "gold" => Some(Self {
                background: 0x090909,
                surface: 0x1D1B16,
                border: 0x3A2F1F,
                text: 0xF5E6C8,
                muted: 0x9C8F78,
                accent: 0xB08D57,
                secondary: 0xF5E6C8,
                success: 0x4ADE80,
                warning: 0xE5C07B,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 88,
            }),
            "obsidian-interface" | "porcelain" => Some(Self {
                background: 0x050607,
                surface: 0x14171B,
                border: 0x2B3138,
                text: 0xD7DCE3,
                muted: 0x6A7380,
                accent: 0xD7DCE3,
                secondary: 0x6A7380,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::MicaFrost,
                glass_alpha_pct: 90,
            }),
            "github-dark" => Some(Self {
                background: 0x0D1117,
                surface: 0x161B22,
                border: 0x30363D,
                text: 0xE6EDF3,
                muted: 0x8B949E,
                accent: 0x58A6FF,
                secondary: 0x3FB950,
                success: 0x3FB950,
                warning: 0xD29922,
                effect: ShaderEffect::LiquidGlass,
                glass_alpha_pct: 82,
            }),
            "night-owl" => Some(Self {
                background: 0x011627,
                surface: 0x0B2942,
                border: 0x1D3B53,
                text: 0xD6DEEB,
                muted: 0x637777,
                accent: 0x82AAFF,
                secondary: 0x7FDBCA,
                success: 0xADDB67,
                warning: 0xECC48D,
                effect: ShaderEffect::Caustics,
                glass_alpha_pct: 84,
            }),
            "everforest" => Some(Self {
                background: 0x2D353B,
                surface: 0x343F44,
                border: 0x475258,
                text: 0xD3C6AA,
                muted: 0x859289,
                accent: 0xA7C080,
                secondary: 0x83C092,
                success: 0xA7C080,
                warning: 0xDBBC7F,
                effect: ShaderEffect::Aurora,
                glass_alpha_pct: 86,
            }),
            "gruvbox" => Some(Self {
                background: 0x282828,
                surface: 0x3C3836,
                border: 0x504945,
                text: 0xEBDBB2,
                muted: 0x928374,
                accent: 0xFE8019,
                secondary: 0xFABD2F,
                success: 0xB8BB26,
                warning: 0xFABD2F,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 88,
            }),
            "monokai" => Some(Self {
                background: 0x272822,
                surface: 0x3E3D32,
                border: 0x49483E,
                text: 0xF8F8F2,
                muted: 0x75715E,
                accent: 0xF92672,
                secondary: 0xA6E22E,
                success: 0xA6E22E,
                warning: 0xE6DB74,
                effect: ShaderEffect::CyberGrid,
                glass_alpha_pct: 86,
            }),
            "one-dark" => Some(Self {
                background: 0x282C34,
                surface: 0x2C313A,
                border: 0x3E4451,
                text: 0xABB2BF,
                muted: 0x5C6370,
                accent: 0xC678DD,
                secondary: 0x61AFEF,
                success: 0x98C379,
                warning: 0xE5C07B,
                effect: ShaderEffect::Prism,
                glass_alpha_pct: 86,
            }),
            "solarized-dark" => Some(Self {
                background: 0x002B36,
                surface: 0x073642,
                border: 0x0F4452,
                text: 0x93A1A1,
                muted: 0x586E75,
                accent: 0x268BD2,
                secondary: 0x2AA198,
                success: 0x859900,
                warning: 0xB58900,
                effect: ShaderEffect::Caustics,
                glass_alpha_pct: 86,
            }),
            "carbon" => Some(Self {
                background: 0x0C0C0E,
                surface: 0x18181B,
                border: 0x27272A,
                text: 0xFAFAFA,
                muted: 0xA1A1AA,
                accent: 0xF59E0B,
                secondary: 0xFBBF24,
                success: 0x34D399,
                warning: 0xFBBF24,
                effect: ShaderEffect::SolarGlow,
                glass_alpha_pct: 88,
            }),
            // Retained compatibility aliases for tests / older CLI flags
            "prism" => Some(Self {
                background: 0x0D0F18,
                surface: 0x1A1E30,
                border: 0x313854,
                text: 0xF8FAFC,
                muted: 0x9FAAC0,
                accent: 0x60A5FA,
                secondary: 0xF472B6,
                success: 0x4ADE80,
                warning: 0xFACC15,
                effect: ShaderEffect::Prism,
                glass_alpha_pct: 84,
            }),
            "frosted" => Some(Self {
                background: 0xE2ECF6,
                surface: 0xF5F9FF,
                border: 0xCBD5E1,
                text: 0x0F172A,
                muted: 0x475569,
                accent: 0x0284C7,
                secondary: 0x6366F1,
                success: 0x059669,
                warning: 0xD97706,
                effect: ShaderEffect::MicaFrost,
                glass_alpha_pct: 88,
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
            "liquid-glass" | "liquid" => "Liquid Glass",
            "midnight-obsidian" | "obsidian" => "Midnight Obsidian",
            "tokyo-night" | "aurora" => "Tokyo Night",
            "dracula" | "cyber" => "Dracula",
            "rose-pine" | "nebula" => "Rose Pine",
            "nord" => "Nord",
            "catppuccin" => "Catppuccin Mocha",
            "midnight-slate" => "Midnight Slate",
            "obsidian-gold" | "amber" => "Obsidian Gold",
            "obsidian-interface" | "porcelain" => "Obsidian Interface",
            "github-dark" => "GitHub Dark",
            "night-owl" => "Night Owl",
            "everforest" => "Everforest",
            "gruvbox" => "Gruvbox",
            "monokai" => "Monokai",
            "one-dark" => "One Dark",
            "solarized-dark" => "Solarized Dark",
            "carbon" => "Carbon",
            "prism" => "Prism",
            "frosted" => "Frosted Ice",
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
        (self.glass_alpha_pct.clamp(42, 98) as f32) / 100.0
    }

    pub fn top_grad_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.surface, 0xFFFFFF, 0.25)
        } else if self.effect == ShaderEffect::LiquidGlass && self.background == 0x0B0F19 {
            // Keep Liquid Glass cool and transparent without dyeing the base violet.
            Self::mix_rgb(self.background, 0xFFFFFF, 0.08)
        } else {
            Self::mix_rgb(self.surface, self.accent, 0.08)
        }
    }

    pub fn card_rgb(self) -> u32 {
        if self.is_light() {
            Self::mix_rgb(self.background, 0xFFFFFF, 0.72)
        } else {
            self.surface
        }
    }

    pub fn border_rgb(self) -> u32 {
        if self.border != 0 {
            self.border
        } else if self.is_light() {
            Self::mix_rgb(self.muted, 0xFFFFFF, 0.48)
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
        assert_eq!(Theme::named("midnight"), Theme::named("midnight-obsidian"));
        assert_eq!(Theme::named("liquid"), Theme::named("liquid-glass"));
        assert_eq!(Theme::named("graphite"), Theme::named("midnight-slate"));
        assert!(Theme::named("frosted").unwrap().is_light());
        assert!(!Theme::named("obsidian-interface").unwrap().is_light());
        let liquid = Theme::named("liquid-glass").unwrap();
        assert_eq!(liquid.background, 0x0B0F19);
        assert_eq!(liquid.accent, 0xA78BFA);
        assert_eq!(liquid.secondary, 0xF472B6);
        assert_eq!(liquid.effect, ShaderEffect::LiquidGlass);
        assert!(liquid.glass_alpha() < 0.65);
        assert_eq!(Theme::named("midnight-obsidian").unwrap().accent, 0x4DD4F0);
        assert_eq!(Theme::named("tokyo-night").unwrap().background, 0x1A1B26);
        assert_eq!(Theme::named("dracula").unwrap().background, 0x282A36);
        assert_eq!(Theme::named("rose-pine").unwrap().background, 0x191724);
        assert_eq!(Theme::named("nord").unwrap().background, 0x2E3440);
        assert_eq!(Theme::named("catppuccin").unwrap().background, 0x1E1E2E);
        assert_eq!(Theme::named("midnight-slate").unwrap().background, 0x0F172A);
        assert_eq!(Theme::named("obsidian-gold").unwrap().accent, 0xB08D57);
        assert_eq!(
            Theme::named("obsidian-interface").unwrap().background,
            0x050607
        );
        assert_eq!(Theme::named("github-dark").unwrap().accent, 0x58A6FF);
        assert_eq!(Theme::named("night-owl").unwrap().background, 0x011627);
        assert_eq!(Theme::named("everforest").unwrap().accent, 0xA7C080);
        assert_eq!(Theme::named("gruvbox").unwrap().accent, 0xFE8019);
        assert_eq!(Theme::named("monokai").unwrap().accent, 0xF92672);
        assert_eq!(Theme::named("one-dark").unwrap().accent, 0xC678DD);
        assert_eq!(Theme::named("solarized-dark").unwrap().background, 0x002B36);
        assert_eq!(Theme::named("carbon").unwrap().accent, 0xF59E0B);
        assert_eq!(
            Theme::named("tokyo-night").unwrap().effect,
            ShaderEffect::Aurora
        );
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
