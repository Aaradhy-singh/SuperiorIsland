use super::ExpandedSnapshots;
use super::common::draw_button;
use crate::media::{
    PlaybackState, current_windows_ticks, format_duration_ms, interpolated_position_ms,
    timeline_fraction,
};
use crate::render::{DrawSurface, ThumbnailSpec, VectorIcon};
use crate::settings::{Settings, SpectrumStyle};
use crate::spectrum::{self, SPECTRUM_BANDS};
use crate::{ButtonRect, ONBOARDING_GOT_IT_BUTTON, i18n, media_title, theme, truncate_text};

pub(crate) fn paint_spectrum(
    surface: &mut DrawSurface<'_>,
    style: SpectrumStyle,
    snap: &spectrum::SpectrumSnapshot,
    rect: ButtonRect,
    theme: theme::Theme,
) {
    if style == SpectrumStyle::Off {
        return;
    }
    match style {
        SpectrumStyle::Bars | SpectrumStyle::Led => {
            let count = SPECTRUM_BANDS as i32;
            let gap = 3;
            let bar_w = ((rect.width - gap * (count - 1)) / count).max(4);
            for (idx, level) in snap.bands.iter().enumerate() {
                let x = rect.x + idx as i32 * (bar_w + gap);
                let fill_h = ((rect.height as f32) * level.clamp(0.08, 1.0)).round() as i32;
                let y = rect.y + (rect.height - fill_h);
                let color = if style == SpectrumStyle::Led && *level > 0.72 {
                    theme.warning
                } else if *level > 0.12 {
                    theme.accent
                } else {
                    theme.background
                };
                if *level > 0.12 {
                    surface.fill_rounded_rect(x, y, bar_w, fill_h, 2.0, color);
                } else {
                    surface.fill_rounded_rect_f(
                        x as f32,
                        rect.y as f32 + rect.height as f32 - 4.0,
                        bar_w as f32,
                        3.0,
                        1.5,
                        theme.text,
                        0.15,
                    );
                }
            }
        }
        SpectrumStyle::Orb => {
            let cx = rect.x as f32 + rect.width as f32 * 0.5;
            let cy = rect.y as f32 + rect.height as f32 * 0.5;
            let r = (rect.height as f32 * 0.28) + snap.peak * (rect.height as f32 * 0.24);
            surface.draw_circle(cx, cy, r + 4.0, 1.5, theme.background);
            surface.fill_circle(cx, cy, r, theme.accent);
        }
        SpectrumStyle::Off => {}
    }
}

pub(crate) fn paint_media_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    surface.fill_radial_glow(53.0, 125.0, 56.0, 48.0, theme.accent, 0.22);
    if let Some(art) = snaps.media.art.as_ref() {
        surface.draw_bgra_thumbnail(ThumbnailSpec {
            x: 20,
            y: 92,
            width: 66,
            height: 66,
            img_w: art.width,
            img_h: art.height,
            bgra_top_down: &art.bgra,
        });
        surface.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 10.0, 1.0, theme.border_rgb(), 0.55);
    } else {
        surface.fill_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, theme.card_rgb(), 0.92);
        surface.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, 1.0, theme.border_rgb(), 0.4);
        surface.fill_circle_alpha(53.0, 125.0, 18.0, theme.accent, 0.16);
        surface.draw_icon(VectorIcon::TabMedia, 53.0, 125.0, 22.0, theme.accent, 1.0);
    }

    draw_button(
        surface,
        "AUTO",
        ButtonRect::new(96, 92, 60, 26),
        theme,
        snaps.media.sources.len() <= 1,
    );
    for (idx, src) in snaps.media.sources.iter().take(3).enumerate() {
        let bx = 164 + idx as i32 * 106;
        draw_button(
            surface,
            &truncate_text(&src.label, 11),
            ButtonRect::new(bx, 92, 100, 26),
            theme,
            src.aumid == snaps.media.source_id && snaps.media.sources.len() > 1,
        );
    }

    let playback = match snaps.media.playback {
        PlaybackState::Playing => "Playing",
        PlaybackState::Paused => "Paused",
        PlaybackState::Stopped => "Stopped",
        PlaybackState::Unknown => strings.now_playing,
    };
    let subtitle = if snaps.media.artist.is_empty() {
        playback.to_owned()
    } else {
        format!("{playback} · {}", snaps.media.artist)
    };
    surface.draw_text(
        &media_title(&snaps.media, strings),
        96,
        122,
        380,
        theme.text,
        true,
    );
    surface.draw_text(
        &truncate_text(&subtitle, 46),
        96,
        140,
        380,
        theme.muted,
        false,
    );

    let live_pos = interpolated_position_ms(&snaps.media, current_windows_ticks());
    let frac = timeline_fraction(live_pos, snaps.media.duration_ms);
    surface.fill_rounded_rect_f(20.0, 166.0, 456.0, 5.0, 2.5, theme.card_rgb(), 0.95);
    let fill_w = 456.0 * frac;
    if fill_w > 0.5 {
        surface.fill_rounded_rect_f(20.0, 166.0, fill_w.max(5.0), 5.0, 2.5, theme.accent, 1.0);
    }
    if snaps.media.duration_ms > 0 {
        let kx = 20.0 + fill_w;
        surface.fill_circle_alpha(kx, 168.5, 8.5, theme.accent, 0.28);
        surface.fill_circle(kx, 168.5, 4.5, theme.text);
    }

    surface.draw_caption(&format_duration_ms(live_pos), 20, 177, 56, theme.muted);
    surface.draw_caption(
        &format_duration_ms(snaps.media.duration_ms),
        426,
        177,
        52,
        theme.muted,
    );
    paint_spectrum(
        surface,
        settings.spectrum_style,
        &snaps.spectrum,
        ButtonRect::new(84, 177, 328, 20),
        theme,
    );

    let prev_rect = ButtonRect::new(20, 206, 142, 42);
    let play_rect = ButtonRect::new(177, 206, 142, 42);
    let next_rect = ButtonRect::new(334, 206, 142, 42);
    draw_button(surface, "", prev_rect, theme, false);
    surface.draw_icon(VectorIcon::Prev, 91.0, 227.0, 19.0, theme.text, 1.0);
    draw_button(surface, "", play_rect, theme, true);
    let play_fg = theme::Theme::contrast_fg(theme.accent);
    let play_icon = match snaps.media.playback {
        PlaybackState::Playing => VectorIcon::Pause,
        _ => VectorIcon::Play,
    };
    surface.draw_icon(play_icon, 248.0, 227.0, 21.0, play_fg, 1.0);
    draw_button(surface, "", next_rect, theme, false);
    surface.draw_icon(VectorIcon::Next, 405.0, 227.0, 19.0, theme.text, 1.0);

    if !settings.onboarding_completed {
        surface.draw_text(strings.onboarding_msg, 20, 266, 380, theme.muted, false);
        draw_button(
            surface,
            strings.got_it,
            ONBOARDING_GOT_IT_BUTTON,
            theme,
            true,
        );
    } else {
        let src_name = if snaps.media.source_label.is_empty() {
            "Auto"
        } else {
            &snaps.media.source_label
        };
        let footer = format!(
            "{}  ·  Spectrum: {}  ·  {}",
            src_name,
            settings.spectrum_style.label(),
            settings.theme.effect.label()
        );
        surface.draw_caption(&footer, 20, 268, 456, theme.muted);
    }
}
