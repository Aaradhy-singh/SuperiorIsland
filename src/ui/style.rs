use super::ExpandedSnapshots;
use super::common::{draw_button, draw_icon_label_pill};
use crate::notifications::NotificationAccess;
use crate::render::{DrawSurface, VectorIcon};
use crate::settings::{
    AccentMode, AnimatedBackground, BackdropMaterial, MonitorFollowMode, Settings, SpectrumStyle,
};
use crate::{
    ButtonRect, PREFS_ANIMATED_BG_BUTTON, PREFS_CLICK_THROUGH_BUTTON, PREFS_CLOCK_24H_BUTTON,
    PREFS_FOLLOW_BUTTON, PREFS_LANG_BUTTON, PREFS_MOTION_BUTTON, PREFS_OFFSET_LEFT_BUTTON,
    PREFS_OFFSET_RIGHT_BUTTON, PREFS_SHELF_PERSIST_BUTTON, PREFS_WEEKDAY_BUTTON, SCALE_PRESETS,
    SETTINGS_SAVE_ERROR, SHELL_EDGE_BUTTON, SHELL_FOCUS_BUTTON, SHELL_HIDE_NOW_BUTTON,
    SHELL_HOVER_BUTTON, SHELL_NOTIF_BUTTON, SHELL_PILL_MODE_BUTTON, SHELL_QUIT_NOW_BUTTON,
    SHELL_REMOVE_STARTUP_BUTTON, SHELL_SLIM_MAX_BUTTON, SHELL_TOP_GAP_BUTTON,
    STARTUP_SETTING_ERROR, STYLE_ACCENT_MODE_BUTTON, STYLE_AGENTS_BUTTON, STYLE_ANIM_BUTTON,
    STYLE_BACKDROP_BUTTON, STYLE_COLORS_BUTTON, STYLE_CUSTOM_ACCENT_BUTTON, STYLE_DND_BUTTON,
    STYLE_FULLSCREEN_BUTTON, STYLE_GAME_HUD_BUTTON, STYLE_LYRICS_BUTTON, STYLE_OPTIONS_BUTTON,
    STYLE_PAGE, STYLE_PAGE_COLORS, STYLE_PAGE_OPTIONS, STYLE_PAGE_PREFS, STYLE_PAGE_SHELL,
    STYLE_PREFS_BUTTON, STYLE_SHAPE_BUTTON, STYLE_SHELL_BUTTON, STYLE_SOUND_BUTTON,
    STYLE_SPECTRUM_BUTTON, STYLE_STARTUP_BUTTON, STYLE_THEME_SCROLL_PX, STYLE_WATER_BUTTON,
    STYLE_WEATHER_BUTTON, THEME_CARD_H, THEME_CARD_STRIDE_X, THEME_CARD_STRIDE_Y, THEME_CARD_W,
    THEME_GRID_COLS, THEME_VIEWPORT_BOTTOM, THEME_VIEWPORT_TOP, effective_pill_mode, i18n,
    is_cursor_hovering, max_theme_scroll_px, theme,
};
use std::sync::atomic::Ordering;

