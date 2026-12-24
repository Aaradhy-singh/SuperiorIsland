use super::common::{draw_button, draw_icon_pill};
use crate::render::{DrawSurface, VectorIcon};
use crate::timer::FocusPhase;
use crate::{
    ButtonRect, TIMER_MODE, TIMER_MODE_COUNTDOWN, TIMER_MODE_POMODORO, TIMER_MODE_STOPWATCH,
    countdown_status, format_stopwatch, format_timer, stopwatch_status, theme, truncate_text,
    with_pomodoro, with_stopwatch,
};
use std::sync::atomic::Ordering;
use std::time::Instant;

pub(crate) fn paint_timer_tab(surface: &mut DrawSurface<'_>, theme: theme::Theme) {
    let (remaining_seconds, timer_running, timer_finished) = countdown_status(Instant::now());
    let (elapsed_seconds, stopwatch_running) = stopwatch_status(Instant::now());
    let (focus_phase, completed_focus_sessions, focus_remaining, focus_running) =
        with_pomodoro(|pomodoro| {
            (
                pomodoro.phase(),
                pomodoro.completed_focus_sessions(),
                pomodoro.remaining_seconds(Instant::now()),
                pomodoro.is_running(),
            )
        });

    let countdown_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_COUNTDOWN;
    let stopwatch_selected = TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_STOPWATCH;
    draw_button(
        surface,
        "COUNTDOWN",
        ButtonRect::new(20, 92, 144, 30),
        theme,
        countdown_selected,
    );
    draw_button(
        surface,
        "STOPWATCH",
        ButtonRect::new(176, 92, 144, 30),
        theme,
        stopwatch_selected,
    );
    draw_button(
        surface,
        "FOCUS",
        ButtonRect::new(332, 92, 144, 30),
        theme,
        TIMER_MODE.load(Ordering::SeqCst) == TIMER_MODE_POMODORO,
    );
    if countdown_selected {
        let timer_label = if timer_finished {
            "00:00  ·  COMPLETE".to_owned()
        } else {
            format_timer(remaining_seconds)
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
        let toggle_icon = if timer_finished {
            VectorIcon::Reset
        } else if timer_running {
            VectorIcon::Pause
        } else {
            VectorIcon::Play
        };
        draw_icon_pill(
            surface,
            toggle_icon,
            ButtonRect::new(176, 204, 144, 42),
            theme,
            timer_running,
            false,
        );
        draw_button(
            surface,
            "+ 1 MIN",
            ButtonRect::new(332, 204, 144, 42),
            theme,
            false,
        );
    } else if stopwatch_selected {
        surface.draw_centered_text(
            &format_stopwatch(elapsed_seconds),
            20,
            136,
            456,
            36,
            theme.text,
        );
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
            if stopwatch_running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(332, 194, 144, 40),
            theme,
            stopwatch_running,
            false,
        );
        let laps: Vec<String> = with_stopwatch(|sw| {
            sw.laps()
                .iter()
                .enumerate()
                .map(|(i, s)| format!("L{}: {}", i + 1, format_stopwatch(*s)))
                .collect()
        });
        let lap_line = if laps.is_empty() {
            "Tap Flag while running to record split laps.".to_owned()
        } else {
            laps.join("  ·  ")
        };
        surface.draw_caption_centered(&truncate_text(&lap_line, 64), 20, 250, 456, 20, theme.muted);
    } else {
        let title = match focus_phase {
            FocusPhase::Focus => format!("FOCUS  {} / 4", completed_focus_sessions % 4 + 1),
            FocusPhase::Break if completed_focus_sessions.is_multiple_of(4) => {
                "LONG BREAK".to_owned()
            }
            FocusPhase::Break => "SHORT BREAK".to_owned(),
        };
        surface.draw_centered_text(&title, 20, 130, 456, 24, theme.accent);
        surface.draw_centered_text(&format_timer(focus_remaining), 20, 156, 456, 32, theme.text);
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
            if focus_running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(262, 198, 150, 40),
            theme,
            focus_running,
            false,
        );
    }
}
