use super::ExpandedSnapshots;
use super::common::{draw_glass_card, draw_icon_pill};
use crate::audio::AudioAvailability;
use crate::render::{DrawSurface, VectorIcon};
use crate::{ButtonRect, i18n, theme, truncate_text};

pub(crate) fn paint_volume_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    draw_glass_card(surface, 20.0, 90.0, 222.0, 68.0, 12.0, theme);
    let vol_lbl = match snaps.audio.availability {
        AudioAvailability::Ready => {
            let v = snaps
                .audio
                .volume_percent
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "N/A".to_owned());
            let m = if snaps.audio.muted == Some(true) {
                "Muted"
            } else {
                "Live"
            };
            format!("Output {v} · {m}")
        }
        AudioAvailability::Unavailable => strings.output_unavailable.to_owned(),
    };
    surface.draw_text(
        &truncate_text(&vol_lbl, 22),
        28,
        93,
        206,
        theme.accent,
        true,
    );
    surface.fill_rounded_rect(28, 114, 206, 7, 3.5, theme.background);
    if let Some(pct) = snaps.audio.volume_percent {
        let fill = (206 * pct.min(100) as i32) / 100;
        if fill > 0 {
            surface.fill_rounded_rect(28, 114, fill.max(6), 7, 3.5, theme.accent);
        }
        surface.fill_circle(28.0 + fill as f32, 117.5, 4.5, theme.text);
    }
    draw_icon_pill(
        surface,
        VectorIcon::VolDown,
        ButtonRect::new(28, 128, 62, 26),
        theme,
        false,
        false,
    );
    draw_icon_pill(
        surface,
        VectorIcon::VolMute,
        ButtonRect::new(97, 128, 68, 26),
        theme,
        snaps.audio.muted == Some(true),
        false,
    );
    draw_icon_pill(
        surface,
        VectorIcon::VolUp,
        ButtonRect::new(172, 128, 62, 26),
        theme,
        false,
        false,
    );

    draw_glass_card(surface, 254.0, 90.0, 222.0, 68.0, 12.0, theme);
    let bri_lbl = snaps
        .brightness
        .percent
        .map(|p| format!("Display {p}%"))
        .unwrap_or_else(|| "Display N/A".to_owned());
    surface.draw_text(&bri_lbl, 262, 93, 206, theme.accent, true);
    surface.fill_rounded_rect(262, 114, 206, 7, 3.5, theme.background);
    if let Some(bp) = snaps.brightness.percent {
        let fill = (206 * bp.min(100) as i32) / 100;
        if fill > 0 {
            surface.fill_rounded_rect(262, 114, fill.max(6), 7, 3.5, theme.accent);
        }
        surface.fill_circle(262.0 + fill as f32, 117.5, 4.5, theme.text);
    }
    draw_icon_pill(
        surface,
        VectorIcon::BrightDown,
        ButtonRect::new(262, 128, 98, 26),
        theme,
        false,
        false,
    );
    draw_icon_pill(
        surface,
        VectorIcon::BrightUp,
        ButtonRect::new(370, 128, 98, 26),
        theme,
        false,
        false,
    );

    let quick_tiles = [
        (VectorIcon::Wifi, snaps.controls.wifi_on == Some(true)),
        (
            VectorIcon::Bluetooth,
            snaps.controls.bluetooth_on == Some(true),
        ),
        (
            if snaps.audio.mic_muted == Some(true) {
                VectorIcon::MicOff
            } else {
                VectorIcon::Mic
            },
            snaps.audio.mic_muted == Some(true),
        ),
        (VectorIcon::NightTint, snaps.controls.night_tint_on),
        (VectorIcon::ColorPicker, false),
        (VectorIcon::CameraShot, false),
        (VectorIcon::OcrScan, false),
        (VectorIcon::LockScreen, false),
    ];
    for (idx, (icon, active)) in quick_tiles.into_iter().enumerate() {
        draw_icon_pill(
            surface,
            icon,
            ButtonRect::new(20 + idx as i32 * 58, 166, 50, 32),
            theme,
            active,
            false,
        );
    }

    if snaps.audio.sessions.is_empty() {
        draw_glass_card(surface, 20.0, 206.0, 456.0, 74.0, 10.0, theme);
        surface.draw_centered_text(
            "No active audio streams — play audio to mix per-app",
            28,
            224,
            440,
            36,
            theme.muted,
        );
    } else {
        for (idx, sess) in snaps.audio.sessions.iter().take(3).enumerate() {
            let ry = 206 + idx as i32 * 24;
            let muted_tag = if sess.muted { " [M]" } else { "" };
            surface.fill_rounded_rect_f(20.0, ry as f32, 290.0, 21.0, 6.0, theme.card_rgb(), 0.45);
            surface.draw_caption(
                &truncate_text(
                    &format!("{} {}%{muted_tag}", sess.label, sess.volume_percent),
                    34,
                ),
                28,
                ry + 2,
                274,
                if sess.muted { theme.muted } else { theme.text },
            );
            draw_icon_pill(
                surface,
                VectorIcon::Minus,
                ButtonRect::new(316, ry, 46, 21),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Plus,
                ButtonRect::new(368, ry, 46, 21),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::VolMute,
                ButtonRect::new(420, ry, 56, 21),
                theme,
                sess.muted,
                false,
            );
        }
    }
}