pub(crate) fn paint_settings_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let page = STYLE_PAGE.load(Ordering::SeqCst);
    draw_button(
        surface,
        strings.colors,
        STYLE_COLORS_BUTTON,
        theme,
        page == STYLE_PAGE_COLORS,
    );
    draw_button(
        surface,
        strings.options,
        STYLE_OPTIONS_BUTTON,
        theme,
        page == STYLE_PAGE_OPTIONS,
    );
    draw_button(
        surface,
        strings.prefs,
        STYLE_PREFS_BUTTON,
        theme,
        page == STYLE_PAGE_PREFS,
    );
    draw_button(
        surface,
        "SHELL",
        STYLE_SHELL_BUTTON,
        theme,
        page == STYLE_PAGE_SHELL,
    );

    if page == STYLE_PAGE_COLORS {
        let max_scroll = max_theme_scroll_px();
        let scroll_px = STYLE_THEME_SCROLL_PX
            .load(Ordering::SeqCst)
            .clamp(0, max_scroll);
        surface.push_clip_translate(
            18.0,
            THEME_VIEWPORT_TOP as f32 - 2.0,
            448.0,
            (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP + 4) as f32,
            0.0,
        );
        for (index, name) in theme::Theme::PRESET_NAMES.iter().enumerate() {
            let column = (index % THEME_GRID_COLS as usize) as i32;
            let row = (index / THEME_GRID_COLS as usize) as i32;
            let x = 20 + column * THEME_CARD_STRIDE_X;
            let y = THEME_VIEWPORT_TOP + row * THEME_CARD_STRIDE_Y - scroll_px;
            if y + THEME_CARD_H < THEME_VIEWPORT_TOP - 2 || y > THEME_VIEWPORT_BOTTOM + 2 {
                continue;
            }
            let rect = ButtonRect::new(x, y, THEME_CARD_W, THEME_CARD_H);
            let selected = settings.theme.preset_name() == Some(*name);
            let hovered = is_cursor_hovering(rect);
            let swatch = theme::Theme::named(name).unwrap_or_default();
            let card_fill = if selected {
                theme::Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.28)
            } else if hovered {
                theme::Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.16)
            } else {
                theme.card_rgb()
            };
            surface.fill_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                card_fill,
                0.92,
            );
            surface.draw_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                if selected { 1.5 } else { 1.0 },
                if selected || hovered {
                    theme.accent
                } else {
                    theme.border_rgb()
                },
                if selected {
                    0.95
                } else if hovered {
                    0.65
                } else {
                    0.38
                },
            );
            surface.fill_circle_alpha(x as f32 + 15.0, y as f32 + 17.0, 6.2, swatch.surface, 0.96);
            surface.fill_circle(x as f32 + 15.0, y as f32 + 17.0, 4.0, swatch.accent);
            surface.fill_circle(x as f32 + 17.5, y as f32 + 14.0, 1.6, swatch.secondary);
            surface.draw_caption(
                theme::Theme::display_label(name),
                x + 26,
                y + 8,
                THEME_CARD_W - 30,
                theme.text,
            );
        }
        surface.pop_clip_translate(0.0);

        if max_scroll > 0 {
            let track_h = (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP) as f32;
            surface.fill_rounded_rect_f(
                470.0,
                THEME_VIEWPORT_TOP as f32,
                5.0,
                track_h,
                2.5,
                theme.card_rgb(),
                0.65,
            );
            let rows = (theme::Theme::PRESET_NAMES.len() as f32 / THEME_GRID_COLS as f32).ceil();
            let total_h = (rows * THEME_CARD_STRIDE_Y as f32).max(track_h);
            let thumb_h = (track_h * (track_h / total_h)).max(24.0);
            let thumb_y = THEME_VIEWPORT_TOP as f32
                + ((scroll_px as f32 / max_scroll as f32) * (track_h - thumb_h));
            surface.fill_rounded_rect_f(470.0, thumb_y, 5.0, thumb_h, 2.5, theme.accent, 0.85);
        }
        draw_button(
            surface,
            &format!("ACCENT: {}", settings.accent_mode.label()),
            STYLE_ACCENT_MODE_BUTTON,
            theme,
            settings.accent_mode != AccentMode::Theme,
        );
        draw_button(
            surface,
            "CUSTOM",
            STYLE_CUSTOM_ACCENT_BUTTON,
            theme,
            settings.theme.preset_name().is_none(),
        );
        draw_button(
            surface,
            &format!("MAT: {}", settings.backdrop_material.label()),
            STYLE_BACKDROP_BUTTON,
            theme,
            settings.backdrop_material != BackdropMaterial::None,
        );
        draw_button(
            surface,
            &format!("ANIM: {}", settings.animation_style.label()),
            STYLE_ANIM_BUTTON,
            theme,
            true,
        );
    } else if page == STYLE_PAGE_OPTIONS {
        draw_button(
            surface,
            if settings.fullscreen_hidden {
                "FULLSCREEN HIDE: ON"
            } else {
                "FULLSCREEN HIDE: OFF"
            },
            STYLE_FULLSCREEN_BUTTON,
            theme,
            settings.fullscreen_hidden,
        );
        draw_button(
            surface,
            &format!("SHAPE: {}", settings.shape.label()),
            STYLE_SHAPE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.start_with_windows {
                "STARTUP: ON"
            } else {
                "STARTUP: OFF"
            },
            STYLE_STARTUP_BUTTON,
            theme,
            settings.start_with_windows,
        );
        draw_button(
            surface,
            if settings.timer_alerts_enabled {
                "TIMER SOUND: ON"
            } else {
                "TIMER SOUND: OFF"
            },
            STYLE_SOUND_BUTTON,
            theme,
            settings.timer_alerts_enabled,
        );
        draw_button(
            surface,
            &format!("SPECTRUM: {}", settings.spectrum_style.label()),
            STYLE_SPECTRUM_BUTTON,
            theme,
            settings.spectrum_style != SpectrumStyle::Off,
        );
        draw_button(
            surface,
            if settings.game_overlay_enabled {
                "TELEMETRY HUD: ON"
            } else {
                "TELEMETRY HUD: OFF"
            },
            STYLE_GAME_HUD_BUTTON,
            theme,
            settings.game_overlay_enabled,
        );
        draw_button(
            surface,
            if settings.respect_dnd {
                "RESPECT DND: ON"
            } else {
                "RESPECT DND: OFF"
            },
            STYLE_DND_BUTTON,
            theme,
            settings.respect_dnd,
        );
        draw_button(
            surface,
            if settings.weather_enabled {
                "WEATHER: ON"
            } else {
                "WEATHER: OFF"
            },
            STYLE_WEATHER_BUTTON,
            theme,
            settings.weather_enabled,
        );
        draw_button(
            surface,
            if settings.lyrics_enabled {
                "LYRICS: ON"
            } else {
                "LYRICS: OFF"
            },
            STYLE_LYRICS_BUTTON,
            theme,
            settings.lyrics_enabled,
        );
        draw_button(
            surface,
            if settings.water_reminder_enabled {
                "WATER: ON"
            } else {
                "WATER: OFF"
            },
            STYLE_WATER_BUTTON,
            theme,
            settings.water_reminder_enabled,
        );
        draw_button(
            surface,
            if settings.agents_enabled {
                "AGENTS: ON"
            } else {
                "AGENTS: OFF"
            },
            STYLE_AGENTS_BUTTON,
            theme,
            settings.agents_enabled,
        );
    } else if page == STYLE_PAGE_PREFS {
        draw_button(
            surface,
            if settings.reduced_motion {
                "REDUCED MOTION: ON"
            } else {
                "REDUCED MOTION: OFF"
            },
            PREFS_MOTION_BUTTON,
            theme,
            settings.reduced_motion,
        );
        draw_button(
            surface,
            if settings.click_through_collapsed {
                "CLICK-THROUGH: ON"
            } else {
                "CLICK-THROUGH: OFF"
            },
            PREFS_CLICK_THROUGH_BUTTON,
            theme,
            settings.click_through_collapsed,
        );
        draw_button(
            surface,
            settings.follow_mode.label(),
            PREFS_FOLLOW_BUTTON,
            theme,
            settings.follow_mode == MonitorFollowMode::MouseCursor,
        );
        draw_button(
            surface,
            settings.language.label(),
            PREFS_LANG_BUTTON,
            theme,
            false,
        );
        draw_button(
            surface,
            if settings.shelf_persist {
                "SHELF SAVE: ON"
            } else {
                "SHELF SAVE: OFF"
            },
            PREFS_SHELF_PERSIST_BUTTON,
            theme,
            settings.shelf_persist,
        );
        draw_button(
            surface,
            settings.animated_background.label(),
            PREFS_ANIMATED_BG_BUTTON,
            theme,
            settings.animated_background != AnimatedBackground::Off,
        );
        draw_button(surface, "SHIFT <", PREFS_OFFSET_LEFT_BUTTON, theme, false);
        draw_button(surface, "SHIFT >", PREFS_OFFSET_RIGHT_BUTTON, theme, false);
        draw_button(
            surface,
            if settings.first_day_monday {
                "CAL: MON"
            } else {
                "CAL: SUN"
            },
            PREFS_WEEKDAY_BUTTON,
            theme,
            settings.first_day_monday,
        );
        draw_button(
            surface,
            if settings.clock_24h {
                "CLK: 24H"
            } else {
                "CLK: 12H"
            },
            PREFS_CLOCK_24H_BUTTON,
            theme,
            settings.clock_24h,
        );
    } else {
        for (i, pct) in SCALE_PRESETS.iter().enumerate() {
            draw_button(
                surface,
                &format!("{pct}%"),
                ButtonRect::new(20 + i as i32 * 78, 130, 74, 26),
                theme,
                settings.scale_percent == *pct,
            );
        }
        draw_button(
            surface,
            &format!("TOP GAP: {}PX", settings.effective_top_gap_dip()),
            SHELL_TOP_GAP_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            settings.edge.label(),
            SHELL_EDGE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.hover_open {
                "HOVER: ON"
            } else {
                "HOVER: OFF"
            },
            SHELL_HOVER_BUTTON,
            theme,
            settings.hover_open,
        );
        draw_button(
            surface,
            if settings.slim_on_maximized {
                "SLIM MAX: ON"
            } else {
                "SLIM MAX: OFF"
            },
            SHELL_SLIM_MAX_BUTTON,
            theme,
            settings.slim_on_maximized,
        );
        draw_button(
            surface,
            &format!("PILL: {}", effective_pill_mode(settings).label()),
            SHELL_PILL_MODE_BUTTON,
            theme,
            true,
        );
        draw_button(
            surface,
            if settings.focus_mode {
                "FOCUS: ON"
            } else {
                "FOCUS: OFF"
            },
            SHELL_FOCUS_BUTTON,
            theme,
            settings.focus_mode,
        );
        let notif_label = match snaps.notifications.access {
            NotificationAccess::RequiresPackageIdentity => "NOTIF: MSIX ID",
            NotificationAccess::PermissionDenied => "NOTIF: DENIED",
            NotificationAccess::Unavailable => "NOTIF: N/A OS",
            NotificationAccess::Allowed | NotificationAccess::Disabled => {
                if settings.notifications_enabled {
                    "NOTIFS: ON"
                } else {
                    "NOTIFS: OFF"
                }
            }
        };
        draw_button(
            surface,
            notif_label,
            SHELL_NOTIF_BUTTON,
            theme,
            settings.notifications_enabled,
        );
        draw_button(surface, "HIDE PILL", SHELL_HIDE_NOW_BUTTON, theme, false);
        draw_icon_label_pill(
            surface,
            VectorIcon::Startup,
            "RM STARTUP",
            SHELL_REMOVE_STARTUP_BUTTON,
            theme,
            false,
        );
        draw_icon_label_pill(
            surface,
            VectorIcon::PowerExit,
            "QUIT APP",
            SHELL_QUIT_NOW_BUTTON,
            theme,
            true,
        );
    }

    if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption("Could not save settings.", 20, 279, 456, theme.warning);
    } else if page == STYLE_PAGE_OPTIONS && STARTUP_SETTING_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption(
            "Could not update startup entry.",
            20,
            279,
            456,
            theme.warning,
        );
    }
}
