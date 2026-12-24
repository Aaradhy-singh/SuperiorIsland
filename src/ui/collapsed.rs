use super::ExpandedSnapshots;
use crate::render::{DrawSurface, RadialGlowSpec, RoundedBounds, ThumbnailSpec, VectorIcon};
use crate::settings::{CollapsedPillMode, Settings};
use crate::system::BatteryStatus;
use crate::weather::WeatherStatus;
use crate::{
    AUDIO_ALERT_ACTIVE, AUDIO_ALERT_TEXT, Availability, BT_ALERT_ACTIVE, BT_ALERT_TEXT,
    FOCUS_RECAP_ACTIVE, FOCUS_RECAP_TEXT, FocusPhase, LOOKUP_UI_OPEN, MAXIMIZED_SLIM,
    NOTIF_ALERT_ACTIVE, NOTIF_ALERT_DATA, PlaybackState, SLIM_COLLAPSED_WIDTH, SPRING_RIG,
    TIMER_MODE, TIMER_MODE_POMODORO, TIMER_MODE_STOPWATCH, calendar, countdown_status,
    effective_pill_mode, format_network_rate, format_stopwatch, format_timer, i18n, media_title,
    stopwatch_status, theme, truncate_text, weather, with_pomodoro,
};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub(crate) fn paint_collapsed_overlay(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    settings: &Settings,
    theme: theme::Theme,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
) {
    if !LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
        if !(settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst))
            && NOTIF_ALERT_ACTIVE.load(Ordering::SeqCst)
            && let Some(banner) = NOTIF_ALERT_DATA
                .get()
                .and_then(|m| m.lock().ok().and_then(|g| g.clone()))
        {
            surface.fill_circle_alpha(22.0, 21.0, 12.0, theme.accent, 0.20);
            surface.draw_icon(VectorIcon::Bell, 22.0, 21.0, 15.0, theme.accent, 0.98);
            let title = banner.banner_title();
            let sub = banner.banner_subtitle();
            let has_sub = !sub.is_empty() && sub != title;
            let text_w = (width_dip - 92).max(110);
            if has_sub {
                surface.draw_text(&truncate_text(&title, 26), 40, 5, text_w, theme.text, true);
                surface.draw_caption(&truncate_text(&sub, 34), 40, 22, text_w, theme.muted);
            } else {
                surface.draw_text(&truncate_text(&title, 26), 40, 12, text_w, theme.text, true);
            }
            let badge_x = (width_dip - 48) as f32;
            surface.fill_rounded_rect_f(badge_x, 12.0, 36.0, 18.0, 9.0, theme.accent, 0.22);
            surface.draw_rounded_rect_f(badge_x, 12.0, 36.0, 18.0, 9.0, 1.0, theme.accent, 0.55);
            surface.draw_caption_centered("NEW", badge_x as i32, 13, 36, 16, theme.accent);
            return;
        }
        match effective_pill_mode(settings) {
            CollapsedPillMode::Telemetry => {
                let cpu = snaps.system.cpu_percent.unwrap_or(0);
                let gpu = snaps.system.gpu_percent.unwrap_or(0);
                let ram = snaps.system.memory_percent.unwrap_or(0);
                surface.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
                surface.draw_icon(VectorIcon::ModeCpu, 22.0, 21.0, 14.0, theme.accent, 0.95);
                let avail_w = (width_dip - 54).max(160);
                let stride = avail_w / 3;
                let bar_w = (stride - 10).max(46) as f32;
                let meter_specs = [
                    ("CPU", cpu, theme.accent, 39),
                    ("GPU", gpu, theme.secondary, 39 + stride),
                    ("RAM", ram, theme.success, 39 + stride * 2),
                ];
                for (lbl, pct, col, mx) in meter_specs {
                    if mx + bar_w as i32 > width_dip - 12 {
                        continue;
                    }
                    surface.draw_caption(&format!("{lbl} {pct}%"), mx, 6, stride - 4, theme.text);
                    surface.fill_rounded_rect_f(
                        mx as f32,
                        26.0,
                        bar_w,
                        5.0,
                        2.5,
                        theme.card_rgb(),
                        0.75,
                    );
                    let fw = (bar_w * (pct.min(100) as f32 / 100.0)).max(5.0);
                    surface.fill_rounded_rect_f(mx as f32, 26.0, fw, 5.0, 2.5, col, 0.92);
                }
                if snaps.privacy.camera_active || snaps.privacy.microphone_active {
                    surface.fill_circle((width_dip - 11) as f32, 21.0, 3.2, theme.warning);
                }
                return;
            }
            CollapsedPillMode::NetSpeed => {
                let (down_str, up_str, down_bps, up_bps) = match (
                    snaps.system.download_bytes_per_second,
                    snaps.system.upload_bytes_per_second,
                ) {
                    (Some(d), Some(u)) => (
                        format_network_rate(d),
                        format_network_rate(u),
                        d as f32,
                        u as f32,
                    ),
                    _ => ("--".to_owned(), "--".to_owned(), 0.0, 0.0),
                };
                surface.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
                surface.draw_icon(VectorIcon::ModeNet, 22.0, 21.0, 14.0, theme.accent, 0.95);
                let avail_w = (width_dip - 56).max(140);
                let half_w = avail_w / 2;
                let bar_w = (half_w - 12).max(52) as f32;
                surface.draw_caption(&format!("DN {down_str}"), 39, 6, half_w - 6, theme.text);
                surface.fill_rounded_rect_f(39.0, 26.0, bar_w, 5.0, 2.5, theme.card_rgb(), 0.75);
                let d_frac = (down_bps / 2_000_000.0).clamp(0.08, 1.0);
                surface.fill_rounded_rect_f(
                    39.0,
                    26.0,
                    (bar_w * d_frac).max(5.0),
                    5.0,
                    2.5,
                    theme.accent,
                    0.92,
                );
                let div_x = (39 + half_w - 4) as f32;
                surface.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.36);
                let ux = 39 + half_w + 4;
                surface.draw_caption(&format!("UP {up_str}"), ux, 6, half_w - 6, theme.muted);
                surface.fill_rounded_rect_f(
                    ux as f32,
                    26.0,
                    bar_w,
                    5.0,
                    2.5,
                    theme.card_rgb(),
                    0.75,
                );
                let u_frac = (up_bps / 1_000_000.0).clamp(0.08, 1.0);
                surface.fill_rounded_rect_f(
                    ux as f32,
                    26.0,
                    (bar_w * u_frac).max(5.0),
                    5.0,
                    2.5,
                    theme.secondary,
                    0.85,
                );
                return;
            }
            CollapsedPillMode::Weather => {
                let now_local = calendar::current_local_datetime();
                let clock = calendar::format_clock(now_local, settings.clock_24h, false);
                let short_date = calendar::format_short_date(now_local);
                surface.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
                surface.draw_icon(
                    VectorIcon::ModeWeather,
                    22.0,
                    21.0,
                    14.5,
                    theme.accent,
                    0.95,
                );
                if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready {
                    let temp = weather::format_temperature(
                        snaps.weather.temp_c,
                        settings.weather_fahrenheit,
                    );
                    let split_x = (width_dip - 88).max(122);
                    surface.draw_text(&clock, 39, 5, split_x - 45, theme.text, true);
                    surface.draw_caption(
                        &truncate_text(&short_date, 12),
                        39,
                        22,
                        split_x - 45,
                        theme.muted,
                    );
                    surface.draw_line_alpha(
                        split_x as f32,
                        11.0,
                        split_x as f32,
                        31.0,
                        1.0,
                        theme.border_rgb(),
                        0.42,
                    );
                    surface.draw_text(&temp, split_x + 10, 5, 68, theme.accent, true);
                    surface.draw_caption(
                        &truncate_text(&snaps.weather.condition, 11),
                        split_x + 10,
                        22,
                        68,
                        theme.muted,
                    );
                } else {
                    surface.draw_text(&clock, 39, 5, width_dip - 54, theme.text, true);
                    let sub = if !settings.weather_enabled {
                        format!("{short_date} · Weather Off")
                    } else if settings.weather_city.trim().is_empty() {
                        format!("{short_date} · Set City")
                    } else {
                        format!("{short_date} · {}", settings.weather_city.trim())
                    };
                    surface.draw_caption(
                        &truncate_text(&sub, 20),
                        39,
                        22,
                        width_dip - 54,
                        theme.muted,
                    );
                }
                return;
            }
            CollapsedPillMode::Battery => {
                let (pct, label, col) = match snaps.system.battery {
                    BatteryStatus::Percent(v) => (
                        v,
                        format!("{v}%"),
                        if v <= 20 {
                            theme.warning
                        } else {
                            theme.success
                        },
                    ),
                    BatteryStatus::NoBattery => (100, "AC".to_owned(), theme.accent),
                    BatteryStatus::Unavailable => (0, "--".to_owned(), theme.muted),
                };
                surface.fill_circle_alpha(22.0, 21.0, 11.0, col, 0.16);
                surface.draw_icon(VectorIcon::ModeBattery, 22.0, 21.0, 14.5, col, 0.96);
                surface.draw_text("Battery", 39, 5, 90, theme.text, true);
                surface.draw_caption_centered(&label, width_dip - 56, 4, 42, 18, col);
                let bar_w = (width_dip - 56).max(40) as f32;
                surface.fill_rounded_rect_f(39.0, 26.0, bar_w, 5.0, 2.5, theme.card_rgb(), 0.78);
                let bw = (bar_w * (pct.min(100) as f32 / 100.0)).max(6.0);
                surface.fill_rounded_rect_f(39.0, 26.0, bw, 5.0, 2.5, col, 0.92);
                return;
            }
            CollapsedPillMode::ClockMedia => {}
        }
    }

    if settings.slim_on_maximized
        && MAXIMIZED_SLIM.load(Ordering::SeqCst)
        && width_dip <= SLIM_COLLAPSED_WIDTH
    {
        let now_local = calendar::current_local_datetime();
        let slim_lbl = if snaps.media.availability == Availability::Ready
            && snaps.media.playback == PlaybackState::Playing
        {
            truncate_text(&snaps.media.title, 13)
        } else {
            calendar::format_clock(now_local, settings.clock_24h, false)
        };
        surface.draw_text(&slim_lbl, 24, 9, width_dip - 32, theme.text, true);
        return;
    }

    let now_local = calendar::current_local_datetime();
    let (remaining_seconds, timer_running, timer_finished) = countdown_status(Instant::now());
    let (elapsed_seconds, stopwatch_running) = stopwatch_status(Instant::now());
    let (focus_phase, _done, focus_remaining, focus_running) = with_pomodoro(|pomodoro| {
        (
            pomodoro.phase(),
            pomodoro.completed_focus_sessions(),
            pomodoro.remaining_seconds(Instant::now()),
            pomodoro.is_running(),
        )
    });

    let focus_recap = FOCUS_RECAP_ACTIVE.load(Ordering::SeqCst).then(|| {
        FOCUS_RECAP_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });
    let alert_text = AUDIO_ALERT_ACTIVE.load(Ordering::SeqCst).then(|| {
        AUDIO_ALERT_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });
    let bt_alert = BT_ALERT_ACTIVE.load(Ordering::SeqCst).then(|| {
        BT_ALERT_TEXT
            .get()
            .map(|m| m.lock().unwrap_or_else(|p| p.into_inner()).clone())
            .unwrap_or_default()
    });

    let (title, subtitle, warn_sub) = if let Some(recap) = focus_recap
        && !recap.is_empty()
    {
        ("Focus Complete".to_owned(), recap, false)
    } else if let Some(bt) = bt_alert
        && !bt.is_empty()
    {
        ("Bluetooth".to_owned(), bt, false)
    } else if let Some(alert) = alert_text
        && !alert.is_empty()
    {
        ("Audio".to_owned(), alert, false)
    } else if timer_finished {
        ("Timer Done".to_owned(), "Tap to restart".to_owned(), true)
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH && stopwatch_running {
        (
            "Stopwatch".to_owned(),
            format_stopwatch(elapsed_seconds),
            false,
        )
    } else if TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO && focus_running {
        (
            match focus_phase {
                FocusPhase::Focus => "Focus".to_owned(),
                FocusPhase::Break => "Break".to_owned(),
            },
            format_timer(focus_remaining),
            false,
        )
    } else if timer_running {
        ("Timer".to_owned(), format_timer(remaining_seconds), false)
    } else if snaps.media.availability == Availability::Ready
        && snaps.media.playback == PlaybackState::Playing
    {
        let sub = if !snaps.media.artist.is_empty() {
            snaps.media.artist.clone()
        } else {
            "Playing".to_owned()
        };
        (
            media_title(&snaps.media, strings),
            truncate_text(&sub, 20),
            false,
        )
    } else if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        let active = match (snaps.privacy.camera_active, snaps.privacy.microphone_active) {
            (true, true) => "Camera + Mic",
            (true, false) => "Camera Active",
            (false, true) => "Mic Active",
            (false, false) => unreachable!(),
        };
        (active.to_owned(), "Privacy Guard".to_owned(), true)
    } else {
        (
            calendar::format_clock(now_local, settings.clock_24h, false),
            calendar::format_short_date(now_local),
            false,
        )
    };

    let media_playing_pill = snaps.media.availability == Availability::Ready
        && snaps.media.playback == PlaybackState::Playing;
    if !(settings.slim_on_maximized && MAXIMIZED_SLIM.load(Ordering::SeqCst)) {
        let glow_mix = SPRING_RIG
            .get()
            .and_then(|m| {
                m.lock()
                    .ok()
                    .map(|r| (r.hover_glow.value / 100.0).clamp(0.0, 1.0))
            })
            .unwrap_or(0.0);
        if glow_mix > 0.02 {
            let pill_radius = (height_dip as f32 * 0.5).min(24.0);
            surface.fill_radial_glow_in_rounded(
                RadialGlowSpec {
                    cx: width_dip as f32 * 0.5,
                    cy: height_dip as f32 * 0.5,
                    rx: width_dip as f32 * 0.48,
                    ry: height_dip as f32 * 0.85,
                    rgb: theme.accent,
                    center_alpha: 0.16 * glow_mix,
                },
                RoundedBounds {
                    x: 0.0,
                    y: 0.0,
                    width: width_dip as f32,
                    height: height_dip as f32,
                    radius: pill_radius,
                },
            );
        }
        if media_playing_pill && let Some(art) = snaps.media.art.as_ref() {
            surface.fill_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, theme.card_rgb(), 0.9);
            surface.draw_bgra_thumbnail(ThumbnailSpec {
                x: 10,
                y: 8,
                width: 26,
                height: 26,
                img_w: art.width,
                img_h: art.height,
                bgra_top_down: &art.bgra,
            });
            surface.draw_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, 1.0, theme.border_rgb(), 0.5);
        } else {
            let cy = height_dip as f32 * 0.5;
            surface.fill_circle_alpha(20.0, cy, 11.5 + glow_mix * 2.0, theme.accent, 0.22);
            surface.draw_icon(VectorIcon::ModeClock, 20.0, cy, 14.5, theme.accent, 1.0);
        }
    }

    let left_x = if media_playing_pill && snaps.media.art.is_some() {
        42
    } else {
        39
    };
    let weather_ready = settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready;
    let bat_ready = matches!(snaps.system.battery, BatteryStatus::Percent(_));
    let right_reserve = if weather_ready {
        104
    } else if bat_ready {
        72
    } else {
        42
    };
    let text_w = (width_dip - left_x - right_reserve).max(86);
    surface.draw_text(
        &truncate_text(&title, 18),
        left_x,
        5,
        text_w,
        theme.text,
        true,
    );
    surface.draw_caption(
        &truncate_text(&subtitle, 22),
        left_x,
        22,
        text_w + 4,
        if warn_sub { theme.warning } else { theme.muted },
    );

    if weather_ready {
        let div_x = (width_dip - 96).max(left_x + 76) as f32;
        surface.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.42);
        let temp = weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
        surface.draw_icon(
            VectorIcon::ModeWeather,
            div_x + 17.0,
            13.0,
            13.5,
            theme.accent,
            0.94,
        );
        surface.draw_text(&temp, (div_x + 28.0) as i32, 5, 56, theme.accent, true);
        let cond = if !snaps.weather.condition.trim().is_empty() {
            snaps.weather.condition.trim()
        } else {
            settings.weather_city.trim()
        };
        surface.draw_caption(
            &truncate_text(cond, 12),
            (div_x + 10.0) as i32,
            22,
            72,
            theme.muted,
        );
    } else if let BatteryStatus::Percent(bat) = snaps.system.battery {
        let div_x = (width_dip - 68).max(left_x + 76) as f32;
        let bat_col = if bat <= 20 {
            theme.warning
        } else {
            theme.muted
        };
        surface.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.36);
        surface.draw_icon(
            VectorIcon::ModeBattery,
            div_x + 14.0,
            13.0,
            13.0,
            bat_col,
            0.92,
        );
        surface.draw_text(
            &format!("{bat}%"),
            (div_x + 24.0) as i32,
            5,
            40,
            bat_col,
            true,
        );
        surface.fill_rounded_rect_f(div_x + 9.0, 26.5, 40.0, 4.0, 2.0, theme.card_rgb(), 0.78);
        let fw = (40.0 * (bat.min(100) as f32 / 100.0)).max(5.0);
        surface.fill_rounded_rect_f(div_x + 9.0, 26.5, fw, 4.0, 2.0, bat_col, 0.90);
    } else if !(snaps.privacy.camera_active || snaps.privacy.microphone_active) {
        // Calm balanced visual accent pill on the right when idle with no external badge
        surface.fill_rounded_rect_f(
            (width_dip - 32) as f32,
            19.0,
            16.0,
            4.0,
            2.0,
            theme.accent,
            0.42,
        );
    }

    if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        surface.fill_circle((width_dip - 10) as f32, 21.0, 3.4, theme.warning);
    } else if settings.respect_dnd && snaps.dnd.active {
        surface.fill_circle((width_dip - 10) as f32, 21.0, 3.0, theme.accent);
    }
}
