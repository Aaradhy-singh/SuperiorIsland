use super::ExpandedSnapshots;
use super::common::{draw_button, draw_glass_card, draw_icon_pill};
use crate::lyrics::{self, LyricsStatus};
use crate::media::{
    PlaybackState, format_duration_ms, interpolated_position_ms, timeline_fraction,
};
use crate::render::{DrawSurface, ThumbnailSpec, VectorIcon};
use crate::{
    LYRICS_PLAIN_SCROLL, MEDIA_AUTO_BUTTON, MEDIA_LYR_BACK_BUTTON, MEDIA_LYR_ENABLE_BUTTON,
    MEDIA_LYR_OFFSET_DOWN_BUTTON, MEDIA_LYR_OFFSET_UP_BUTTON, MEDIA_LYR_REFRESH_BUTTON,
    MEDIA_LYR_SCROLL_DOWN_BUTTON, MEDIA_LYR_SCROLL_UP_BUTTON, MEDIA_LYRICS_BUTTON,
    MEDIA_LYRICS_VIEW, ONBOARDING_GOT_IT_BUTTON, SPECTRUM, i18n, media_title,
    settings::{Settings, SpectrumStyle},
    theme, truncate_text,
};
use std::sync::atomic::Ordering;

pub(crate) fn paint_media_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
    now_ticks: i64,
) {
    let live_pos = interpolated_position_ms(&snaps.media, now_ticks);

    if MEDIA_LYRICS_VIEW.load(Ordering::SeqCst) {
        draw_button(surface, "< PLAYER", MEDIA_LYR_BACK_BUTTON, theme, false);
        draw_button(
            surface,
            if settings.lyrics_enabled {
                "LYRICS: ON"
            } else {
                "LYRICS: OFF"
            },
            MEDIA_LYR_ENABLE_BUTTON,
            theme,
            settings.lyrics_enabled,
        );
        draw_button(
            surface,
            "-250ms",
            MEDIA_LYR_OFFSET_DOWN_BUTTON,
            theme,
            false,
        );
        draw_glass_card(surface, 282.0, 92.0, 76.0, 26.0, 7.0, theme);
        surface.draw_caption_centered(
            &format!("{:+}ms", settings.lyrics_offset_ms),
            282,
            92,
            76,
            26,
            theme.text,
        );
        draw_button(surface, "+250ms", MEDIA_LYR_OFFSET_UP_BUTTON, theme, false);
        draw_icon_pill(
            surface,
            VectorIcon::Refresh,
            MEDIA_LYR_REFRESH_BUTTON,
            theme,
            false,
            false,
        );

        draw_glass_card(surface, 20.0, 124.0, 456.0, 128.0, 11.0, theme);
        let track_hdr = if snaps.media.title.is_empty() {
            "No active track".to_owned()
        } else if snaps.media.artist.is_empty() {
            snaps.media.title.clone()
        } else {
            format!("{} — {}", snaps.media.title, snaps.media.artist)
        };
        surface.draw_caption(&truncate_text(&track_hdr, 44), 30, 129, 320, theme.muted);
        let badge = match snaps.lyrics.status {
            LyricsStatus::Ready if snaps.lyrics.is_synced => "SYNCED",
            LyricsStatus::Ready if snaps.lyrics.instrumental => "INSTRUMENTAL",
            LyricsStatus::Ready => "PLAIN",
            LyricsStatus::Loading => "LOADING",
            LyricsStatus::Disabled => "OFF",
            LyricsStatus::Unavailable => "UNAVAILABLE",
        };
        surface.draw_caption_centered(badge, 376, 128, 92, 16, theme.accent);

        match snaps.lyrics.status {
            LyricsStatus::Disabled => {
                surface.draw_centered_text(
                    "Lyrics lookup (lrclib.net) is off by default.",
                    30,
                    162,
                    436,
                    22,
                    theme.text,
                );
                surface.draw_caption_centered(
                    "Toggle LYRICS: ON above or in Style > Options.",
                    30,
                    190,
                    436,
                    18,
                    theme.muted,
                );
            }
            LyricsStatus::Loading => {
                surface.draw_centered_text(
                    "Fetching lyrics from lrclib.net...",
                    30,
                    174,
                    436,
                    24,
                    theme.muted,
                );
            }
            LyricsStatus::Unavailable => {
                surface.draw_centered_text(
                    &truncate_text(&snaps.lyrics.status_note, 52),
                    30,
                    174,
                    436,
                    24,
                    theme.muted,
                );
            }
            LyricsStatus::Ready if snaps.lyrics.instrumental => {
                surface.draw_centered_text("Instrumental track", 30, 174, 436, 24, theme.accent);
            }
            LyricsStatus::Ready if snaps.lyrics.is_synced => {
                let (cur_opt, cur_line, next_line) = lyrics::active_and_next_lines(
                    &snaps.lyrics,
                    live_pos,
                    settings.lyrics_offset_ms,
                );
                if let Some(prev_idx) = cur_opt.and_then(|i| i.checked_sub(1))
                    && let Some(prev) = snaps.lyrics.lines.get(prev_idx)
                {
                    surface.draw_caption_centered(
                        &truncate_text(&prev.text, 56),
                        28,
                        148,
                        440,
                        18,
                        theme.muted,
                    );
                }
                if let Some(cur) = cur_line {
                    surface.fill_rounded_rect_f(28.0, 171.0, 440.0, 28.0, 8.0, theme.accent, 0.22);
                    surface.draw_centered_text(
                        &truncate_text(&cur.text, 48),
                        34,
                        173,
                        428,
                        24,
                        theme.text,
                    );
                }
                if let Some(next) = next_line {
                    surface.draw_caption_centered(
                        &truncate_text(&next.text, 56),
                        28,
                        204,
                        440,
                        18,
                        theme.muted,
                    );
                }
                if let Some(n2) = cur_opt.and_then(|i| snaps.lyrics.lines.get(i + 2)) {
                    surface.draw_caption_centered(
                        &truncate_text(&n2.text, 56),
                        28,
                        226,
                        440,
                        18,
                        theme.muted,
                    );
                }
            }
            LyricsStatus::Ready => {
                let max_scroll = snaps.lyrics.lines.len().saturating_sub(4);
                let start = LYRICS_PLAIN_SCROLL.load(Ordering::SeqCst).min(max_scroll);
                for (row, line) in snaps.lyrics.lines.iter().skip(start).take(4).enumerate() {
                    let y = 152 + row as i32 * 23;
                    surface.draw_text(
                        &truncate_text(&line.text, 50),
                        30,
                        y,
                        404,
                        if row == 0 { theme.text } else { theme.muted },
                        row == 0,
                    );
                }
                draw_icon_pill(
                    surface,
                    VectorIcon::ChevronLeft,
                    MEDIA_LYR_SCROLL_UP_BUTTON,
                    theme,
                    false,
                    false,
                );
                draw_icon_pill(
                    surface,
                    VectorIcon::ChevronRight,
                    MEDIA_LYR_SCROLL_DOWN_BUTTON,
                    theme,
                    false,
                    false,
                );
            }
        }

        draw_icon_pill(
            surface,
            VectorIcon::Prev,
            crate::ButtonRect::new(20, 258, 144, 28),
            theme,
            false,
            false,
        );
        let play_icon = match snaps.media.playback {
            PlaybackState::Playing => VectorIcon::Pause,
            _ => VectorIcon::Play,
        };
        draw_icon_pill(
            surface,
            play_icon,
            crate::ButtonRect::new(176, 258, 144, 28),
            theme,
            true,
            false,
        );
        draw_icon_pill(
            surface,
            VectorIcon::Next,
            crate::ButtonRect::new(332, 258, 144, 28),
            theme,
            false,
            false,
        );
        return;
    }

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
        MEDIA_AUTO_BUTTON,
        theme,
        snaps.media.sources.len() <= 1,
    );
    for (idx, src) in snaps.media.sources.iter().take(2).enumerate() {
        let bx = 158 + idx as i32 * 92;
        draw_button(
            surface,
            &truncate_text(&src.label, 9),
            crate::ButtonRect::new(bx, 92, 86, 26),
            theme,
            src.aumid == snaps.media.source_id && snaps.media.sources.len() > 1,
        );
    }
    draw_button(
        surface,
        "LYRICS",
        MEDIA_LYRICS_BUTTON,
        theme,
        settings.lyrics_enabled && snaps.lyrics.status == LyricsStatus::Ready,
    );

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

    let spec = &snaps.spectrum;
    if settings.spectrum_style != SpectrumStyle::Off && SPECTRUM.get().is_some() {
        let bar_w = 18.0;
        let gap = 8.0;
        let total_w = 12.0 * bar_w + 11.0 * gap;
        let sx = 248.0 - total_w * 0.5;
        let base_y = 196.0;
        for i in 0..12 {
            let level = if spec.active { spec.bands[i] } else { 0.05 };
            let bh = (level * 15.0).max(2.5);
            let bx = sx + i as f32 * (bar_w + gap);
            match settings.spectrum_style {
                SpectrumStyle::Bars => {
                    surface.fill_rounded_rect_f(
                        bx,
                        base_y - bh,
                        bar_w,
                        bh,
                        2.5,
                        if spec.active {
                            theme.accent
                        } else {
                            theme.border_rgb()
                        },
                        if spec.active { 0.88 } else { 0.35 },
                    );
                }
                SpectrumStyle::Orb => {
                    let cy = 187.0 - level * 5.0;
                    surface.fill_circle_alpha(
                        bx + bar_w * 0.5,
                        cy,
                        2.5 + level * 4.5,
                        theme.accent,
                        if spec.active { 0.78 } else { 0.30 },
                    );
                }
                SpectrumStyle::Led => {
                    let segs = ((level * 4.0).round() as usize).clamp(1, 4);
                    for s in 0..segs {
                        let sy = base_y - (s as f32 + 1.0) * 4.0;
                        let col = if s >= 3 { theme.warning } else { theme.accent };
                        surface.fill_rounded_rect_f(
                            bx,
                            sy,
                            bar_w,
                            2.8,
                            1.0,
                            col,
                            if spec.active { 0.90 } else { 0.25 },
                        );
                    }
                }
                SpectrumStyle::Off => {}
            }
        }
    }

    let prev_rect = crate::ButtonRect::new(20, 206, 142, 42);
    let play_rect = crate::ButtonRect::new(177, 206, 142, 42);
    let next_rect = crate::ButtonRect::new(334, 206, 142, 42);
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
    } else if settings.lyrics_enabled && snaps.lyrics.status == LyricsStatus::Ready {
        let (_, cur_line, _) =
            lyrics::active_and_next_lines(&snaps.lyrics, live_pos, settings.lyrics_offset_ms);
        if let Some(cur) = cur_line {
            surface.draw_caption(
                &truncate_text(&format!("Lyrics: {}", cur.text), 60),
                20,
                268,
                456,
                theme.accent,
            );
            return;
        }
        let footer = if snaps.lyrics.instrumental {
            "Instrumental track · Tap LYRICS for details".to_owned()
        } else {
            "Lyrics ready · Tap LYRICS to view".to_owned()
        };
        surface.draw_caption(&footer, 20, 268, 456, theme.muted);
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
