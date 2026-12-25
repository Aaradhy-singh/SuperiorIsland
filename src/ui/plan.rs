use super::ExpandedSnapshots;
use super::common::{draw_button, draw_glass_card, draw_icon_pill};
use crate::render::{DrawSurface, VectorIcon};
use crate::settings::Settings;
use crate::tasks::{
    format_due_compact, local_task_days_in_month, now_unix_epoch_seconds,
    sorted_open_then_done_rows, task_counts,
};
use crate::weather::WeatherStatus;
use crate::{
    ButtonRect, CAL_NEXT_BUTTON, CAL_PREV_BUTTON, CALENDAR_OFFSET_MONTHS, NOTE_DEL_BUTTON,
    NOTE_EDITOR_BOX, NOTE_EDITOR_FOCUSED, NOTE_NEW_BUTTON, NOTE_STATUS_MSG, NOTES_STORE,
    PLAN_CALENDAR_BUTTON, PLAN_NOTES_BUTTON, PLAN_PAGE, PLAN_PAGE_CALENDAR, PLAN_PAGE_NOTES,
    PLAN_PAGE_TASKS, PLAN_POPOUT_EDITOR_BUTTON, PLAN_SUMMARY_TASKS_BUTTON, PLAN_TASKS_BUTTON,
    PLAN_WEATHER_CITY_BUTTON, PLAN_WEATHER_REFRESH_BUTTON, PLAN_WEATHER_TOGGLE_BUTTON,
    PLAN_WEATHER_UNIT_BUTTON, SELECTED_NOTE_IDX, TASK_ADD_SAVE_BUTTON, TASK_CLEAR_DONE_BUTTON,
    TASK_DUE_PRESET, TASK_DUE_PRESET_BUTTON, TASK_EDITING_LINE, TASK_INPUT, TASK_INPUT_BOX,
    TASK_INPUT_FOCUSED, TASK_STATUS_MSG, TASKS_ROWS, TASKS_SCROLL, calendar, theme, truncate_text,
    weather,
};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use superior_core::notes_store::NotesStore;

