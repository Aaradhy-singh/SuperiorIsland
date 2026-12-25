use super::common::{draw_button, draw_icon_pill};
use crate::render::{DrawSurface, VectorIcon};
use crate::timer::FocusPhase;
use crate::{
    ButtonRect, SETTINGS_SAVE_ERROR, TIMER_MODE, TIMER_MODE_COUNTDOWN, TIMER_MODE_POMODORO,
    TIMER_MODE_STOPWATCH, TIMER_MODE_WATER, WATER_INTERVAL_BUTTON, WATER_PRIMARY_BUTTON,
    WATER_RESET_BUTTON, WATER_SNOOZE_BUTTON, WATER_TOGGLE_BUTTON, countdown_status,
    format_stopwatch, format_timer, settings_snapshot, stopwatch_status, theme, truncate_text,
    with_pomodoro, with_water_reminder,
};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub(crate) fn paint_timer_tab(surface: &mut DrawSurface<'_>, theme: theme::Theme) {
    let mode = TIMER_MODE.load(Ordering::SeqCst);
    let now = Instant::now();
    let settings = settings_snapshot().unwrap_or_default();
    let (water_seconds, water_running, water_due) =
        with_water_reminder(|w| (w.remaining_seconds(now), w.is_running(), w.is_due()));

    draw_button(
        surface,
        "TIMER",
        ButtonRect::new(20, 92, 108, 28),
        theme,
        mode == TIMER_MODE_COUNTDOWN,
    );
    draw_button(
        surface,
        "WATCH",
        ButtonRect::new(136, 92, 108, 28),
        theme,
        mode == TIMER_MODE_STOPWATCH,
    );
    draw_button(
        surface,
        "FOCUS",
        ButtonRect::new(252, 92, 108, 28),
        theme,
        mode == TIMER_MODE_POMODORO,
    );
    draw_button(
        surface,
        if water_due { "WATER!" } else { "WATER" },
        ButtonRect::new(368, 92, 108, 28),
        theme,
        mode == TIMER_MODE_WATER || water_due,
    );

    if mode == TIMER_MODE_COUNTDOWN {
        let (seconds, running, finished) = countdown_status(now);
        let timer_label = if finished {
            "00:00  ·  COMPLETE".to_owned()
        } else {
            format_timer(seconds)
        };
        surface.draw_centered_text(&timer_label, 20, 128, 456, 30, theme.text);
        draw_button(
            surface,
            "5 MIN",
            ButtonRect::new(20, 164, 144, 30),
            theme,
            false,
        );
        draw_button(
            surface,
            "10 MIN",
            ButtonRect::new(176, 164, 144, 30),
            theme,
            false,
        );
        draw_button(
            surface,
            "25 MIN",
            ButtonRect::new(332, 164, 144, 30),
            theme,
            false,
        );
        draw_button(
            surface,
            "- 1 MIN",
            ButtonRect::new(20, 204, 144, 42),
            theme,
            false,
        );
        let toggle_icon = if finished {
            VectorIcon::Reset
        } else if running {
            VectorIcon::Pause
        } else {
            VectorIcon::Play
        };
        draw_icon_pill(
            surface,
            toggle_icon,
            ButtonRect::new(176, 204, 144, 42),
            theme,
            running,
            false,
        );
        draw_button(
            surface,
            "+ 1 MIN",
            ButtonRect::new(332, 204, 144, 42),
            theme,
            false,
        );
    } else if mode == TIMER_MODE_STOPWATCH {
        let (seconds, running) = stopwatch_status(now);
        let laps = crate::with_stopwatch(|sw| sw.laps().to_vec());
        surface.draw_centered_text(&format_stopwatch(seconds), 20, 136, 456, 36, theme.text);
        draw_icon_pill(
            surface,
            VectorIcon::LapFlag,
            ButtonRect::new(20, 194, 144, 40),
            theme,
            false,
            false,
        );
        draw_icon_pill(
            surface,
            VectorIcon::Reset,
            ButtonRect::new(176, 194, 144, 40),
            theme,
            false,
            false,
        );
        draw_icon_pill(
            surface,
            if running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(332, 194, 144, 40),
            theme,
            running,
            false,
        );
        let lap_strs: Vec<String> = laps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("L{}: {}", i + 1, format_stopwatch(*s)))
            .collect();
        let lap_line = if lap_strs.is_empty() {
            "Tap Flag while running to record split laps.".to_owned()
        } else {
            lap_strs.join("  ·  ")
        };
        surface.draw_caption_centered(&truncate_text(&lap_line, 64), 20, 250, 456, 20, theme.muted);
    } else if mode == TIMER_MODE_POMODORO {
        let (phase, completed, seconds, running) = with_pomodoro(|pomodoro| {
            (
                pomodoro.phase(),
                pomodoro.completed_focus_sessions(),
                pomodoro.remaining_seconds(now),
                pomodoro.is_running(),
            )
        });
        let title = match phase {
            FocusPhase::Focus => format!("FOCUS  {} / 4", completed % 4 + 1),
            FocusPhase::Break if completed.is_multiple_of(4) => "LONG BREAK".to_owned(),
            FocusPhase::Break => "SHORT BREAK".to_owned(),
        };
        surface.draw_centered_text(&title, 20, 130, 456, 24, theme.accent);
        surface.draw_centered_text(&format_timer(seconds), 20, 156, 456, 32, theme.text);
        draw_icon_pill(
            surface,
            VectorIcon::Reset,
            ButtonRect::new(84, 198, 150, 40),
            theme,
            false,
            false,
        );
        draw_icon_pill(
            surface,
            if running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(262, 198, 150, 40),
            theme,
            running,
            false,
        );
    } else {
        let headline = if water_due {
            "TIME TO HYDRATE".to_owned()
        } else if !settings.water_reminder_enabled {
            format!("OFF · {} MIN INTERVAL", settings.water_interval_minutes)
        } else {
            format_timer(water_seconds)
        };
        surface.draw_centered_text(
            &headline,
            20,
            128,
            456,
            30,
            if water_due { theme.accent } else { theme.text },
        );
        draw_button(
            surface,
            if settings.water_reminder_enabled {
                "REMINDER: ON"
            } else {
                "REMINDER: OFF"
            },
            WATER_TOGGLE_BUTTON,
            theme,
            settings.water_reminder_enabled,
        );
        draw_button(
            surface,
            &format!("EVERY: {}M", settings.water_interval_minutes),
            WATER_INTERVAL_BUTTON,
            theme,
            false,
        );
        draw_button(surface, "RESET", WATER_RESET_BUTTON, theme, false);
        draw_button(
            surface,
            if water_due {
                "DRANK WATER (DISMISS)"
            } else if water_running {
                "PAUSE REMINDER"
            } else {
                "START REMINDER"
            },
            WATER_PRIMARY_BUTTON,
            theme,
            water_due || water_running,
        );
        draw_button(surface, "POSTPONE +10M", WATER_SNOOZE_BUTTON, theme, false);
        surface.draw_caption(
            "Single-fire hydration reminder · Respects Focus & DND",
            20,
            258,
            456,
            theme.muted,
        );
    }

    if SETTINGS_SAVE_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption(
            "Could not save alert settings.",
            20,
            274,
            456,
            theme.warning,
        );
    }
}