pub(crate) fn paint_plan_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    theme: theme::Theme,
) {
    let page = PLAN_PAGE.load(Ordering::SeqCst);
    let now = calendar::current_local_datetime();
    let now_epoch = now_unix_epoch_seconds();
    let rows = TASKS_ROWS
        .get_or_init(|| Mutex::new(Vec::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let counts = task_counts(&rows, now_epoch);
    let notes = NOTES_STORE
        .get_or_init(|| Mutex::new(NotesStore::default()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();

    draw_button(
        surface,
        "CALENDAR",
        PLAN_CALENDAR_BUTTON,
        theme,
        page == PLAN_PAGE_CALENDAR,
    );
    let tasks_tab_label = if counts.overdue > 0 {
        format!("TASKS ({} · {}!)", counts.open, counts.overdue)
    } else {
        format!("TASKS ({})", counts.open)
    };
    draw_button(
        surface,
        &tasks_tab_label,
        PLAN_TASKS_BUTTON,
        theme,
        page == PLAN_PAGE_TASKS,
    );
    draw_button(
        surface,
        &format!("NOTES ({})", notes.notes.len()),
        PLAN_NOTES_BUTTON,
        theme,
        page == PLAN_PAGE_NOTES,
    );

    if page == PLAN_PAGE_CALENDAR {
        let total_months =
            now.year * 12 + (now.month as i32 - 1) + CALENDAR_OFFSET_MONTHS.load(Ordering::SeqCst);
        let view_year = total_months.div_euclid(12);
        let view_month = (total_months.rem_euclid(12) + 1) as u8;
        let task_days = local_task_days_in_month(&rows, view_year, view_month, now);
        let grid = calendar::month_grid(
            view_year,
            view_month,
            (now.year, now.month, now.day),
            settings.first_day_monday,
            &task_days,
        );

        surface.fill_rounded_rect_f(16.0, 118.0, 216.0, 168.0, 12.0, theme.card_rgb(), 0.55);
        draw_icon_pill(
            surface,
            VectorIcon::ChevronLeft,
            CAL_PREV_BUTTON,
            theme,
            false,
            false,
        );
        surface.draw_centered_text(
            &format!("{} {}", calendar::month_short_name(view_month), view_year),
            52,
            122,
            142,
            20,
            theme.text,
        );
        draw_icon_pill(
            surface,
            VectorIcon::ChevronRight,
            CAL_NEXT_BUTTON,
            theme,
            false,
            false,
        );

        for (col, label) in calendar::weekday_headers(settings.first_day_monday)
            .iter()
            .enumerate()
        {
            surface.draw_caption_centered(label, 20 + col as i32 * 29, 145, 28, 15, theme.muted);
        }
        for (idx, cell) in grid.iter().enumerate() {
            let col = (idx % 7) as i32;
            let row = (idx / 7) as i32;
            let cx = 20 + col * 29;
            let cy = 162 + row * 20;
            if cell.is_today {
                surface.fill_rounded_rect(cx, cy, 26, 18, 6.0, theme.accent);
            }
            let fg = if cell.is_today {
                theme::Theme::contrast_fg(theme.accent)
            } else if cell.in_month {
                theme.text
            } else {
                theme.muted
            };
            surface.draw_centered_text(&cell.day.to_string(), cx, cy, 26, 18, fg);
            if cell.has_task {
                surface.fill_circle(
                    cx as f32 + 13.0,
                    cy as f32 + 16.5,
                    2.0,
                    if cell.is_today {
                        theme::Theme::contrast_fg(theme.accent)
                    } else {
                        theme.accent
                    },
                );
            }
        }

        draw_glass_card(surface, 240.0, 118.0, 236.0, 168.0, 12.0, theme);
        surface.draw_icon(
            VectorIcon::ModeWeather,
            256.0,
            132.0,
            15.5,
            theme.accent,
            1.0,
        );
        surface.draw_text("Time & Weather", 271, 122, 158, theme.accent, true);
        draw_button(
            surface,
            if settings.weather_fahrenheit {
                "F"
            } else {
                "C"
            },
            PLAN_WEATHER_UNIT_BUTTON,
            theme,
            false,
        );

        let clock_str = calendar::format_clock(now, settings.clock_24h, false);
        let date_str = calendar::format_short_date(now);
        surface.draw_text(
            &format!("{clock_str}  ·  {date_str}"),
            248,
            148,
            220,
            theme.text,
            true,
        );

        if !settings.weather_enabled {
            surface.draw_caption(
                "Weather is off by default (opt-in).",
                248,
                168,
                220,
                theme.muted,
            );
            draw_button(
                surface,
                "ENABLE WEATHER",
                PLAN_WEATHER_TOGGLE_BUTTON,
                theme,
                true,
            );
        } else {
            match snaps.weather.status {
                WeatherStatus::Ready => {
                    let temp = weather::format_temperature(
                        snaps.weather.temp_c,
                        settings.weather_fahrenheit,
                    );
                    let feels = weather::format_temperature(
                        snaps.weather.feels_like_c,
                        settings.weather_fahrenheit,
                    );
                    surface.draw_text(
                        &format!("{temp}  ·  {}", snaps.weather.condition),
                        248,
                        172,
                        220,
                        theme.accent,
                        true,
                    );
                    surface.draw_caption(
                        &format!(
                            "Feels {feels}  ·  Hum {}%  ·  {:.0} km/h",
                            snaps.weather.humidity_pct, snaps.weather.wind_kmh
                        ),
                        248,
                        196,
                        220,
                        theme.muted,
                    );
                }
                WeatherStatus::Loading => {
                    surface.draw_text("Updating forecast...", 248, 178, 220, theme.muted, false);
                }
                WeatherStatus::NeedsCity => {
                    surface.draw_text("Pick a city below", 248, 178, 220, theme.muted, false);
                }
                WeatherStatus::Unavailable | WeatherStatus::Disabled => {
                    surface.draw_text("Weather unavailable", 248, 178, 220, theme.warning, false);
                }
            }
            let city_lbl = if settings.weather_city.trim().is_empty() {
                "SET CITY".to_owned()
            } else {
                truncate_text(&settings.weather_city, 16)
            };
            draw_button(surface, &city_lbl, PLAN_WEATHER_CITY_BUTTON, theme, false);
            draw_icon_pill(
                surface,
                VectorIcon::Refresh,
                PLAN_WEATHER_REFRESH_BUTTON,
                theme,
                false,
                false,
            );
        }
        draw_button(
            surface,
            &format!("{} OPEN · {} OVERDUE", counts.open, counts.overdue),
            PLAN_SUMMARY_TASKS_BUTTON,
            theme,
            counts.overdue > 0,
        );
        return;
    }

    if page == PLAN_PAGE_TASKS {
        let input = TASK_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let focused = TASK_INPUT_FOCUSED.load(Ordering::SeqCst);
        let editing_line = *TASK_EDITING_LINE
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let preset = TASK_DUE_PRESET.load(Ordering::SeqCst);

        surface.fill_rounded_rect_f(
            TASK_INPUT_BOX.x as f32,
            TASK_INPUT_BOX.y as f32,
            TASK_INPUT_BOX.width as f32,
            TASK_INPUT_BOX.height as f32,
            7.0,
            theme.card_rgb(),
            0.92,
        );
        surface.draw_rounded_rect_f(
            TASK_INPUT_BOX.x as f32,
            TASK_INPUT_BOX.y as f32,
            TASK_INPUT_BOX.width as f32,
            TASK_INPUT_BOX.height as f32,
            7.0,
            if focused { 1.4 } else { 1.0 },
            if focused {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if focused { 0.95 } else { 0.45 },
        );
        let input_disp = if input.is_empty() {
            if focused {
                "Type task title_".to_owned()
            } else {
                "+ Add task (click to type)".to_owned()
            }
        } else if focused {
            format!("{input}_")
        } else {
            input.clone()
        };
        surface.draw_caption(
            &truncate_text(&input_disp, 26),
            28,
            122,
            196,
            if input.is_empty() && !focused {
                theme.muted
            } else {
                theme.text
            },
        );
        let due_lbl = match preset {
            1 => "DUE: +15M",
            2 => "DUE: +1H",
            3 => "DUE: +1D",
            _ => "NO DUE",
        };
        draw_button(surface, due_lbl, TASK_DUE_PRESET_BUTTON, theme, preset > 0);
        draw_button(
            surface,
            if editing_line.is_some() {
                "SAVE"
            } else {
                "ADD"
            },
            TASK_ADD_SAVE_BUTTON,
            theme,
            !input.trim().is_empty(),
        );
        draw_button(surface, "CLR DONE", TASK_CLEAR_DONE_BUTTON, theme, false);

        let ordered = sorted_open_then_done_rows(&rows);
        if ordered.is_empty() {
            surface.draw_centered_text(
                "No tasks yet — click input above to add a task.",
                20,
                182,
                456,
                24,
                theme.muted,
            );
        } else {
            let max_s = ordered.len().saturating_sub(4);
            let start = TASKS_SCROLL.load(Ordering::SeqCst).min(max_s);
            for (idx, row) in ordered.iter().skip(start).take(4).enumerate() {
                let ry = 150 + idx as i32 * 28;
                draw_button(
                    surface,
                    if row.completed { "x" } else { "" },
                    ButtonRect::new(20, ry, 24, 24),
                    theme,
                    row.completed,
                );
                let row_editing = editing_line == Some(row.line_index);
                surface.fill_rounded_rect_f(
                    48.0,
                    ry as f32,
                    290.0,
                    24.0,
                    6.0,
                    theme.card_rgb(),
                    if row_editing { 0.85 } else { 0.52 },
                );
                let due_badge = row
                    .due_epoch_seconds
                    .filter(|_| !row.completed)
                    .map(|e| format_due_compact(e, now_epoch));
                let title_fg = if row.completed {
                    theme.muted
                } else {
                    theme.text
                };
                surface.draw_caption(
                    &truncate_text(&row.title, if due_badge.is_some() { 26 } else { 36 }),
                    56,
                    ry + 4,
                    210,
                    title_fg,
                );
                if let Some(badge) = due_badge {
                    let is_late = row.due_epoch_seconds.is_some_and(|e| e < now_epoch);
                    surface.draw_caption_centered(
                        &badge,
                        270,
                        ry + 3,
                        64,
                        18,
                        if is_late { theme.warning } else { theme.accent },
                    );
                }
                draw_button(
                    surface,
                    "+15M",
                    ButtonRect::new(342, ry, 44, 24),
                    theme,
                    false,
                );
                draw_button(
                    surface,
                    "EDIT",
                    ButtonRect::new(390, ry, 42, 24),
                    theme,
                    row_editing,
                );
                draw_icon_pill(
                    surface,
                    VectorIcon::Trash,
                    ButtonRect::new(436, ry, 40, 24),
                    theme,
                    false,
                    false,
                );
            }
        }
        let status_msg = TASK_STATUS_MSG
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let footer = if !status_msg.is_empty() {
            status_msg
        } else {
            format!("{} open · {} overdue", counts.open, counts.overdue)
        };
        surface.draw_caption(&truncate_text(&footer, 38), 20, 268, 314, theme.muted);
        draw_button(
            surface,
            "POPOUT EDITOR",
            PLAN_POPOUT_EDITOR_BUTTON,
            theme,
            false,
        );
        return;
    }

    // PLAN_PAGE_NOTES
    let sel_idx = SELECTED_NOTE_IDX.load(Ordering::SeqCst);
    let editor_focused = NOTE_EDITOR_FOCUSED.load(Ordering::SeqCst);
    surface.fill_rounded_rect_f(20.0, 118.0, 140.0, 140.0, 9.0, theme.card_rgb(), 0.55);
    for (idx, note) in notes.notes.iter().take(5).enumerate() {
        let ny = 122 + idx as i32 * 27;
        draw_button(
            surface,
            &truncate_text(&note.title, 15),
            ButtonRect::new(24, ny, 132, 24),
            theme,
            idx == sel_idx,
        );
    }
    if notes.notes.is_empty() {
        surface.draw_caption_centered("No notes", 24, 174, 132, 20, theme.muted);
    }
    draw_button(surface, "+ NEW", NOTE_NEW_BUTTON, theme, true);
    draw_button(surface, "DEL", NOTE_DEL_BUTTON, theme, false);

    surface.fill_rounded_rect_f(
        NOTE_EDITOR_BOX.x as f32,
        NOTE_EDITOR_BOX.y as f32,
        NOTE_EDITOR_BOX.width as f32,
        NOTE_EDITOR_BOX.height as f32,
        9.0,
        theme.card_rgb(),
        0.72,
    );
    surface.draw_rounded_rect_f(
        NOTE_EDITOR_BOX.x as f32,
        NOTE_EDITOR_BOX.y as f32,
        NOTE_EDITOR_BOX.width as f32,
        NOTE_EDITOR_BOX.height as f32,
        9.0,
        if editor_focused { 1.4 } else { 1.0 },
        if editor_focused {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if editor_focused { 0.95 } else { 0.45 },
    );
    if let Some(note) = notes.notes.get(sel_idx) {
        surface.draw_text(
            &truncate_text(&note.title, 30),
            178,
            124,
            288,
            theme.accent,
            true,
        );
        let mut cursor_y = 148;
        let display_body = if editor_focused {
            format!("{}_", note.body)
        } else {
            note.body.clone()
        };
        for line in display_body.lines().take(5) {
            surface.draw_caption(&truncate_text(line, 40), 178, cursor_y, 288, theme.text);
            cursor_y += 20;
        }
        let used_chars = note.body.encode_utf16().count();
        let msg = NOTE_STATUS_MSG
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let footer = if !msg.is_empty() {
            msg
        } else {
            format!("{used_chars}/4096 chars")
        };
        surface.draw_caption(&truncate_text(&footer, 22), 168, 268, 166, theme.muted);
    } else {
        surface.draw_centered_text(
            "Click box or + NEW to create a local note.",
            176,
            172,
            292,
            24,
            theme.muted,
        );
    }
    draw_button(
        surface,
        "POPOUT EDITOR",
        PLAN_POPOUT_EDITOR_BUTTON,
        theme,
        false,
    );
}
